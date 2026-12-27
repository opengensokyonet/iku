use super::*;
use crate::WebTransportCapsuleType;
use alloc::{string::ToString, vec::Vec};
use iku_capsule::{Capsule, CapsuleType, DecodeTlvError, DecodeToEndError};
use nitori_codec::prelude::*;
use sakuya_var_int::{VarInt, VarIntWidth, stream::ReadVarIntError};

fn var_int(value: u64) -> VarInt {
    VarInt::new(value).unwrap()
}

fn count(value: u64) -> StreamCount {
    StreamCount::try_from(var_int(value)).unwrap()
}

// Each capsule type is a four-byte integer, so its first byte on the wire is
// 0x19 | 0x80.
#[test]
fn each_capsule_has_the_bytes_of_the_draft() {
    macro_rules! check {
        ($kind:ident, $payload:ident, $value:expr, $wire:expr) => {{
            let kind = WebTransportCapsuleType::$kind.capsule_type();
            let capsule = Capsule::new(kind, $payload::new($value)).unwrap();
            let mut out = Vec::new();
            out.sync_encode_unpin(capsule).unwrap();
            assert_eq!(out, $wire);
            // The next capsule stays in the source.
            out.push(0xff);
            let mut input = out.as_slice();
            let read: Capsule<CapsuleType, $payload> = input.sync_decode_unpin().unwrap();
            assert_eq!(read, capsule);
            assert_eq!(input, [0xff]);
            let mut input = out.as_slice();
            let typed: Capsule<WebTransportCapsuleType, $payload> =
                input.sync_decode_unpin().unwrap();
            assert_eq!(typed.header.capsule_type(), WebTransportCapsuleType::$kind);
            assert_eq!(typed.try_into_type::<CapsuleType>().unwrap(), capsule);
            assert_eq!(input, [0xff]);
        }};
    }

    check!(
        MaxData,
        MaxData,
        var_int(0x1234),
        [0x99, 0x0b, 0x4d, 0x3d, 2, 0x52, 0x34]
    );
    check!(
        DataBlocked,
        DataBlocked,
        var_int(0x4321),
        [0x99, 0x0b, 0x4d, 0x41, 4, 0x80, 0, 0x43, 0x21]
    );
    check!(
        MaxStreamsBidirectional,
        MaxStreams,
        count(5),
        [0x99, 0x0b, 0x4d, 0x3f, 1, 5]
    );
    check!(
        MaxStreamsUnidirectional,
        MaxStreams,
        StreamCount::MAX,
        [0x99, 0x0b, 0x4d, 0x40, 8, 0xd0, 0, 0, 0, 0, 0, 0, 0]
    );
    check!(
        StreamsBlockedBidirectional,
        StreamsBlocked,
        count(63),
        [0x99, 0x0b, 0x4d, 0x43, 1, 63]
    );
    check!(
        StreamsBlockedUnidirectional,
        StreamsBlocked,
        count(64),
        [0x99, 0x0b, 0x4d, 0x44, 2, 0x40, 64]
    );
}

#[test]
fn a_longer_encoding_is_accepted_and_written_back() {
    let wire: &[u8] = &[0x99, 0x0b, 0x4d, 0x3f, 0x40, 4, 0x80, 0, 0, 7];
    let mut input = wire;
    let capsule: Capsule<CapsuleType, MaxStreams> = input.sync_decode_unpin().unwrap();
    assert_eq!(capsule.payload.maximum_streams(), count(7));
    assert_eq!(
        capsule.payload.maximum_streams.value.width(),
        VarIntWidth::Four
    );
    let mut out = Vec::new();
    out.sync_encode_unpin(capsule).unwrap();
    assert_eq!(out, wire);

    let mut input: &[u8] = &[0x40, 9];
    let limit: MaxData = input.sync_decode_unpin().unwrap();
    assert_eq!(limit.maximum_data(), var_int(9));
    assert_eq!(limit.maximum_data.value.width(), VarIntWidth::Two);
    assert_ne!(limit, MaxData::new(var_int(9)));
}

