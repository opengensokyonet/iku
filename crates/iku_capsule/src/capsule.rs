//! Complete capsules and type conversions (RFC 9297 §3.2).

use crate::CapsuleHeader;
use nitori_call::{DirectAccess, IntoReceiverAccess, ProvideAccess, ReceiverAccess};
use nitori_codec::{
    BorrowedIo, DecodeFrom, DecodeOn, EncodeOn, Whole,
    payload::{PayloadMode, Staged},
    staged::{AttachIo, KeepsIo, MapIo, MapOk},
};
use nitori_io::{AtEnd, ExactLen, KnownLen};
use nitori_tlv::{ChangeTypeError, NewTlvError, Tlv};
use sakuya_var_int::{TypeFieldError, VarInt, VarIntField};

/// The source of a capsule value, bounded by the declared byte length.
pub type CapsulePayload<S> = nitori_codec::BoundedPayload<S, VarInt>;

type Length = VarIntField<VarInt>;
type Envelope<T, P, M = ()> = Tlv<VarIntField<T>, Length, P, M>;

/// One capsule (RFC 9297 §3.2). Use [`crate::CapsuleType`] to accept any type and
/// [`CapsulePayload`] to keep the source for reading the value in steps.
/// A whole-value decoder must consume exactly the declared length.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Capsule<T, P, M = ()> {
    /// The original type and length fields, including widths and metadata.
    pub header: CapsuleHeader<T, M>,
    /// The value of this capsule.
    pub payload: P,
}

impl<T, P, M> From<Envelope<T, P, M>> for Capsule<T, P, M> {
    fn from(value: Envelope<T, P, M>) -> Self {
        Self::with_header(value.header.into(), value.payload)
    }
}

impl<T, P, M> From<Capsule<T, P, M>> for Envelope<T, P, M> {
    fn from(value: Capsule<T, P, M>) -> Self {
        Self {
            header: value.header.into(),
            payload: value.payload,
        }
    }
}

impl<T: Copy + Into<VarInt> + TryFrom<VarInt>, P> Capsule<T, P> {
    // A length conversion may return a field with a caller-selected width.
    // Only fresh measurements discard it. Decoded envelopes retain both widths.
    fn from_measured(value: Tlv<T, Length, P>) -> Self {
        let header = CapsuleHeader::new(value.header.r#type.value, value.header.length.value.get());
        Self::with_header(header, value.payload)
    }

    /// Measures the payload and uses the shortest encoding for both fields,
    /// even when the measured length already carries a wider encoding.
    /// Returns [`NewTlvError::Length`] if the length cannot be represented.
    pub fn new(
        capsule_type: T,
        payload: P,
    ) -> Result<Self, NewTlvError<!, <Length as TryFrom<P::Length>>::Error>>
    where
        P: KnownLen,
        Length: TryFrom<P::Length>,
    {
        Tlv::new(capsule_type, payload).map(Self::from_measured)
    }

    /// Queries the exact remaining length without consuming the payload.
    /// As in [`Self::new`], both fields use their shortest encodings.
    /// [`NewTlvError::Measure`] reports a failed query and [`NewTlvError::Length`]
    /// reports a length outside the wire range.
    pub async fn new_async(
        capsule_type: T,
        payload: P,
    ) -> Result<
        Self,
        NewTlvError<
            <P::AccessFamily as AtEnd>::RemainderError,
            <Length as TryFrom<<P::AccessFamily as ExactLen>::Length>>::Error,
        >,
    >
    where
        P: ProvideAccess<AccessFamily: ExactLen>,
        Length: TryFrom<<P::AccessFamily as ExactLen>::Length>,
    {
        Tlv::new_async(capsule_type, payload)
            .await
            .map(Self::from_measured)
    }
}

impl<T, P, M> Capsule<T, P, M> {
    /// Preserves both supplied field widths and their metadata. Encoding
    /// checks the payload against the declared length.
    pub const fn with_header(header: CapsuleHeader<T, M>, payload: P) -> Self {
        Self { header, payload }
    }

    /// Removes only the header metadata, keeping both widths and the payload.
    pub fn without_metadata(self) -> Capsule<T, P> {
        Envelope::from(self).without_metadata().into()
    }

    /// Replaces the payload without changing the declared length or other fields.
    pub fn map_payload<Q>(self, map: impl FnOnce(P) -> Q) -> Capsule<T, Q, M> {
        Envelope::from(self).map_payload(map).into()
    }

