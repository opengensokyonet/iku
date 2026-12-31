use super::*;
use alloc::{string::ToString, vec::Vec};
use nitori_codec::prelude::*;
use sakuya_var_int::{VarIntField, VarIntWidth};

fn header_of(capsule_type: u64, length: u64) -> CapsuleHeader {
    CapsuleHeader::new(
        CapsuleType::new(VarInt::new(capsule_type).unwrap()),
        VarInt::new(length).unwrap(),
    )
}

#[test]
fn header_is_type_0x78ae_and_length_zero() {
    let header = DrainSession::header();
    assert_eq!(header.capsule_type().get().get(), 0x78ae);
    assert_eq!(header.length(), VarInt::ZERO);
    let mut out = Vec::new();
    out.sync_encode_unpin(header).unwrap();
    assert_eq!(out, [0x80, 0x00, 0x78, 0xae, 0x00]);
}

#[test]
fn own_header_is_accepted_and_survives_the_wire() {
    assert_eq!(
        DrainSession::from_header(DrainSession::header()),
        Ok(DrainSession)
    );
    let mut out = Vec::new();
    out.sync_encode_unpin(DrainSession::header()).unwrap();
    let mut input = out.as_slice();
    let read = input.sync_decode_unpin::<CapsuleHeader>().unwrap();
    assert_eq!(DrainSession::from_header(read), Ok(DrainSession));
    assert!(input.is_empty());
}

#[test]
fn empty_payload_fits_a_full_sink_and_leaves_the_next_header_alone() {
    use iku_capsule::Capsule;

    assert_eq!(DrainSession.known_len(), 0usize);
    let mut full: &mut [u8] = &mut [];
    full.sync_encode_unpin(DrainSession.into_receiver_access())
        .unwrap();

    let kind = WebTransportCapsuleType::DrainSession.capsule_type();
    let capsule = Capsule::new(kind, DrainSession).unwrap();
    assert_eq!(capsule.header, DrainSession::header());
    let mut wire = Vec::new();
    wire.sync_encode_unpin(capsule).unwrap();
    assert_eq!(wire, [0x80, 0, 0x78, 0xae, 0]);
    wire.extend_from_slice(&[0, 0]);
    let mut input = wire.as_slice();
    let header = input.sync_decode_unpin::<CapsuleHeader>().unwrap();
    assert_eq!(DrainSession::from_header(header), Ok(DrainSession));
    assert_eq!(input, [0, 0]);
}

#[test]
fn header_with_other_widths_is_accepted() {
    let wide = CapsuleHeader::with_widths(
        VarIntField::new(
            WebTransportCapsuleType::DrainSession.capsule_type(),
            VarIntWidth::Eight,
        )
        .unwrap(),
        VarIntField::new(VarInt::ZERO, VarIntWidth::Four).unwrap(),
    );
    assert_eq!(DrainSession::from_header(wide), Ok(DrainSession));
}

#[test]
fn header_of_another_type_is_not_a_drain_session() {
    for code_point in [0, 0x2843, 0x78ad, 0x190B4D38] {
        let capsule_type = CapsuleType::new(VarInt::new(code_point).unwrap());
        assert_eq!(
            DrainSession::from_header(header_of(code_point, 0)),
            Err(DrainSessionHeaderError::NotDrainSession { capsule_type })
        );
    }
    assert_eq!(
        DrainSession::from_header(header_of(0x2843, 0))
            .unwrap_err()
            .to_string(),
        "capsule type 0x2843 is not WT_DRAIN_SESSION (0x78ae)"
    );
}

#[test]
fn header_with_a_value_is_not_empty() {
    for length in [1, 4, (1 << 62) - 1] {
        let error = DrainSession::from_header(header_of(0x78ae, length)).unwrap_err();
        let DrainSessionHeaderError::NotEmpty { source } = error else {
            panic!("{length}: {error:?}");
        };
        assert_eq!(source.length(), VarInt::new(length).unwrap());
    }
    let error = DrainSession::from_header(header_of(0x78ae, 1)).unwrap_err();
    assert_eq!(
        error.to_string(),
        "the value of a WT_DRAIN_SESSION is not empty"
    );
    assert_eq!(
        core::error::Error::source(&error).unwrap().to_string(),
        "a WT_DRAIN_SESSION value of 1 bytes is not empty"
    );
}