#[test]
fn a_new_capsule_takes_its_length_from_the_encoding_of_the_value() {
    let mut input: &[u8] = &[0x40, 7];
    let value: MaxStreams = input.sync_decode_unpin().unwrap();
    let kind = WebTransportCapsuleType::MaxStreamsBidirectional.capsule_type();
    let mut out = Vec::new();
    out.sync_encode_unpin(Capsule::new(kind, value).unwrap())
        .unwrap();
    assert_eq!(out, [0x99, 0x0b, 0x4d, 0x3f, 2, 0x40, 7]);
}

#[test]
fn a_length_that_differs_from_the_encoding_is_malformed() {
    // The integer needs two bytes, the capsule has one. The byte after it
    // belongs to the next capsule and must not complete the integer.
    let mut input: &[u8] = &[0x99, 0x0b, 0x4d, 0x3d, 1, 0x40, 9];
    let error = input
        .sync_decode_unpin::<Capsule<CapsuleType, MaxData>>()
        .unwrap_err();
    let DecodeTlvError::Payload {
        source:
            DecodeToEndError::Value {
                source: ReadVarIntError::Incomplete { source },
            },
    } = error
    else {
        panic!("{error:?}");
    };
    assert_eq!((source.expected(), source.completed()), (2, 1));
    assert_eq!(input, [9]);

    let mut input: &[u8] = &[0x99, 0x0b, 0x4d, 0x3f, 0];
    let error = input
        .sync_decode_unpin::<Capsule<CapsuleType, MaxStreams>>()
        .unwrap_err();
    assert!(
        matches!(
            error,
            DecodeTlvError::Payload {
                source: DecodeToEndError::Value {
                    source: DecodeMaximumStreamsError::Read {
                        source: ReadVarIntError::Incomplete { .. }
                    }
                }
            }
        ),
        "{error:?}"
    );

    // One byte is left after the integer.
    let mut input: &[u8] = &[0x99, 0x0b, 0x4d, 0x44, 2, 9, 9];
    let error = input
        .sync_decode_unpin::<Capsule<CapsuleType, StreamsBlocked>>()
        .unwrap_err();
    let DecodeTlvError::Payload {
        source: DecodeToEndError::Unread { left },
    } = error
    else {
        panic!("{error:?}");
    };
    assert_eq!(left.get(), var_int(1));
}

#[test]
fn a_stream_count_stops_at_2_60() {
    assert_eq!(StreamCount::MAX.get(), 1 << 60);
    assert_eq!(count(1 << 60), StreamCount::MAX);
    assert_eq!(VarInt::from(StreamCount::MAX), var_int(1 << 60));
    for value in [(1 << 60) + 1, (1 << 62) - 1] {
        let error = StreamCount::try_from(var_int(value)).unwrap_err();
        assert_eq!(error.value(), var_int(value));
    }
    assert_eq!(
        StreamCount::try_from(var_int((1 << 60) + 1))
            .unwrap_err()
            .to_string(),
        "stream count 1152921504606846977 exceeds 2^60"
    );

    // 2^60 + 1 in both capsules that carry the field.
    let wire: &[u8] = &[0xd0, 0, 0, 0, 0, 0, 0, 1];
    let mut input = wire;
    let limit = input.sync_decode_unpin::<MaxStreams>().unwrap_err();
    let mut input = wire;
    let blocked = input.sync_decode_unpin::<StreamsBlocked>().unwrap_err();
    for error in [limit, blocked] {
        let DecodeMaximumStreamsError::TooMany { source } = error else {
            panic!("{error:?}");
        };
        assert_eq!(source.value(), var_int((1 << 60) + 1));
    }
    // A number of bytes has no such bound.
    let mut input = wire;
    let limit: MaxData = input.sync_decode_unpin().unwrap();
    assert_eq!(limit.maximum_data(), var_int((1 << 60) + 1));
}

#[test]
fn whole_capsule_preserves_the_stream_count_violation() {
    let mut input = &[0x99, 0x0b, 0x4d, 0x3f, 8, 0xd0, 0, 0, 0, 0, 0, 0, 1, 99][..];
    let error = input
        .sync_decode_unpin::<Capsule<WebTransportCapsuleType, MaxStreams>>()
        .unwrap_err();
    let DecodeTlvError::Payload {
        source:
            DecodeToEndError::Value {
                source: DecodeMaximumStreamsError::TooMany { source },
            },
    } = error
    else {
        panic!("{error:?}")
    };
    assert_eq!(source.value(), var_int((1 << 60) + 1));
    assert_eq!(input, [99]);
}
