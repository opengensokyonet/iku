//! Reading one capsule as a header, in stages, or as a complete value.

use super::{Capsule, ChangeCapsuleTypeError};
use crate::{CapsuleHeader, ReadCapsuleHeaderError, ReadCapsuleHeaderExt as _};
use core::{fmt, num::NonZeroU64, pin::Pin};
use nitori_call::{AccessPlan, ProvideAccess, Receiver, ReceiverAccess, ReceiverFamily};
use nitori_codec::{
    DecodeFrom, DecodeOn,
    staged::{KeepsIo, MapIo},
};
use nitori_io::{Combine, Read, adapters::ReadLimit};
use sakuya_var_int::VarInt;
use snafu::{ResultExt as _, Snafu};

/// A capsule's original source, bounded to its declared payload.
///
/// Read the value in steps. An end of the source with a nonzero
/// [`remaining`](Self::remaining) means a truncated capsule. The underlying
/// source is available again at the boundary.
#[derive(Debug)]
pub struct CapsulePayload<S>(ReadLimit<S, u64>);

impl<S> CapsulePayload<S> {
    /// The number of bytes of this value yet to be read.
    pub const fn remaining(&self) -> u64 {
        *self.0.quota()
    }

    /// Returns the source at the end of the value.
    ///
    /// # Errors
    ///
    /// Returns the payload itself if there are still bytes to consume.
    pub fn into_source(self) -> Result<S, Self> {
        if self.remaining() == 0 {
            Ok(self.0.into_parts().io)
        } else {
            Err(self)
        }
    }
}

impl<S> MapIo for CapsulePayload<S> {
    type Io = S;
    type With<U> = CapsulePayload<U>;

    fn map_io<U>(self, map: impl FnOnce(S) -> U) -> Self::With<U> {
        let parts = self.0.into_parts();
        CapsulePayload(ReadLimit::new(map(parts.io), parts.quota))
    }
}

impl<S: Receiver + Unpin> Receiver for CapsulePayload<S> {
    type Family = <ReadLimit<S, u64> as Receiver>::Family;

    fn view<'v>(self: Pin<&'v mut Self>) -> <Self::Family as ReceiverFamily>::ReceiverView<'v>
    where
        Self::Family: 'v,
    {
        Pin::new(&mut self.get_mut().0).view()
    }
}

impl<A: ReceiverAccess> ProvideAccess for CapsulePayload<A> {
    type AccessFamily = <ReadLimit<A, u64> as ProvideAccess>::AccessFamily;
    type Lentness = A::Lentness;

    fn access_plan<'a>(
        &'a mut self,
    ) -> impl AccessPlan<'a, Family = Self::AccessFamily, Lentness = Self::Lentness> {
        self.0.access_plan()
    }
}

/// A decoder expecting a capsule could not read its header as the chosen type.
#[derive(Snafu)]
#[snafu(module)]
pub enum DecodeCapsuleError<E, T, M = ()> {
    /// There was no capsule. Use [`crate::read_capsule_header`] to accept
    /// a clean end between capsules.
    #[snafu(display("expected a capsule before the end of the stream"))]
    End,
    /// A field could not be read.
    #[snafu(display("could not read the capsule header"))]
    Header {
        /// Which field failed and why.
        source: ReadCapsuleHeaderError<E>,
    },
    /// The type field did not match the requested type. The header was read,
    /// and the value follows.
    #[snafu(transparent)]
    Type {
        /// The original header, and why its type could not be represented.
        source: ChangeCapsuleTypeError<CapsuleHeader<M>, T>,
    },
}

impl<'x, A, T, M> DecodeOn<&'x mut A> for CapsuleHeader<M, T>
where
    A: ReceiverAccess<Family: Read<Metadata = M>>,
    M: Combine,
    T: Copy + Into<VarInt> + TryFrom<VarInt>,
{
    type Error = DecodeCapsuleError<<A::Family as Read>::Error, T::Error, M>;
    type DecodingOn = impl Future<Output = Result<Self, Self::Error>>;

    fn decode_on(io: &'x mut A) -> Self::DecodingOn {
        async move {
            let raw = io
                .read_capsule_header()
                .await
                .context(decode_capsule_error::HeaderSnafu)?
                .ok_or(DecodeCapsuleError::End)?;
            Ok(raw.try_into_type()?)
        }
    }
}

