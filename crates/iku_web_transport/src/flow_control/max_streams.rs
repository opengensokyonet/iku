//! The WT_MAX_STREAMS capsule (draft-ietf-webtrans-http3-17 §5.6.2).

use super::stream_count::{DecodeMaximumStreamsError, StreamCount, decode_maximum_streams};
use nitori_call::ReceiverAccess;
use nitori_codec::{DecodeOn, EncodeInto as _, EncodeOn};
use nitori_io::{Combine, KnownLen, Read, Value, Write};
use sakuya_var_int::{VarIntField, stream::WriteVarIntError};

/// The value of a WT_MAX_STREAMS capsule: how many streams of one direction
/// type the peer may open in the session in total, closed ones included
/// (HTTP/3 §5.6.2).
///
/// The capsule type says which streams it counts:
/// [`MaxStreamsBidirectional`](crate::WebTransportCapsuleType::MaxStreamsBidirectional)
/// or
/// [`MaxStreamsUnidirectional`](crate::WebTransportCapsuleType::MaxStreamsUnidirectional).
/// Whether a value increases the limit that came before it, as it must, is for
/// the session to check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MaxStreams<M = ()> {
    /// Maximum Streams in its encoding, with its read metadata or write
    /// options.
    pub maximum_streams: Value<VarIntField<StreamCount>, M>,
}

impl MaxStreams {
    /// The value with `maximum_streams` in its shortest encoding.
    pub fn new(maximum_streams: StreamCount) -> Self {
        Self {
            maximum_streams: Value {
                value: VarIntField::shortest(maximum_streams),
                metadata: (),
            },
        }
    }
}

impl<M> MaxStreams<M> {
    /// The number of streams that the receiver of the capsule may open.
    pub const fn maximum_streams(&self) -> StreamCount {
        self.maximum_streams.value.get()
    }
}

impl<M> KnownLen for MaxStreams<M> {
    type Length = usize;

    fn known_len(&self) -> usize {
        self.maximum_streams.value.encoded_len()
    }
}

impl<'x, S, M> DecodeOn<&'x mut S> for MaxStreams<M>
where
    S: ReceiverAccess<Family: Read<Metadata = M>>,
    M: Combine,
{
    type Error = DecodeMaximumStreamsError<<S::Family as Read>::Error>;
    type DecodingOn = impl Future<Output = Result<Self, Self::Error>>;

    fn decode_on(io: &'x mut S) -> Self::DecodingOn {
        async move {
            Ok(Self {
                maximum_streams: decode_maximum_streams(io).await?,
            })
        }
    }
}

impl<'x, S, O> EncodeOn<&'x mut S> for MaxStreams<O>
where
    S: ReceiverAccess<Family: Write<O, Report: Combine>>,
{
    type Output = <S::Family as Write<O>>::Report;
    type Error = WriteVarIntError<<S::Family as Write<O>>::Error>;
    type EncodingOn = impl Future<Output = Result<Self::Output, Self::Error>>;

    fn encode_on(self, io: &'x mut S) -> Self::EncodingOn {
        self.maximum_streams.encode_into(io)
    }
}
