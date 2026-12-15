//! Codecs for a single field value. Each input is already delimited.
//! A successful read or a syntax error consumes that field alone.
use crate::{
    method::{Method, MethodError},
    protocol::{Protocol, ProtocolError},
    status::{ParseStatusCodeError, StatusCode},
};
use bytes::Buf;
use core::{future::poll_fn, mem, task::Poll};
use nitori_bytes::AsBuf;
use nitori_call::{Direct, ReceiverAccess};
use nitori_codec::{DecodeOn, EncodeOn, EncodedLen, KnownLen};
use nitori_io::{
    Combine, Write,
    calls::{WriteAllError, WriteAllExt as _},
};

async fn take_value<D: Default + Unpin>(source: &mut impl ReceiverAccess<Family = Direct<D>>) -> D {
    poll_fn(|cx| {
        source.poll_access(cx, |view, _| {
            Poll::Ready(mem::take(view.into_pin().get_pin_mut().get_mut()))
        })
    })
    .await
}

macro_rules! token_value {
    ($value:ident, $error:ty) => {
        impl<'x, S, D> DecodeOn<&'x mut S> for $value<D>
        where
            S: ReceiverAccess<Family = Direct<D>>,
            D: AsBuf + Unpin + Default,
        {
            type Error = $error;
            type DecodingOn = impl Future<Output = Result<Self, Self::Error>>;
            fn decode_on(source: &'x mut S) -> Self::DecodingOn {
                async move { Self::new(take_value(source).await) }
            }
        }

        impl<'x, S, D> EncodeOn<&'x mut S> for &$value<D>
        where
            S: ReceiverAccess<Family: Write<(), Report: Combine>>,
            D: AsBuf,
        {
            type Output = <S::Family as Write<()>>::Report;
            type Error = WriteAllError<<S::Family as Write<()>>::Error>;

            type EncodingOn = impl Future<Output = Result<Self::Output, Self::Error>>;
            fn encode_on(self, sink: &'x mut S) -> Self::EncodingOn {
                async move { sink.write_all(self.as_buf(), ()).await }
            }
        }

        impl<'x, S, D> EncodeOn<&'x mut S> for $value<D>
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

        impl<D: AsBuf> EncodedLen for $value<D> {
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

        impl<D: AsBuf> KnownLen for $value<D> {
            fn known_len(&self) -> usize {
                self.as_buf().remaining()
            }
        }
    };
}

token_value!(Method, MethodError);
token_value!(Protocol, ProtocolError);

impl<'x, S, D> DecodeOn<&'x mut S> for StatusCode
where
    S: ReceiverAccess<Family = Direct<D>>,
    D: AsBuf + Unpin + Default,
{
    type Error = ParseStatusCodeError;

    type DecodingOn = impl Future<Output = Result<Self, Self::Error>>;
    fn decode_on(source: &'x mut S) -> Self::DecodingOn {
        async move {
            let input = take_value(source).await;
            let mut buf = input.as_buf();
            if buf.remaining() != 3 {
                return Err(ParseStatusCodeError::NotThreeDigits);
            }
            let mut digits = [0; 3];
            buf.copy_to_slice(&mut digits);
            Self::parse(&digits)
        }
    }
}

impl<'x, S: ReceiverAccess<Family: Write<(), Report: Combine>>> EncodeOn<&'x mut S> for StatusCode {
    type Output = <S::Family as Write<()>>::Report;
    type Error = WriteAllError<<S::Family as Write<()>>::Error>;

    type EncodingOn = impl Future<Output = Result<Self::Output, Self::Error>>;
    fn encode_on(self, sink: &'x mut S) -> Self::EncodingOn {
        async move { sink.write_all(self.to_ascii_digits().as_slice(), ()).await }
    }
}

impl<'x, S: ReceiverAccess<Family: Write<(), Report: Combine>>> EncodeOn<&'x mut S>
    for &StatusCode
{
    type Output = <S::Family as Write<()>>::Report;
    type Error = WriteAllError<<S::Family as Write<()>>::Error>;

    type EncodingOn = impl Future<Output = Result<Self::Output, Self::Error>>;
    fn encode_on(self, sink: &'x mut S) -> Self::EncodingOn {
        async move { (*self).encode_on(sink).await }
    }
}

impl EncodedLen for StatusCode {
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

impl KnownLen for StatusCode {
    fn known_len(&self) -> usize {
        3
    }
}
