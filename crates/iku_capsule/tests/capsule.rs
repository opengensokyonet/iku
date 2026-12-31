//! Constructing, interpreting and forwarding one RFC 9297 capsule.

mod support;
use support::run_ready;

use bytes::BufMut;
use core::{
    num::NonZeroUsize,
    pin::Pin,
    task::{Context, Poll},
};
use iku_capsule::{
    Capsule, CapsuleHeader, CapsulePayload, CapsuleType, DecodeTlvError, DecodeToEndError,
    NewTlvError, PayloadError, ReadHeaderError, TypeFieldError,
};
use nitori_call::{DirectAccess, family_receiver};
use nitori_codec::{payload::Chunks, prelude::*};
use nitori_io::{Combine, KnownLen, Read, ReadSegment, Value, adapters::ReadSkip};
use sakuya_var_int::{VarInt, VarIntField, VarIntWidth};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Notice {
    Ping,
    Pong,
}

impl From<Notice> for VarInt {
    fn from(value: Notice) -> Self {
        Self::from_u32(match value {
            Notice::Ping => 5,
            Notice::Pong => 6,
        })
    }
}

impl TryFrom<VarInt> for Notice {
    type Error = VarInt;
    fn try_from(value: VarInt) -> Result<Self, Self::Error> {
        match value.get() {
            5 => Ok(Self::Ping),
            6 => Ok(Self::Pong),
            _ => Err(value),
        }
    }
}

#[test]
fn known_and_queried_lengths_produce_the_same_shortest_capsule() {
    let original = Capsule::new(Notice::Ping, *b"abc").unwrap();
    assert_eq!(original.header.capsule_type(), Notice::Ping);
    assert_eq!(original.header.length(), VarInt::from_u32(3));
    assert_eq!(original.known_len(), 5);

    let chunks = Chunks {
        source: DirectAccess(&b"abc"[..]),
        chunk_maximum: NonZeroUsize::MIN,
    };
    let queried = run_ready(Capsule::new_async(Notice::Ping, chunks)).unwrap();
    assert_eq!(queried.header, original.header);
    let mut wire = Vec::new();
    wire.sync_encode_unpin(queried).unwrap();
    assert_eq!(wire, b"\x05\x03abc");
    let mut input = wire.as_slice();
    let decoded = run_ready(input.decode_unpin::<Capsule<Notice, [u8; 3]>>()).unwrap();
    assert_eq!(decoded, original);
    assert!(input.is_empty());
}

#[derive(Debug)]
struct Measure<L>(L);
impl<L: Copy> KnownLen for Measure<L> {
    type Length = L;
    fn known_len(&self) -> L {
        self.0
    }
}

#[test]
fn fresh_lengths_discard_excess_width_but_forwarding_preserves_it() {
    let wide = VarIntField::new(VarInt::from_u32(3), VarIntWidth::Eight).unwrap();
    let fresh = Capsule::new(Notice::Ping, Measure(wide))
        .unwrap()
        .map_payload(|_| *b"abc");
    let queried = run_ready(Capsule::new_async(
        Notice::Ping,
        DirectAccess(Measure(wide)),
    ))
    .unwrap();
    assert_eq!(queried.header, fresh.header);
    let forwarded = Capsule::with_header(
        CapsuleHeader::with_widths(
            VarIntField::new(Notice::Ping, VarIntWidth::Four).unwrap(),
            wide,
        ),
        *b"abc",
    );
    for (capsule, expected) in [
        (fresh, &b"\x05\x03abc"[..]),
        (forwarded, &b"\x80\0\0\x05\xc0\0\0\0\0\0\0\x03abc"[..]),
    ] {
        let mut wire = Vec::new();
        wire.sync_encode_unpin(capsule).unwrap();
        assert_eq!(wire, expected);
        assert_eq!(capsule.known_len(), wire.len() as u128);
        let mut input = wire.as_slice();
        assert_eq!(
            input
                .sync_decode_unpin::<Capsule<Notice, [u8; 3]>>()
                .unwrap(),
            capsule
        );
        assert!(input.is_empty());
    }
}

