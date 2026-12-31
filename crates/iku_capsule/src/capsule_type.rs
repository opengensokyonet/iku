//! Capsule types and headers (RFC 9297 §3.2).

use core::fmt;
use nitori_call::{DirectAccess, IntoReceiverAccess};
use nitori_codec::{BorrowedIo, DecodeOn, EncodeOn, Widen, staged::MapOk};
use nitori_io::{KnownLen, Value};
use nitori_tlv::{ChangeTypeError, TlvHeader};
use sakuya_var_int::TypeFieldError;
use sakuya_var_int::{VarInt, VarIntField};

/// The type of a capsule: a variable-length integer (RFC 9297 §3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapsuleType(VarInt);

impl CapsuleType {
    /// `DATAGRAM` (0x00), which carries an HTTP datagram (RFC 9297 §3.5).
    pub const DATAGRAM: Self = Self(VarInt::ZERO);

    /// The type whose value is `value`.
    pub const fn new(value: VarInt) -> Self {
        Self(value)
    }

    /// The value.
    pub const fn get(self) -> VarInt {
        self.0
    }
}

impl From<VarInt> for CapsuleType {
    fn from(value: VarInt) -> Self {
        Self(value)
    }
}

impl From<CapsuleType> for VarInt {
    fn from(capsule_type: CapsuleType) -> Self {
        capsule_type.0
    }
}

impl fmt::Display for CapsuleType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x}", self.0.get())
    }
}

/// The header of a capsule: its type and the length of its value in bytes
/// (RFC 9297 §3.2), each with the width of its encoding.
///
/// The type field defaults to the raw [`CapsuleType`]. A protocol can
/// use its own type `T` instead, provided conversion to and from a [`VarInt`]
/// preserves the numeric value.
///
/// A header that is read keeps the widths it was read with, and writing it
/// writes them, so an intermediary forwards the header unmodified (§3.2).
/// [`CapsuleHeader::new`] takes the shortest widths, and
/// [`CapsuleHeader::with_widths`] the widths of its fields. Equality compares the
/// widths and field metadata too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CapsuleHeader<T = CapsuleType, M = ()> {
    /// Capsule Type with its read metadata or write options.
    pub capsule_type: Value<VarIntField<T>, M>,
    /// Capsule Length with its read metadata or write options.
    pub length: Value<VarIntField<VarInt>, M>,
}

impl<T: Copy + Into<VarInt> + TryFrom<VarInt>> CapsuleHeader<T> {
    /// The header of a capsule of `capsule_type` whose value is `length`
    /// bytes, both in their shortest encodings.
    pub fn new(capsule_type: T, length: VarInt) -> Self {
        Self::with_widths(
            VarIntField::shortest(capsule_type),
            VarIntField::shortest(length),
        )
    }
}

impl<T> CapsuleHeader<T> {
    /// The header with the type and the length in the widths that their
    /// fields hold.
    pub const fn with_widths(capsule_type: VarIntField<T>, length: VarIntField<VarInt>) -> Self {
        Self {
            capsule_type: Value {
                value: capsule_type,
                metadata: (),
            },
            length: Value {
                value: length,
                metadata: (),
            },
        }
    }
}

impl<M, T: Copy> CapsuleHeader<T, M> {
    /// Copies both fields with their original widths, leaving their metadata here.
    pub const fn without_metadata(&self) -> CapsuleHeader<T> {
        CapsuleHeader::with_widths(self.capsule_type_field(), self.length_field())
    }

    /// The type.
    pub const fn capsule_type(&self) -> T {
        self.capsule_type.value.get()
    }

    /// The type with the width of its encoding.
    pub const fn capsule_type_field(&self) -> VarIntField<T> {
        self.capsule_type.value
    }
}

impl<M, T> CapsuleHeader<T, M> {
    /// The length of the value in bytes.
    pub const fn length(&self) -> VarInt {
        self.length.value.get()
    }

    /// The length with the width of its encoding.
    pub const fn length_field(&self) -> VarIntField<VarInt> {
        self.length.value
    }
}

type Header<T, M> = TlvHeader<VarIntField<T>, VarIntField<VarInt>, M>;

impl<T, M> From<Header<T, M>> for CapsuleHeader<T, M> {
    fn from(header: Header<T, M>) -> Self {
        Self {
            capsule_type: header.r#type,
            length: header.length,
        }
    }
}

impl<T, M> From<CapsuleHeader<T, M>> for Header<T, M> {
    fn from(header: CapsuleHeader<T, M>) -> Self {
        Self {
            r#type: header.capsule_type,
            length: header.length,
        }
    }
}

impl<T: Copy + Into<VarInt> + TryFrom<VarInt>, M> CapsuleHeader<T, M> {
    /// Changes only the type representation. A rejection or a change in
    /// code point returns the original header with both fields intact.
    #[expect(
        clippy::type_complexity,
        reason = "keep the TLV rejection and the field conversion error visible to callers"
    )]
    pub fn try_into_type<U>(
        self,
    ) -> Result<CapsuleHeader<U, M>, ChangeTypeError<Self, TypeFieldError<U::Error>>>
    where
        U: Copy + Into<VarInt> + TryFrom<VarInt>,
    {
        Header::from(self)
            .try_into_type::<VarIntField<U>>()
            .map(Into::into)
            .map_err(|error| ChangeTypeError {
                original: error.original.into(),
                source: error.source,
            })
    }
}

/// Encoded size of the two fields alone, in `u128` bytes. Each field
/// occupies 1, 2, 4 or 8 bytes, including any preserved excess width.
impl<T, M> KnownLen for CapsuleHeader<T, M> {
    type Length = u128;
    fn known_len(&self) -> u128 {
        Widen::widen(self.capsule_type.known_len() + self.length.known_len())
    }
}

impl<T, M> IntoReceiverAccess for CapsuleHeader<T, M>
where
    Self: Unpin,
{
    type Access = DirectAccess<Self>;
    fn into_receiver_access(self) -> Self::Access {
        DirectAccess(self)
    }
}

impl<A: BorrowedIo, T, M, E, F> DecodeOn<A> for CapsuleHeader<T, M>
where
    Header<T, M>: DecodeOn<A, Decoded = Header<T, M>, Error = E, DecodingOn = F>,
    F: Future<Output = Result<Header<T, M>, E>>,
{
    type Error = E;
    type DecodingOn = MapOk<F, fn(Header<T, M>) -> Self>;
    fn decode_on(io: A) -> Self::DecodingOn {
        MapOk::new(Header::decode_on(io), Self::from)
    }
}

impl<A: BorrowedIo, T, M> EncodeOn<A> for CapsuleHeader<T, M>
where
    Header<T, M>: EncodeOn<A>,
{
    type Output = <Header<T, M> as EncodeOn<A>>::Output;
    type Error = <Header<T, M> as EncodeOn<A>>::Error;
    type Encoded = <Header<T, M> as EncodeOn<A>>::Encoded;
    type EncodingOn = <Header<T, M> as EncodeOn<A>>::EncodingOn;
    fn encode_on(self, io: A) -> Self::EncodingOn {
        Header::from(self).encode_on(io)
    }
}

#[cfg(test)]
mod tests;
