//! A URI component occupies the entire input. The caller delimits it before
//! decoding. Encoding borrows the checked component and streams it to the sink.

use crate::{Authority, AuthorityError, PathAndQuery, PathAndQueryError, Scheme, SchemeError};
use bytes::Buf;
use core::{future::poll_fn, mem, task::Poll};
use nitori_bytes::AsBuf;
use nitori_call::{Direct, ReceiverAccess};
use nitori_codec::{DecodeOn, EncodeOn, EncodedLen, KnownLen};
use nitori_io::{
    Combine, Write,
    calls::{WriteAllError, WriteAllExt as _},
};

macro_rules! decode_component {
    ($component:ident, $error:ty, $constructor:ident) => {
        impl<'x, S, D> DecodeOn<&'x mut S> for $component<D>
        where
            S: ReceiverAccess<Family = Direct<D>>,
            D: AsBuf + Unpin + Default,
        {
            type Error = $error;

            type DecodingOn = impl Future<Output = Result<Self, Self::Error>>;
            fn decode_on(source: &'x mut S) -> Self::DecodingOn {
                async move {
                    let data = poll_fn(|cx| {
                        source.poll_access(cx, |view, _| {
                            Poll::Ready(mem::take(view.into_pin().get_pin_mut().get_mut()))
                        })
                    })
                    .await;
                    Self::$constructor(data)
                }
            }
        }
    };
}

decode_component!(Scheme, SchemeError, new);
decode_component!(PathAndQuery, PathAndQueryError, new);
decode_component!(Authority, AuthorityError, from_data);

// Borrow lowercase chunks directly. Only a span containing an uppercase
// character needs a copy, bounded independently of the length of the URI.
struct Lowercase<B> {
    input: B,
    scratch: [u8; 128],
    copied: usize,
    available: usize,
}

impl<B: Buf> Lowercase<B> {
    fn new(input: B) -> Self {
        let mut buf = Self {
            input,
            scratch: [0; 128],
            copied: 0,
            available: 0,
        };
        buf.prepare();
        buf
    }

    fn prepare(&mut self) {
        let chunk = self.input.chunk();
        self.copied = 0;
        let n = chunk.len().min(self.scratch.len());
        self.available = n;
        if chunk[..n].iter().any(u8::is_ascii_uppercase) {
            self.scratch[..n].copy_from_slice(&chunk[..n]);
            self.scratch[..n].make_ascii_lowercase();
            self.copied = n;
        }
    }
}

impl<B: Buf> Buf for Lowercase<B> {
    fn remaining(&self) -> usize {
        self.input.remaining()
    }

    fn chunk(&self) -> &[u8] {
        if self.copied == 0 {
            let chunk = self.input.chunk();
            &chunk[..self.available.min(chunk.len())]
        } else {
            &self.scratch[self.copied - self.available..self.copied]
        }
    }

    fn advance(&mut self, count: usize) {
        self.input.advance(count);
        if self.copied == 0 || count >= self.available {
            self.prepare();
        } else {
            self.available -= count;
        }
    }
}

// A colon and up to five digits. The returned slice borrows the suffix of
// the caller's array, including the colon only when a port is present.
fn port_suffix(port: Option<u16>, storage: &mut [u8; 6]) -> &[u8] {
    let Some(mut value) = port else { return &[] };
    let mut start = storage.len();
    loop {
        start -= 1;
        storage[start] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    start -= 1;
    storage[start] = b':';
    &storage[start..]
}

pub(crate) fn encoded_authority<'a, D: AsBuf>(
    authority: &'a Authority<D>,
    storage: &'a mut [u8; 6],
) -> impl Buf + 'a {
    let port = port_suffix(authority.port(), storage);
    Lowercase::new(authority.host_buf()).chain(port)
}

macro_rules! encode_component {
    ($component:ident, |$item:ident| $length:expr, |$value:ident, $sink:ident| $body:block) => {
        impl<D: AsBuf> EncodedLen for $component<D> {
            type Length = usize;
            type LengthError = !;
            type Measuring<'a>
                = core::future::Ready<Result<usize, !>>
            where
                Self: 'a;
            fn encoded_len(&mut self) -> Self::Measuring<'_> {
                core::future::ready(Ok(self.known_len()))
            }
        }
        impl<D: AsBuf> KnownLen for $component<D> {
            fn known_len(&self) -> usize {
                let $item = self;
                $length
            }
        }
        impl<'x, S, D> EncodeOn<&'x mut S> for &$component<D>
        where
            S: ReceiverAccess<Family: Write<(), Report: Combine>>,
            D: AsBuf,
        {
            type Output = <S::Family as Write<()>>::Report;
            type Error = WriteAllError<<S::Family as Write<()>>::Error>;

            type EncodingOn = impl Future<Output = Result<Self::Output, Self::Error>>;
            fn encode_on(self, $sink: &'x mut S) -> Self::EncodingOn {
                async move {
                    let $value = self;
                    $body
                }
            }
        }
        impl<'x, S, D> EncodeOn<&'x mut S> for $component<D>
        where
            S: ReceiverAccess<Family: Write<(), Report: Combine>>,
            D: AsBuf,
        {
            type Output = <S::Family as Write<()>>::Report;
            type Error = WriteAllError<<S::Family as Write<()>>::Error>;
            type EncodingOn = impl Future<Output = Result<Self::Output, Self::Error>>;
            fn encode_on(self, sink: &'x mut S) -> Self::EncodingOn {
                async move { (&self).encode_on(sink).await }
            }
        }
    };
}

encode_component!(
    PathAndQuery,
    |path| path.as_buf().remaining(),
    |path, sink| { sink.write_all(path.as_buf(), ()).await }
);
encode_component!(
    Scheme,
    |scheme| scheme.as_buf().remaining(),
    |scheme, sink| { sink.write_all(Lowercase::new(scheme.as_buf()), ()).await }
);
encode_component!(
    Authority,
    |authority| {
        authority.host_buf().remaining() + port_suffix(authority.port(), &mut [0; 6]).len()
    },
    |authority, sink| {
        let mut storage = [0; 6];
        sink.write_all(encoded_authority(authority, &mut storage), ())
            .await
    }
);