#[test]
fn both_constructors_use_the_shortest_width_at_each_boundary() {
    use VarIntWidth::{Eight, Four, One, Two};
    for (n, width, header_bytes) in [
        (0, One, 2u128),
        (63, One, 2),
        (64, Two, 4),
        (16383, Two, 4),
        (16384, Four, 8),
        ((1 << 30) - 1, Four, 8),
        (1 << 30, Eight, 16),
        (VarInt::MAX.get(), Eight, 16),
    ] {
        let kind = CapsuleType::new(VarInt::new(n).unwrap());
        let known = Capsule::new(kind, Measure(u128::from(n))).unwrap();
        let queried = run_ready(Capsule::new_async(kind, DirectAccess(Measure(n)))).unwrap();
        assert_eq!(known.header, queried.header);
        assert_eq!(known.header.capsule_type_field().width(), width);
        assert_eq!(known.header.length_field().width(), width);
        let header_len: u128 = known.header.known_len();
        let total: u128 = known.known_len();
        assert_eq!(header_len, header_bytes);
        assert_eq!(total, header_bytes + u128::from(n));
        assert_eq!(queried.known_len(), total);
    }
}

#[test]
fn lengths_use_the_full_wire_range_before_any_payload_is_needed() {
    let maximum = VarInt::MAX.get();
    let capsule = Capsule::new(CapsuleType::new(VarInt::MAX), Measure(maximum)).unwrap();
    assert_eq!(capsule.header.length(), VarInt::MAX);
    assert_eq!(capsule.known_len(), u128::from(maximum) + 16);
    let NewTlvError::Length { source } =
        Capsule::new(Notice::Ping, Measure(maximum + 1)).unwrap_err();
    assert_eq!(source.value(), maximum + 1);
    let NewTlvError::Length { source } =
        Capsule::new(Notice::Ping, Measure(u128::MAX)).unwrap_err();
    assert_eq!(source.value(), u128::MAX);
    assert!(matches!(
        run_ready(Capsule::new_async(Notice::Pong, DirectAccess(Measure(u64::MAX)))),
        Err(NewTlvError::Length { source }) if source.value() == u64::MAX
    ));
}

#[test]
fn a_staged_value_lends_only_its_payload_and_returns_the_original_source() {
    // The type is two bytes, the length four. A second capsule follows.
    let wire: &[u8] = &[0x40, 5, 0x80, 0, 0, 2, 7, 8, 6, 0];
    let first = run_ready(Capsule::<CapsuleType, CapsulePayload<_>>::decode_from(wire)).unwrap();
    let first = first.try_into_type::<Notice>().unwrap();
    assert_eq!(first.header.capsule_type(), Notice::Ping);
    assert_eq!(first.header.capsule_type_field().width(), VarIntWidth::Two);
    assert_eq!(first.header.length_field().width(), VarIntWidth::Four);
    assert_eq!(first.known_len(), 8);
    let mut payload = first.payload.into_source().unwrap_err();
    assert_eq!(payload.remaining().get(), 2);
    assert_eq!(payload.sync_decode_unpin::<[u8; 1]>().unwrap(), [7]);
    assert_eq!(payload.remaining().get(), 1);
    assert_eq!(payload.sync_decode_unpin::<[u8; 1]>().unwrap(), [8]);
    assert_eq!(payload.remaining().get(), 0);
    assert!(payload.sync_decode_unpin::<[u8; 1]>().is_err());
    let mut rest = payload.into_source().unwrap();
    let empty = rest
        .sync_decode_unpin::<Capsule<Notice, [u8; 0]>>()
        .unwrap();
    assert_eq!(empty.header.capsule_type(), Notice::Pong);
    assert!(rest.is_empty());
}