    /// Changes only the type representation, returning the original capsule
    /// and its source on rejection or a change in code point.
    #[expect(
        clippy::type_complexity,
        reason = "keep the TLV rejection and the field conversion error visible to callers"
    )]
    pub fn try_into_type<U>(
        self,
    ) -> Result<Capsule<U, P, M>, ChangeTypeError<Self, TypeFieldError<U::Error>>>
    where
        T: Copy + Into<VarInt> + TryFrom<VarInt>,
        U: Copy + Into<VarInt> + TryFrom<VarInt>,
    {
        Envelope::from(self)
            .try_into_type::<VarIntField<U>>()
            .map(Into::into)
            .map_err(|error| ChangeTypeError {
                original: error.original.into(),
                source: error.source,
            })
    }
}

impl<T, P: MapIo, M> MapIo for Capsule<T, P, M> {
    type Io = P::Io;
    type With<U> = Capsule<T, P::With<U>, M>;
    fn map_io<U>(self, map: impl FnOnce(Self::Io) -> U) -> Self::With<U> {
        Envelope::from(self).map_io(map).into()
    }
}

/// The header's actual encoded width plus the declared payload length, in
/// `u128` bytes. A header is at most 16 bytes and the payload at most
/// 2<sup>62</sup> − 1 bytes, so the sum is exact even on 32-bit targets.
impl<T, P, M> KnownLen for Capsule<T, P, M> {
    type Length = u128;
    fn known_len(&self) -> u128 {
        self.header.known_len() + u128::from(self.header.length().get())
    }
}

impl<T, P, M> IntoReceiverAccess for Capsule<T, P, M>
where
    Self: Unpin,
{
    type Access = DirectAccess<Self>;
    fn into_receiver_access(self) -> Self::Access {
        DirectAccess(self)
    }
}

impl<A: BorrowedIo, T, P, M> EncodeOn<A> for Capsule<T, P, M>
where
    Envelope<T, P, M>: EncodeOn<A>,
{
    type Output = <Envelope<T, P, M> as EncodeOn<A>>::Output;
    type Error = <Envelope<T, P, M> as EncodeOn<A>>::Error;
    type Encoded = <Envelope<T, P, M> as EncodeOn<A>>::Encoded;
    type EncodingOn = <Envelope<T, P, M> as EncodeOn<A>>::EncodingOn;
    fn encode_on(self, io: A) -> Self::EncodingOn {
        Envelope::from(self).encode_on(io)
    }
}

// Whole payloads must see exactly the access that the caller lent us.
// Only a staged payload needs to return a vacant slot for the original IO.
trait ReadCapsule<A, V> {
    type Error;
    type Decoded;
    type Reading: Future<Output = Result<Self::Decoded, Self::Error>>;
    fn read(io: A) -> Self::Reading;
}

impl<A: BorrowedIo, T, P, M> ReadCapsule<A, Capsule<T, P, M>> for Whole<P>
where
    Envelope<T, P, M>: DecodeOn<A, Decoded = Envelope<T, P, M>>,
{
    type Error = <Envelope<T, P, M> as DecodeOn<A>>::Error;
    type Decoded = Capsule<T, P, M>;
    type Reading = impl Future<Output = Result<Self::Decoded, Self::Error>>;

    fn read(io: A) -> Self::Reading {
        MapOk::new(Envelope::decode_on(io), Capsule::from)
    }
}

impl<'a, S, T, M> ReadCapsule<&'a mut S, Capsule<T, CapsulePayload<S>, M>> for Staged
where
    Envelope<T, CapsulePayload<&'a mut S>, M>: DecodeFrom<&'a mut S>,
{
    type Error = <Envelope<T, CapsulePayload<&'a mut S>, M> as DecodeFrom<&'a mut S>>::Error;
    type Decoded = KeepsIo<Capsule<T, CapsulePayload<S>, M>>;
    type Reading = impl Future<Output = Result<Self::Decoded, Self::Error>>;

    fn read(io: &'a mut S) -> Self::Reading {
        MapOk::new(
            Envelope::decode_from(io),
            |value: Envelope<T, CapsulePayload<&'a mut S>, M>| {
                KeepsIo::new(|slot| value.map_io(|_| slot).into())
            },
        )
    }
}

impl<'a, S: ReceiverAccess, T, P, M, D, E> DecodeOn<&'a mut S> for Capsule<T, P, M>
where
    P: PayloadMode<&'a mut S, VarInt>,
    P::Mode: ReadCapsule<&'a mut S, Self, Decoded = D, Error = E>,
    D: AttachIo<S, Self>,
{
    type Error = E;
    type Decoded = D;
    // Keep the TLV decoder's private dispatch types out of the public future.
    type DecodingOn = impl Future<Output = Result<D, E>>;

    fn decode_on(io: &'a mut S) -> Self::DecodingOn {
        P::Mode::read(io)
    }
}
