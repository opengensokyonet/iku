//! Writing a whole capsule within its declared length.

use super::{Capsule, CapsulePayloadSink};
use crate::{CapsuleHeader, WriteCapsuleHeaderError, write::encode_header};
use core::num::NonZeroU64;
use nitori_call::ReceiverAccess;
use nitori_codec::{EncodeInto, EncodeOn};
use nitori_io::{Combine, Write};
use sakuya_var_int::VarInt;
use snafu::{ResultExt as _, Snafu};

impl<'x, A, T, M> EncodeOn<&'x mut A> for CapsuleHeader<M, T>
where
    A: ReceiverAccess<Family: Write<M, Report: Combine>>,
    T: Copy + Into<VarInt> + TryFrom<VarInt>,
{
    type Output = <A::Family as Write<M>>::Report;
    type Error = WriteCapsuleHeaderError<<A::Family as Write<M>>::Error>;
    type EncodingOn = impl Future<Output = Result<Self::Output, Self::Error>>;

    fn encode_on(self, io: &'x mut A) -> Self::EncodingOn {
        encode_header(io, self)
    }
}

/// What encoding a capsule produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CapsuleOutput<R, O> {
    /// The combined write reports of the type and length.
    pub header: R,
    /// The output chosen by the payload encoder.
    pub payload: O,
}

/// The payload produced fewer bytes than the header declared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("capsule payload ended {missing} bytes short of its declared length {length}"))]
pub struct ShortCapsulePayloadError {
    length: VarInt,
    missing: NonZeroU64,
}

impl ShortCapsulePayloadError {
    /// The length declared in the header.
    pub const fn length(&self) -> VarInt {
        self.length
    }

    /// The number of bytes missing from the end.
    pub const fn missing(&self) -> NonZeroU64 {
        self.missing
    }
}

/// Encoding a capsule failed. If writing has begun, the sink may be
/// partway through the capsule.
#[derive(Debug, Snafu)]
#[snafu(module)]
pub enum EncodeCapsuleError<W, P> {
    /// A field of the header could not be written.
    #[snafu(transparent)]
    Header {
        /// The header encoder's error.
        source: WriteCapsuleHeaderError<W>,
    },
    /// The payload could not be encoded. The sink accepts no more bytes
    /// once the declared length is reached.
    #[snafu(display("could not encode the capsule payload"))]
    Payload {
        /// The payload encoder's error.
        source: P,
    },
    /// The encoder completed without filling the capsule.
    #[snafu(transparent)]
    ShortPayload {
        /// The declared length and the number of missing bytes.
        source: ShortCapsulePayloadError,
    },
}

impl<'x, A, T, P, M, O, E> EncodeOn<&'x mut A> for Capsule<T, P, M>
where
    A: ReceiverAccess<Family: Write<M, Report: Combine>>,
    T: Copy + Into<VarInt> + TryFrom<VarInt>,
    P: for<'q> EncodeInto<CapsulePayloadSink<'q, A>, Output = O, Error = E>,
{
    type Output = CapsuleOutput<<A::Family as Write<M>>::Report, O>;
    type Error = EncodeCapsuleError<<A::Family as Write<M>>::Error, E>;
    type EncodingOn = impl Future<Output = Result<Self::Output, Self::Error>>;

    fn encode_on(self, io: &'x mut A) -> Self::EncodingOn {
        async move {
            let length = self.header.length();
            let header = self.header.encode_on(io).await?;
            let mut left = length.get();
            let payload = self
                .payload
                .encode_into(CapsulePayloadSink::borrowing(io, &mut left))
                .await
                .context(encode_capsule_error::PayloadSnafu)?;
            if let Some(missing) = NonZeroU64::new(left) {
                return Err(ShortCapsulePayloadError { length, missing }.into());
            }
            Ok(CapsuleOutput { header, payload })
        }
    }
}