#[test]
fn forwarding_a_staged_payload_preserves_the_wire_and_does_not_copy_the_next_header() {
    let wire: &[u8] = &[0x40, 5, 0x40, 3, 1, 2, 3, 6, 0];
    let mut source = DirectAccess(wire);
    let capsule = run_ready(Capsule::<Notice, CapsulePayload<_>>::decode_from(
        &mut source,
    ))
    .unwrap();
    let forwarded = capsule.map_payload(|source| Chunks {
        source,
        chunk_maximum: NonZeroUsize::MIN,
    });
    let mut output = Vec::new();
    output.sync_encode_unpin(forwarded).unwrap();
    assert_eq!(output, &wire[..7]);
    assert_eq!(source.into_inner(), &wire[7..]);
}

#[test]
fn a_short_source_cannot_be_taken_for_the_next_capsule() {
    let mut payload = run_ready(Capsule::<Notice, CapsulePayload<_>>::decode_from(
        &[5, 2, 9][..],
    ))
    .unwrap()
    .payload;
    assert!(payload.sync_decode_unpin::<[u8; 2]>().is_err());
    assert_eq!(payload.into_source().unwrap_err().remaining().get(), 1);
}

#[test]
fn a_complete_decoder_must_consume_exactly_the_declared_value() {
    let mut input: &[u8] = &[5, 2, 1, 2, 6, 0];
    let error = input
        .sync_decode_unpin::<Capsule<Notice, [u8; 1]>>()
        .unwrap_err();
    assert!(matches!(error, DecodeTlvError::Payload {
            source: DecodeToEndError::Unread { left }
        } if left.get().get() == 1));
    assert_eq!(input, &[2, 6, 0]);
    let mut input: &[u8] = &[5, 2, 1, 2, 6, 0];
    assert!(matches!(
        input.sync_decode_unpin::<Capsule<Notice, [u8; 3]>>(),
        Err(DecodeTlvError::Payload {
            source: DecodeToEndError::Value { .. }
        })
    ));
    assert_eq!(input, &[6, 0]);
    let mut input: &[u8] = &[5, 2, 1];
    assert!(matches!(
        input.sync_decode_unpin::<Capsule<Notice, [u8; 2]>>(),
        Err(DecodeTlvError::Payload {
            source: DecodeToEndError::Value { .. }
        })
    ));
}

#[test]
fn absent_malformed_and_unrecognized_headers_are_distinct() {
    let mut input: &[u8] = &[];
    assert!(
        input
            .sync_decode_unpin::<Option<CapsuleHeader>>()
            .unwrap()
            .is_none()
    );
    assert!(matches!(input.sync_decode_unpin::<CapsuleHeader>(),
        Err(ReadHeaderError::Type { source }) if source.is_incomplete() && source.completed() == 0));
    let mut input: &[u8] = &[7, 0x40];
    assert!(matches!(input.sync_decode_unpin::<CapsuleHeader<Notice>>(),
        Err(ReadHeaderError::Length { source }) if source.is_incomplete() && source.completed() == 1));
    let mut input: &[u8] = &[7, 1, 9];
    let result = input.sync_decode_unpin::<Capsule<Notice, [u8; 1]>>();
    assert!(matches!(result, Err(DecodeTlvError::Header {
        source: ReadHeaderError::InvalidType {
            source: TypeFieldError::Unrecognized { value, source }, ..
        }
    }) if source.get() == 7 && value == source));
    assert_eq!(input, &[9]);
}

