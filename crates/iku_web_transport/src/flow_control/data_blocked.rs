//! The WT_DATA_BLOCKED capsule (draft-ietf-webtrans-http3-17 §5.6.5).

use nitori_call::ReceiverAccess;
use nitori_codec::{DecodeFrom as _, DecodeOn, EncodeInto as _, EncodeOn};
use nitori_io::{Combine, KnownLen, Read, Value, Write};
use sakuya_var_int::{
    VarInt, VarIntField,
    stream::{ReadVarIntError, WriteVarIntError},
};

/// The value of a WT_DATA_BLOCKED capsule: the limit of the session's data that
/// kept its sender from sending more (HTTP/3 §5.6.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DataBlocked<M = ()> {
    /// Maximum Data in its encoding, with its read metadata or write options.
    pub maximum_data: Value<VarIntField<VarInt>, M>,
}

impl DataBlocked {
    /// The value with `maximum_data` in its shortest encoding.
    pub fn new(maximum_data: VarInt) -> Self {
        Self {
            maximum_data: Value {
                value: VarIntField::shortest(maximum_data),
                metadata: (),
            },
        }
    }
}

impl<M> DataBlocked<M> {
    /// The limit at which the sender of the capsule was blocked.
    pub const fn maximum_data(&self) -> VarInt {
        self.maximum_data.value.get()
    }
}

impl<M> KnownLen for DataBlocked<M> {
    type Length = usize;

    fn known_len(&self) -> usize {
        self.maximum_data.value.encoded_len()
    }
}

impl<'x, S, M> DecodeOn<&'x mut S> for DataBlocked<M>
where
    S: ReceiverAccess<Family: Read<Metadata = M>>,
    M: Combine,
{
    type Error = ReadVarIntError<<S::Family as Read>::Error>;
    type DecodingOn = impl Future<Output = Result<Self, Self::Error>>;

    fn decode_on(io: &'x mut S) -> Self::DecodingOn {
        async move {
            Ok(Self {
                maximum_data: Value::decode_from(io).await?,
            })
        }
    }
}

impl<'x, S, O> EncodeOn<&'x mut S> for DataBlocked<O>
where
    S: ReceiverAccess<Family: Write<O, Report: Combine>>,
{
    type Output = <S::Family as Write<O>>::Report;
    type Error = WriteVarIntError<<S::Family as Write<O>>::Error>;
    type EncodingOn = impl Future<Output = Result<Self::Output, Self::Error>>;

    fn encode_on(self, io: &'x mut S) -> Self::EncodingOn {
        self.maximum_data.encode_into(io)
    }
}
