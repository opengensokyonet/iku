//! The path pseudo-header can carry an asterisk as well as a URI path.

use bytes::{Buf, Bytes};
use core::{
    fmt,
    hash::{Hash, Hasher},
};
use core::{future::poll_fn, mem, task::Poll};
use iku_uri::{PathAndQuery, PathAndQueryError};
use nitori_bytes::AsBuf;
use nitori_call::{Direct, ReceiverAccess};
use nitori_codec::{DecodeOn, EncodeOn, EncodedLen, KnownLen};
use nitori_io::{
    Combine, Write,
    calls::{WriteAllError, WriteAllExt as _},
};

/// A `:path` value. The request form determines whether `*` is allowed.
#[derive(Clone)]
pub enum Path<D: AsBuf = Bytes> {
    /// The literal asterisk in an OPTIONS request for the server.
    Asterisk,
    /// An absolute path and an optional query.
    PathAndQuery(PathAndQuery<D>),
}

impl<D: AsBuf> fmt::Debug for Path<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asterisk => f.write_str("Asterisk"),
            Self::PathAndQuery(value) => f.debug_tuple("PathAndQuery").field(value).finish(),
        }
    }
}

impl<D: AsBuf> PartialEq for Path<D> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Asterisk, Self::Asterisk) => true,
            (Self::PathAndQuery(a), Self::PathAndQuery(b)) => a == b,
            _ => false,
        }
    }
}

impl<D: AsBuf> Eq for Path<D> {}

impl<D: AsBuf> Hash for Path<D> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        core::mem::discriminant(self).hash(state);
        if let Self::PathAndQuery(value) = self {
            value.hash(state);
        }
    }
}

impl<D: AsBuf> Path<D> {
    /// Validates a complete `:path` without interpreting the method.
    ///
    /// # Errors
    ///
    /// Returns [`PathAndQueryError`] for an invalid path other than `*`.
    pub fn new(value: D) -> Result<Self, PathAndQueryError> {
        let is_star = {
            let mut input = value.as_buf();
            input.remaining() == 1 && input.get_u8() == b'*'
        };
        if is_star {
            Ok(Self::Asterisk)
        } else {
            PathAndQuery::new(value).map(Self::PathAndQuery)
        }
    }
}

impl<S, D> DecodeOn<S> for Path<D>
where
    S: ReceiverAccess<Family = Direct<D>>,
    D: AsBuf + Unpin + Default,
{
    type Error = PathAndQueryError;

    async fn decode_on(source: &mut S) -> Result<Self, Self::Error> {
        let data = poll_fn(|cx| {
            source.poll_access(cx, |view, _| {
                Poll::Ready(mem::take(view.into_pin().get_pin_mut().get_mut()))
            })
        })
        .await;
        Self::new(data)
    }
}

impl<D: AsBuf> EncodedLen for Path<D> {
    type Length = usize;
    type LengthError = !;
    async fn encoded_len(&mut self) -> Result<usize, !> {
        Ok(self.known_len())
    }
}

impl<D: AsBuf> KnownLen for Path<D> {
    fn known_len(&self) -> usize {
        match self {
            Self::Asterisk => 1,
            Self::PathAndQuery(path) => path.known_len(),
        }
    }
}

impl<S, D> EncodeOn<S> for &Path<D>
where
    S: ReceiverAccess<Family: Write<(), Report: Combine>>,
    D: AsBuf,
{
    type Output = <S::Family as Write<()>>::Report;
    type Error = WriteAllError<<S::Family as Write<()>>::Error>;
    async fn encode_on(self, sink: &mut S) -> Result<Self::Output, Self::Error> {
        match self {
            Path::Asterisk => sink.write_all(b"*".as_slice(), ()).await,
            Path::PathAndQuery(path) => path.encode_on(sink).await,
        }
    }
}

impl<S, D> EncodeOn<S> for Path<D>
where
    S: ReceiverAccess<Family: Write<(), Report: Combine>>,
    D: AsBuf,
{
    type Output = <S::Family as Write<()>>::Report;
    type Error = WriteAllError<<S::Family as Write<()>>::Error>;
    async fn encode_on(self, sink: &mut S) -> Result<Self::Output, Self::Error> {
        (&self).encode_on(sink).await
    }
}