#[test]
fn the_value_of_an_unrecognized_type_can_be_skipped() {
    for (wire, next) in [([7u8, 2, 5, 0, 6, 0], 6), ([7, 0, 5, 0, 6, 0], 5)] {
        let mut input = &wire[..];
        let Err(ReadHeaderError::InvalidType { header, .. }) =
            input.sync_decode_unpin::<CapsuleHeader<Notice>>()
        else {
            panic!("the type is unknown")
        };
        assert_eq!(header.r#type.value.get().get(), 7);
        let mut rest =
            run_ready(CapsulePayload::new(input, header.length.value.get()).finish()).unwrap();
        let header = rest.sync_decode_unpin::<CapsuleHeader>().unwrap();
        assert_eq!(header.capsule_type().get().get(), next);
    }
}

#[test]
fn skipping_a_truncated_datagram_preserves_the_full_shortfall() {
    let value = run_ready(Capsule::<CapsuleType, CapsulePayload<_>>::decode_from(
        &b"\0\xff\xff\xff\xff\xff\xff\xff\xffab"[..],
    ))
    .unwrap();
    assert_eq!(value.header.capsule_type(), CapsuleType::DATAGRAM);
    assert!(matches!(run_ready(value.payload.finish()),
            Err(PayloadError::Truncated { missing }) if missing.get().get() == VarInt::MAX.get() - 2));
}

#[test]
fn an_unrecognized_type_keeps_the_noncopy_metadata_of_the_header() {
    let mut input = Marked {
        wire: &[0x40, 7, 1, 9],
        offset: 0,
    };
    let Err(DecodeTlvError::Header {
        source: ReadHeaderError::InvalidType { header, .. },
    }) = run_ready(
        input.decode_unpin::<Capsule<Notice, Value<VarIntField<VarInt>, Positions>, Positions>>(),
    )
    else {
        panic!("the type is unknown");
    };
    assert_eq!(input.offset, 3);
    assert_eq!(header.r#type.value.width(), VarIntWidth::Two);
    assert_eq!(header.r#type.metadata.0, [0, 1]);
    assert_eq!(header.length.metadata.0, [2]);
}

// This deliberately lossy conversion accepts every number as zero.
#[derive(Debug, Clone, Copy)]
struct Zero;
impl From<VarInt> for Zero {
    fn from(_: VarInt) -> Self {
        Self
    }
}
impl From<Zero> for VarInt {
    fn from(_: Zero) -> Self {
        Self::ZERO
    }
}

#[test]
fn failed_conversions_return_the_same_noncopy_payload_and_header() {
    let wire: &[u8] = &[0x40, 7, 0x40, 1, 0xff];
    let mut input = wire;
    let capsule = input
        .sync_decode_unpin::<Capsule<CapsuleType, [u8; 1]>>()
        .unwrap()
        .map_payload(Vec::from);
    let ptr = capsule.payload.as_ptr();
    let rejected = capsule.try_into_type::<Notice>().unwrap_err();
    assert!(matches!(
        rejected.source,
        TypeFieldError::Unrecognized { .. }
    ));
    let changed = rejected.original.try_into_type::<Zero>().unwrap_err();
    assert!(
        matches!(changed.source, TypeFieldError::Changed { value, converted }
        if value.get() == 7 && converted == VarInt::ZERO)
    );
    assert_eq!(changed.original.payload.as_ptr(), ptr);
    let mut output = Vec::new();
    output.sync_encode_unpin(changed.original).unwrap();
    assert_eq!(output, wire);
}

// Deliberately neither Debug nor Unpin. Diagnostics must not print metadata.
#[derive(Default, PartialEq, Eq)]
struct Positions(Vec<usize>, core::marker::PhantomPinned);
impl Combine for Positions {
    fn combine(mut self, next: Self) -> Self {
        self.0.extend(next.0);
        self
    }
}

#[derive(Debug)]
struct Marked<'a> {
    wire: &'a [u8],
    offset: usize,
}
family_receiver!(impl ['a] for Marked<'a>);
impl Read for Marked<'_> {
    type Metadata = Positions;
    type Error = !;
    fn poll_read<'v, B: BufMut + ?Sized>(
        host: Pin<&mut Self::ReceiverView<'v>>,
        _: &mut Context<'_>,
        buffer: &mut B,
    ) -> Poll<nitori_io::ReadResult<Self>>
    where
        Self: 'v,
    {
        let input = host.get_pin_mut().get_mut();
        if !buffer.has_remaining_mut() || input.offset == input.wire.len() {
            return Poll::Ready(Ok(None));
        }
        let offset = input.offset;
        buffer.put_u8(input.wire[offset]);
        input.offset += 1;
        Poll::Ready(Ok(Some(ReadSegment {
            count: NonZeroUsize::MIN,
            metadata: Positions(vec![offset], core::marker::PhantomPinned),
        })))
    }
}

#[test]
fn an_owned_source_survives_nonempty_and_empty_unknown_capsules() {
    let wire = &[
        0x40, 7, 0x80, 0, 0, 2, 5, 0, // Unknown, with a header-like payload.
        0x40, 8, 0x80, 0, 0, 0, // Unknown, empty.
        6, 1, 9, // Pong.
    ];
    let mut source = ReadSkip::new(Marked { wire, offset: 0 });
    for (start, code, length) in [(0, 7, 2), (8, 8, 0)] {
        let raw =
            run_ready(Capsule::<CapsuleType, CapsulePayload<_>, Positions>::decode_from(source))
                .unwrap();
        let Err(error) = raw.try_into_type::<Notice>() else {
            panic!("unknown notice")
        };
        assert!(matches!(
            error.source,
            TypeFieldError::Unrecognized { value, .. } if value.get() == code
        ));
        let Capsule { header, payload } = error.original;
        assert_eq!(header.capsule_type_field().width(), VarIntWidth::Two);
        assert_eq!(header.length_field().width(), VarIntWidth::Four);
        assert_eq!(header.capsule_type.metadata.0, [start, start + 1]);
        assert_eq!(
            header.length.metadata.0,
            [start + 2, start + 3, start + 4, start + 5]
        );
        assert_eq!(payload.remaining().get(), length);
        source = run_ready(payload.finish()).unwrap();
    }
    let raw = run_ready(Capsule::<CapsuleType, CapsulePayload<_>, Positions>::decode_from(source))
        .unwrap();
    let mut pong = raw.try_into_type::<Notice>().unwrap();
    assert_eq!(pong.header.capsule_type(), Notice::Pong);
    assert_eq!(pong.header.capsule_type.metadata.0, [14]);
    assert_eq!(pong.header.length.metadata.0, [15]);
    assert_eq!(
        run_ready(pong.payload.decode_to_end::<Value<[u8; 1], Positions>, _>())
            .unwrap()
            .value,
        [9]
    );
    let source = pong.payload.into_source().unwrap();
    assert_eq!(source.get_ref().offset, wire.len());
}

#[test]
fn converting_a_whole_capsule_preserves_noncopy_metadata_field_by_field() {
    let mut input = Marked {
        wire: &[0x40, 5, 0x80, 0, 0, 2, 0x40, 9, 6, 0],
        offset: 0,
    };
    let capsule = run_ready(input.decode_unpin::<Capsule<
        CapsuleType,
        Value<VarIntField<VarInt>, Positions>,
        Positions,
    >>())
    .unwrap()
    .try_into_type::<Notice>()
    .unwrap();
    assert_eq!(input.offset, 8);
    assert_eq!(capsule.header.capsule_type.metadata.0, [0, 1]);
    assert_eq!(capsule.header.length.metadata.0, [2, 3, 4, 5]);
    assert_eq!(capsule.payload.metadata.0, [6, 7]);
    assert_eq!(capsule.payload.value.width(), VarIntWidth::Two);
    assert_eq!(capsule.payload.value.get(), VarInt::from_u32(9));
    assert_eq!(
        capsule.header.without_metadata().capsule_type(),
        Notice::Ping
    );
}

#[test]
fn measuring_an_interrupted_value_reports_the_query_failure() {
    let mut payload = CapsulePayload::new(DirectAccess(&b"x"[..]), 1u8.into());
    assert!(run_ready(payload.decode::<[u8; 2], _>()).is_err());
    assert!(matches!(
        run_ready(Capsule::new_async(Notice::Ping, payload)),
        Err(NewTlvError::Measure {
            source: nitori_codec::PoisonError::Interrupted
        })
    ));
}

#[test]
fn a_lossy_type_is_rejected_after_the_length_before_the_payload() {
    let mut input = &[0x40, 7, 0x40, 1, 42][..];
    let Err(ReadHeaderError::InvalidType { source, header }) =
        input.sync_decode_unpin::<CapsuleHeader<Zero>>()
    else {
        panic!("expected a changed type")
    };
    assert_eq!(
        source,
        TypeFieldError::Changed {
            value: VarInt::from_u32(7),
            converted: VarInt::ZERO,
        }
    );
    assert_eq!(header.r#type.value.width(), VarIntWidth::Two);
    assert_eq!(header.length.value.width(), VarIntWidth::Two);
    assert_eq!(header.length.value.get().get(), 1);
    assert_eq!(input, [42]);
}

#[test]
fn equality_includes_each_fields_metadata_and_removal_keeps_the_payload() {
    let mut input = Marked {
        wire: &[0x40, 5, 0x40, 1, 9],
        offset: 0,
    };
    let capsule = input
        .sync_decode_unpin::<Capsule<Notice, Value<[u8; 1], Positions>, Positions>>()
        .unwrap();
    let mut other = Marked {
        wire: input.wire,
        offset: 0,
    }
    .sync_decode_unpin::<CapsuleHeader<Notice, Positions>>()
    .unwrap();
    assert!(capsule.header == other);
    other.capsule_type.metadata.0.swap(0, 1);
    assert!(capsule.header != other);
    other.capsule_type.metadata.0.swap(0, 1);
    other.length.metadata.0.swap(0, 1);
    assert!(capsule.header != other);
    let stripped = capsule.without_metadata();
    assert_eq!(stripped.header, other.without_metadata());
    assert_eq!(stripped.header.known_len(), 4);
    assert_eq!(stripped.payload.metadata.0, [4]);
}

#[test]
fn encoded_length_does_not_require_copying_the_type() {
    struct NonCopy;
    fn assert_length<V: KnownLen<Length = u128>>() {}
    assert_length::<CapsuleHeader<NonCopy>>();
    assert_length::<Capsule<NonCopy, ()>>();
}

#[test]
fn metadata_without_debug_preserves_header_and_envelope_diagnostics() {
    use core::error::Error;

    type Header = CapsuleHeader<Zero, Positions>;
    type Staged = Capsule<Zero, CapsulePayload<Marked<'static>>, Positions>;
    type Whole = Capsule<Zero, Value<[u8; 1], Positions>, Positions>;
    type HeaderError =
        <Header as DecodeFrom<nitori_call::ReceiverSlot<'static, Marked<'static>>>>::Error;

    fn rejection<V, E: Error>(result: Result<V, E>) -> E {
        let Err(error) = result else {
            panic!("the conversion changed the type")
        };
        error
    }

    fn check_header(error: &HeaderError) {
        assert_eq!(error.to_string(), "could not interpret type field");
        let debug = format!("{error:?}");
        assert!(debug.contains("InvalidType") && debug.contains("Changed"));
        let source = error
            .source()
            .unwrap()
            .downcast_ref::<TypeFieldError<!>>()
            .unwrap();
        assert_eq!(
            *source,
            TypeFieldError::Changed {
                value: VarInt::from_u32(7),
                converted: VarInt::ZERO,
            }
        );
        let ReadHeaderError::InvalidType { header, .. } = error else {
            panic!("{debug}")
        };
        assert_eq!(header.r#type.metadata.0, [0, 1]);
        assert_eq!(header.length.metadata.0, [2]);
    }

    let input = || Marked {
        wire: &[0x40, 7, 1, 42],
        offset: 0,
    };
    check_header(&rejection(input().sync_decode_unpin::<Header>()));
    check_header(&rejection(run_ready(Staged::decode_from(input()))));
    let error = rejection(input().sync_decode_unpin::<Whole>());
    assert!(matches!(error, DecodeTlvError::Header { .. }));
    assert_eq!(error.to_string(), "could not decode header");
    assert!(format!("{error:?}").contains("InvalidType"));
    check_header(
        error
            .source()
            .unwrap()
            .downcast_ref::<HeaderError>()
            .unwrap(),
    );
}
