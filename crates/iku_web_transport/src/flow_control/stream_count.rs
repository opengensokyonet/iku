//! The Maximum Streams field, which WT_MAX_STREAMS and WT_STREAMS_BLOCKED
//! share (draft-ietf-webtrans-http3-17 §5.6.2, §5.6.3).

use core::fmt;
use nitori_call::ReceiverAccess;
use nitori_codec::DecodeFrom as _;
use nitori_io::{Combine, Read, Value};
use sakuya_var_int::{VarInt, VarIntField, stream::ReadVarIntError};
use snafu::{ResultExt as _, Snafu};

/// A cumulative number of streams of one direction type in a session: 0 to
/// 2<sup>60</sup>, since no stream ID past that count can be encoded (HTTP/3
/// §5.6.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StreamCount(VarInt);

impl StreamCount {
    /// The largest stream count, 2<sup>60</sup>.
    pub const MAX: Self = match VarInt::new(1 << 60) {
        Ok(value) => Self(value),
        // invariant: 2^60 is below 2^62, and a constant is evaluated at
        // compile time.
        Err(_) => unreachable!(),
    };

    /// The numeric value.
    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

impl TryFrom<VarInt> for StreamCount {
    type Error = StreamCountError;

    /// Accepts values up to [`StreamCount::MAX`].
    fn try_from(value: VarInt) -> Result<Self, Self::Error> {
        if value > Self::MAX.0 {
            return Err(StreamCountError { value });
        }
        Ok(Self(value))
    }
}

impl From<StreamCount> for VarInt {
    fn from(count: StreamCount) -> Self {
        count.0
    }
}

/// Formats the numeric value.
impl fmt::Display for StreamCount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

/// A number of streams is above [`StreamCount::MAX`].
///
/// An endpoint that receives such a value in a capsule closes the session with
/// WT_FLOW_CONTROL_ERROR if flow control is enabled for it (HTTP/3 §5.1,
/// §5.6.2, §5.6.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("stream count {value} exceeds 2^60"))]
pub struct StreamCountError {
    value: VarInt,
}

impl StreamCountError {
    /// The rejected value, above 2<sup>60</sup>.
    pub const fn value(self) -> VarInt {
        self.value
    }
}

/// The Maximum Streams field of a WT_MAX_STREAMS or WT_STREAMS_BLOCKED capsule
/// did not decode.
#[derive(Debug, Snafu)]
#[snafu(module)]
pub enum DecodeMaximumStreamsError<E> {
    /// The value ended inside the field, or reading failed. A capsule that is
    /// too short for its field is malformed (RFC 9297 §3.3).
    #[snafu(display("could not read the maximum streams"))]
    Read {
        /// Why.
        source: ReadVarIntError<E>,
    },
    /// The field is above 2<sup>60</sup>. This is an error of flow control and
    /// not a malformed capsule.
    #[snafu(transparent)]
    TooMany {
        /// The rejected value.
        source: StreamCountError,
    },
}

/// Reads a Maximum Streams field and keeps the width of its encoding.
pub(super) async fn decode_maximum_streams<F: Read<Metadata: Combine>, A>(
    io: &mut A,
) -> Result<Value<VarIntField<StreamCount>, F::Metadata>, DecodeMaximumStreamsError<F::Error>>
where
    A: ReceiverAccess<Family = F>,
{
    let field = Value::<VarIntField<VarInt>, F::Metadata>::decode_from(io)
        .await
        .context(decode_maximum_streams_error::ReadSnafu)?;
    let count = StreamCount::try_from(field.value.get())?;
    Ok(Value {
        // invariant: the count is the integer that was read at this width.
        value: VarIntField::new(count, field.value.width())
            .expect("the same integer fits its width"),
        metadata: field.metadata,
    })
}
