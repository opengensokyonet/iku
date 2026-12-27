//! A downstream registry can check its claims without enabling const traits.
use iku_capsule::{Capsule, CapsuleHeader, CapsuleType, ReadHeaderError, TypeFieldError};
use nitori_codec::prelude::*;
use nitori_hetero::{List, sum};
use nitori_tlv::{ClaimedValues, TypeField, TypePart, TypeSet, UnclaimedTypeError};
use sakuya_var_int::{VarInt, VarIntWidth};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Extension<const N: u32>;

impl<const N: u32> TypeField for Extension<N> {
    type Raw = VarInt;
    type Error = UnclaimedTypeError<VarInt>;
    fn to_raw(&self) -> VarInt {
        VarInt::from_u32(N)
    }
    fn try_from_raw(raw: VarInt) -> Result<Self, Self::Error> {
        if raw == VarInt::from_u32(N) {
            Ok(Self)
        } else {
            Err(UnclaimedTypeError { raw })
        }
    }
}

impl<const N: u32> TypePart<VarInt> for Extension<N> {
    type Type = Self;
    const CLAIMED: ClaimedValues<VarInt> =
        ClaimedValues::new(&[VarInt::from_u32(N)..=VarInt::from_u32(N)]);
}

#[derive(Debug, Clone, Copy)]
enum Empty {}
impl TypePart<VarInt> for Empty {
    type Type = Self;
    const CLAIMED: ClaimedValues<VarInt> = ClaimedValues::NONE;
}
impl TypeField for Empty {
    type Raw = VarInt;
    type Error = UnclaimedTypeError<VarInt>;
    fn to_raw(&self) -> VarInt {
        match *self {}
    }
    fn try_from_raw(raw: VarInt) -> Result<Self, Self::Error> {
        Err(UnclaimedTypeError { raw })
    }
}

type Parts = List![
    Extension<0>,
    Extension<1>,
    Extension<2>,
    Extension<3>,
    Extension<4>,
    Extension<5>,
    Extension<6>,
    Extension<7>,
    Extension<8>
];
const _: () = {
    assert!(Parts::CLAIMS_VALID);
    assert!(Parts::CLAIMED.contains(CapsuleType::DATAGRAM.get()));
    assert!(Parts::CLAIMED.contains(VarInt::from_u32(8)));
    assert!(<List![Extension<8>, Empty, Extension<0>] as TypeSet<VarInt>>::CLAIMS_VALID);
    assert!(!<List![Extension<0>, Extension<8>, Extension<0>] as TypeSet<VarInt>>::CLAIMS_VALID);
};

// The registry interprets the number. VarIntField retains the wire width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Kind(<Parts as TypeSet<VarInt>>::Type);
impl TryFrom<VarInt> for Kind {
    type Error = UnclaimedTypeError<VarInt>;
    fn try_from(raw: VarInt) -> Result<Self, Self::Error> {
        TypeField::try_from_raw(raw).map(Self)
    }
}
impl From<Kind> for VarInt {
    fn from(kind: Kind) -> Self {
        kind.0.to_raw()
    }
}

#[test]
fn registry_decodes_both_ends_and_rejects_unknown_types_after_the_length() {
    let mut bytes = &[0, 0, 0x40, 8, 1, 42, 9, 1, 99][..];
    let first = bytes.sync_decode_unpin::<CapsuleHeader>().unwrap();
    let first = first.try_into_type::<Kind>().unwrap();
    assert_eq!(sum::get(&first.capsule_type().0), Some(&Extension::<0>));
    let next = bytes.sync_decode_unpin::<Capsule<Kind, [u8; 1]>>().unwrap();
    assert_eq!(
        sum::get(&next.header.capsule_type().0),
        Some(&Extension::<8>)
    );
    assert_eq!(next.header.capsule_type_field().width(), VarIntWidth::Two);
    assert_eq!(next.payload, [42]);
    let mut out = Vec::new();
    out.sync_encode_unpin(next).unwrap();
    assert_eq!(out, [0x40, 8, 1, 42]);
    assert!(matches!(bytes.sync_decode_unpin::<CapsuleHeader<Kind>>(),
        Err(ReadHeaderError::InvalidType {
            header, source: TypeFieldError::Unrecognized { source, .. }
        })
        if header.length.value.get().get() == 1 && source.raw.get() == 9));
    assert_eq!(bytes, [99]);
}