/// Decodes the header and keeps the source for reading the payload later.
impl<'x, A, T, M> DecodeOn<&'x mut A> for Capsule<T, CapsulePayload<A>, M>
where
    A: ReceiverAccess<Family: Read<Metadata = M>>,
    M: Combine,
    T: Copy + Into<VarInt> + TryFrom<VarInt>,
{
    type Error = DecodeCapsuleError<<A::Family as Read>::Error, T::Error, M>;
    type Decoded = KeepsIo<Self>;
    type DecodingOn = impl Future<Output = Result<Self::Decoded, Self::Error>>;

    fn decode_on(io: &'x mut A) -> Self::DecodingOn {
        async move {
            let header = CapsuleHeader::<M, T>::decode_on(io).await?;
            Ok(KeepsIo::new(|source| Capsule {
                payload: CapsulePayload(header.value_limit(source)),
                header,
            }))
        }
    }
}

// The metadata of the header does not have to be `Debug`, as in
// `ChangeCapsuleTypeError`.
impl<E: fmt::Debug, T: fmt::Debug, M> fmt::Debug for DecodeCapsuleError<E, T, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::End => f.write_str("End"),
            Self::Header { source } => f.debug_struct("Header").field("source", source).finish(),
            Self::Type { source } => f.debug_struct("Type").field("source", source).finish(),
        }
    }
}

/// A whole capsule did not decode.
#[derive(Snafu)]
#[snafu(module)]
pub enum DecodeWholeCapsuleError<E, T, P, M = ()> {
    /// The header was absent, invalid or of a different type.
    #[snafu(transparent)]
    Header {
        /// Why the header did not decode.
        source: DecodeCapsuleError<E, T, M>,
    },
    /// The payload decoder failed within the declared length.
    #[snafu(display("could not decode the capsule payload"))]
    Payload {
        /// The payload decoder's error.
        source: P,
    },
    /// The payload decoder returned successfully before the end of the value.
    /// This also catches a decoder that treats a premature EOF as success.
    #[snafu(display("capsule decoder left {remaining} bytes of the declared payload unread"))]
    Remaining {
        /// The part of the declared length the decoder did not consume.
        remaining: NonZeroU64,
    },
}

impl<E, T, P, M> fmt::Debug for DecodeWholeCapsuleError<E, T, P, M>
where
    E: fmt::Debug,
    T: fmt::Debug,
    P: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Header { source } => f.debug_struct("Header").field("source", source).finish(),
            Self::Payload { source } => f.debug_struct("Payload").field("source", source).finish(),
            Self::Remaining { remaining } => f
                .debug_struct("Remaining")
                .field("remaining", remaining)
                .finish(),
        }
    }
}

/// Decodes the value through a source that ends at the capsule boundary.
/// Every byte of the value must be consumed (RFC 9297 §3.3).
impl<'x, A, T, P, M, E> DecodeOn<&'x mut A> for Capsule<T, P, M>
where
    A: ReceiverAccess<Family: Read<Metadata = M>>,
    M: Combine,
    T: Copy + Into<VarInt> + TryFrom<VarInt>,
    P: for<'q> DecodeFrom<ReadLimit<&'x mut A, u64, &'q mut u64>, Error = E>,
{
    type Error = DecodeWholeCapsuleError<<A::Family as Read>::Error, T::Error, E, M>;
    type DecodingOn = impl Future<Output = Result<Self, Self::Error>>;

    fn decode_on(io: &'x mut A) -> Self::DecodingOn {
        async move {
            let header = CapsuleHeader::<M, T>::decode_on(io).await?;
            let mut left = header.length().get();
            let payload = P::decode_from(ReadLimit::borrowing(io, &mut left))
                .await
                .context(decode_whole_capsule_error::PayloadSnafu)?;
            if let Some(remaining) = NonZeroU64::new(left) {
                return Err(DecodeWholeCapsuleError::Remaining { remaining });
            }
            Ok(Capsule { header, payload })
        }
    }
}
