//! A whole payload may implement decoding only for one concrete access.
mod support;

use iku_capsule::{Capsule, CapsuleType};
use nitori_call::DirectAccess;
use nitori_codec::{payload::PayloadAccess, prelude::*, staged::MapOk};
use nitori_tlv::Tlv;
use sakuya_var_int::{VarInt, VarIntField};
use support::run_ready;

type Source = DirectAccess<&'static [u8]>;
type Access<'v, 't, 'a, 'x> = PayloadAccess<'v, 't, 'a, &'x mut Source, VarInt>;

#[derive(Debug, PartialEq, Eq)]
struct Byte([u8; 1]);

impl<'i, 'v, 't, 'a, 'x> DecodeOn<&'i mut Access<'v, 't, 'a, 'x>> for Byte {
    type Error = <[u8; 1] as DecodeOn<&'i mut Access<'v, 't, 'a, 'x>>>::Error;
    type DecodingOn = MapOk<
        <[u8; 1] as DecodeOn<&'i mut Access<'v, 't, 'a, 'x>>>::DecodingOn,
        fn([u8; 1]) -> Self,
    >;

    fn decode_on(io: &'i mut Access<'v, 't, 'a, 'x>) -> Self::DecodingOn {
        MapOk::new(<[u8; 1]>::decode_on(io), Self)
    }
}

#[test]
fn capsule_and_tlv_lend_the_same_access_to_a_whole_payload() {
    type Envelope = Tlv<VarIntField<CapsuleType>, VarIntField<VarInt>, Byte>;
    let wire: &'static [u8] = &[0, 1, 42, 6, 0];
    let source = DirectAccess(wire);
    let envelope = run_ready(Envelope::decode_from(source)).unwrap();
    assert_eq!(envelope.payload, Byte([42]));

    let mut input = DirectAccess(wire);
    let capsule = run_ready(Capsule::<CapsuleType, Byte>::decode_on(&mut input)).unwrap();
    assert_eq!(input.0, [6, 0]);
    assert_eq!(capsule, envelope.into());
    let owned = run_ready(Capsule::<CapsuleType, Byte>::decode_from(DirectAccess(
        wire,
    )))
    .unwrap();
    assert_eq!(owned, capsule);
}
