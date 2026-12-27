use super::*;
use alloc::collections::BTreeSet;

fn type_of(value: u64) -> CapsuleType {
    CapsuleType::new(VarInt::new(value).unwrap())
}

#[test]
fn code_points_are_the_registered_ones() {
    use WebTransportCapsuleType as T;
    let registered = [
        (T::CloseSession, 0x2843),
        (T::DrainSession, 0x78ae),
        (T::Padding, 0x190B4D38),
        (T::ResetStream, 0x190B4D39),
        (T::StopSending, 0x190B4D3A),
        (T::StreamFin, 0x190B4D3B),
        (T::Stream, 0x190B4D3C),
        (T::MaxData, 0x190B4D3D),
        (T::MaxStreamData, 0x190B4D3E),
        (T::MaxStreamsBidirectional, 0x190B4D3F),
        (T::MaxStreamsUnidirectional, 0x190B4D40),
        (T::DataBlocked, 0x190B4D41),
        (T::StreamDataBlocked, 0x190B4D42),
        (T::StreamsBlockedBidirectional, 0x190B4D43),
        (T::StreamsBlockedUnidirectional, 0x190B4D44),
    ];
    assert_eq!(registered.len(), T::ALL.len());
    for (kind, code_point) in registered {
        assert_eq!(kind.capsule_type(), type_of(code_point), "{kind:?}");
        assert_eq!(CapsuleType::from(kind), type_of(code_point));
        assert_eq!(VarInt::from(kind), type_of(code_point).get());
        assert_eq!(T::try_from(type_of(code_point).get()), Ok(kind));
        assert_eq!(
            WebTransportCapsuleType::from_capsule_type(type_of(code_point)),
            Some(kind)
        );
    }
}

#[test]
fn every_type_round_trips_and_has_its_own_code_point() {
    let mut seen = BTreeSet::new();
    for kind in WebTransportCapsuleType::ALL {
        let capsule_type = kind.capsule_type();
        assert_eq!(
            WebTransportCapsuleType::from_capsule_type(capsule_type),
            Some(kind)
        );
        assert!(seen.insert(capsule_type), "{kind:?} repeats a code point");
    }
}

#[test]
fn all_is_in_the_order_of_the_code_points() {
    let code_points: alloc::vec::Vec<_> = WebTransportCapsuleType::ALL
        .map(|kind| kind.capsule_type().get().get())
        .into();
    assert!(code_points.is_sorted(), "{code_points:x?}");
}

#[test]
fn other_types_are_not_registered_by_webtransport() {
    for value in [
        0,
        1,
        0x2842,
        0x2844,
        0x78ad,
        0x78af,
        0x190B4D37,
        0x190B4D45,
        (1 << 62) - 1,
    ] {
        let raw = type_of(value).get();
        assert_eq!(
            WebTransportCapsuleType::try_from(raw),
            Err(UnclaimedTypeError { raw })
        );
        assert_eq!(
            WebTransportCapsuleType::from_capsule_type(type_of(value)),
            None,
            "{value:#x}"
        );
    }
    // DATAGRAM is registered by RFC 9297, not by WebTransport.
    assert_eq!(
        WebTransportCapsuleType::from_capsule_type(CapsuleType::DATAGRAM),
        None
    );
}
