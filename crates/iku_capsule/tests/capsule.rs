//! Constructing, interpreting and forwarding one RFC 9297 capsule.

use bytes::BufMut;
use core::{
    num::NonZeroUsize,
    pin::Pin,
    task::{Context, Poll},
};
use iku_capsule::{
    Capsule, CapsuleHeader, CapsulePayload, CapsuleType, CapsuleTypeError, ChangeCapsuleTypeError,
    DecodeCapsuleError, DecodeWholeCapsuleError, NewCapsuleError, ReadCapsuleHeaderError,
    ReadCapsuleHeaderHostExt, SkipCapsuleValueExt as _, SkipCapsuleValueHostExt as _,
};
use nitori_call::{DirectAccess, family_receiver};
use nitori_codec::{payload::Chunks, prelude::*};
use nitori_io::{Combine, KnownLen, Read, ReadSegment, Value, adapters::Chunked};
use sakuya_var_int::{VarInt, VarIntField, VarIntWidth};

fn send<F: Future + Send>(future: F) -> F::Output {
    nitori_call::__private::run_sync(future)
}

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
    let queried = send(Capsule::new_async(Notice::Ping, chunks)).unwrap();
    assert_eq!(queried.header, original.header);
    let mut wire = Vec::new();
    wire.sync_encode_unpin(queried).unwrap();
    assert_eq!(wire, b"\x05\x03abc");
    let mut input = wire.as_slice();
    let decoded = send(input.decode_unpin::<Capsule<Notice, [u8; 3]>>()).unwrap();
    assert_eq!(decoded, original);
    assert!(input.is_empty());
}

#[derive(Debug)]
struct Measure(u64);
impl KnownLen for Measure {
    type Length = u64;
    fn known_len(&self) -> u64 {
        self.0
    }
}

#[test]
fn lengths_use_the_full_wire_range_before_any_payload_is_needed() {
    let maximum = VarInt::MAX.get();
    let capsule = Capsule::new(CapsuleType::new(VarInt::MAX), Measure(maximum)).unwrap();
    assert_eq!(capsule.header.length(), VarInt::MAX);
    assert_eq!(capsule.known_len(), maximum + 16);
    let NewCapsuleError::TooLong { source } =
        Capsule::new(Notice::Ping, Measure(maximum + 1)).unwrap_err();
    assert_eq!(source.value(), maximum + 1);
    assert!(matches!(
        send(Capsule::new_async(Notice::Pong, DirectAccess(Measure(u64::MAX)))),
        Err(NewCapsuleError::TooLong { source }) if source.value() == u64::MAX
    ));
}

#[test]
fn a_staged_value_lends_only_its_payload_and_returns_the_original_source() {
    // The type is two bytes, the length four. A second capsule follows.
    let wire: &[u8] = &[0x40, 5, 0x80, 0, 0, 2, 7, 8, 6, 0];
    let first = send(Capsule::<CapsuleType, CapsulePayload<_>>::decode_from(wire)).unwrap();
    let first = first.try_into_type::<Notice>().unwrap();
    assert_eq!(first.header.capsule_type(), Notice::Ping);
    assert_eq!(first.header.capsule_type_field().width(), VarIntWidth::Two);
    assert_eq!(first.header.length_field().width(), VarIntWidth::Four);
    assert_eq!(first.known_len(), 8);
    let mut payload = first.payload.into_source().unwrap_err();
    assert_eq!(payload.remaining(), 2);
    assert_eq!(payload.sync_decode_unpin::<[u8; 1]>().unwrap(), [7]);
    assert_eq!(payload.remaining(), 1);
    assert_eq!(payload.sync_decode_unpin::<[u8; 1]>().unwrap(), [8]);
    assert_eq!(payload.remaining(), 0);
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
    let capsule = send(Capsule::<Notice, CapsulePayload<_>>::decode_from(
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
    let mut payload = send(Capsule::<Notice, CapsulePayload<_>>::decode_from(
        &[5, 2, 9][..],
    ))
    .unwrap()
    .payload;
    assert!(payload.sync_decode_unpin::<[u8; 2]>().is_err());
    assert_eq!(payload.into_source().unwrap_err().remaining(), 1);
}

#[test]
fn a_complete_decoder_must_consume_exactly_the_declared_value() {
    let mut input: &[u8] = &[5, 2, 1, 2, 6, 0];
    let error = input
        .sync_decode_unpin::<Capsule<Notice, [u8; 1]>>()
        .unwrap_err();
    assert!(
        matches!(error, DecodeWholeCapsuleError::Remaining { remaining } if remaining.get() == 1)
    );
    assert_eq!(input, &[2, 6, 0]);
    let mut input: &[u8] = &[5, 2, 1, 2, 6, 0];
    assert!(matches!(
        input.sync_decode_unpin::<Capsule<Notice, [u8; 3]>>(),
        Err(DecodeWholeCapsuleError::Payload { .. })
    ));
    assert_eq!(input, &[6, 0]);
    let mut input: &[u8] = &[5, 2, 1];
    assert!(matches!(
        input.sync_decode_unpin::<Capsule<Notice, [u8; 2]>>(),
        Err(DecodeWholeCapsuleError::Payload { .. })
    ));
}

#[test]
fn absent_malformed_and_unrecognized_headers_are_distinct() {
    let mut input: &[u8] = &[];
    assert!(input.sync_read_capsule_header_unpin().unwrap().is_none());
    assert!(matches!(
        input.sync_decode_unpin::<CapsuleHeader>(),
        Err(DecodeCapsuleError::End)
    ));
    let mut input: &[u8] = &[5, 0x40];
    assert!(matches!(
        input.sync_decode_unpin::<CapsuleHeader<(), Notice>>(),
        Err(DecodeCapsuleError::Header {
            source: ReadCapsuleHeaderError::Length { .. }
        })
    ));
    let mut input: &[u8] = &[7, 1, 9];
    let result = input.sync_decode_unpin::<Capsule<Notice, [u8; 1]>>();
    assert!(matches!(result, Err(DecodeWholeCapsuleError::Header {
        source: DecodeCapsuleError::Type {
            source: ChangeCapsuleTypeError {
                source: CapsuleTypeError::Unrecognized { capsule_type, source },
                ..
            },
        }
    }) if source.get() == 7 && capsule_type.get() == source));
    assert_eq!(input, &[9]);
}

/// The value of a capsule of an unknown type is skipped (RFC 9297 §3.2), so
/// the error keeps its length. Both inputs hold the same bytes after the header.
#[test]
fn the_value_of_an_unrecognized_type_can_be_skipped() {
    for (wire, next) in [([7u8, 2, 5, 0, 6, 0], 6), ([7, 0, 5, 0, 6, 0], 5)] {
        let mut input = &wire[..];
        let Err(DecodeCapsuleError::Type { source: error }) =
            input.sync_decode_unpin::<CapsuleHeader<(), Notice>>()
        else {
            panic!("the type is unknown");
        };
        assert_eq!(error.original.capsule_type().get().get(), 7);
        input
            .sync_skip_capsule_value_unpin(error.original.length().get())
            .unwrap();
        let header = input.sync_read_capsule_header_unpin().unwrap().unwrap();
        assert_eq!(header.capsule_type().get().get(), next);
    }
}

#[test]
fn metadata_without_debug_leaves_the_errors_usable() {
    struct Opaque;
    fn is_error<E: core::error::Error>() {}

    is_error::<DecodeCapsuleError<!, !, Opaque>>();
    is_error::<DecodeWholeCapsuleError<!, !, !, Opaque>>();
}

#[test]
fn an_unrecognized_type_keeps_the_noncopy_metadata_of_the_header() {
    let mut input = Marked {
        wire: &[0x40, 7, 1, 9],
        offset: 0,
    };
    let Err(DecodeWholeCapsuleError::Header {
        source: DecodeCapsuleError::Type { source: error },
    }) = send(
        input.decode_unpin::<Capsule<Notice, Value<VarIntField<VarInt>, Positions>, Positions>>(),
    )
    else {
        panic!("the type is unknown");
    };
    assert_eq!(input.offset, 3);
    assert_eq!(error.original.capsule_type.value.width(), VarIntWidth::Two);
    assert_eq!(error.original.capsule_type.metadata.0, [0, 1]);
    assert_eq!(error.original.length.metadata.0, [2]);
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
        CapsuleTypeError::Unrecognized { .. }
    ));
    let changed = rejected.original.try_into_type::<Zero>().unwrap_err();
    assert!(
        matches!(changed.source, CapsuleTypeError::Changed {expected, actual}
        if expected.get().get() == 7 && actual.get() == VarInt::ZERO)
    );
    assert_eq!(changed.original.payload.as_ptr(), ptr);
    let mut output = Vec::new();
    output.sync_encode_unpin(changed.original).unwrap();
    assert_eq!(output, wire);
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Positions(Vec<usize>);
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
            metadata: Positions(vec![offset]),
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
    let mut source = DirectAccess(Chunked::new(Marked { wire, offset: 0 }, NonZeroUsize::MIN));
    for (start, code, length) in [(0, 7, 2), (8, 8, 0)] {
        let raw = send(Capsule::<CapsuleType, CapsulePayload<_>, Positions>::decode_from(source))
            .unwrap();
        let error = raw.try_into_type::<Notice>().unwrap_err();
        assert!(matches!(
            error.source,
            CapsuleTypeError::Unrecognized { capsule_type, .. } if capsule_type.get().get() == code
        ));
        let Capsule {
            header,
            mut payload,
        } = error.original;
        assert_eq!(header.capsule_type_field().width(), VarIntWidth::Two);
        assert_eq!(header.length_field().width(), VarIntWidth::Four);
        assert_eq!(header.capsule_type.metadata.0, [start, start + 1]);
        assert_eq!(
            header.length.metadata.0,
            [start + 2, start + 3, start + 4, start + 5]
        );
        assert_eq!(payload.remaining(), length);
        send(payload.skip_capsule_value(payload.remaining())).unwrap();
        source = payload.into_source().unwrap();
    }
    let raw =
        send(Capsule::<CapsuleType, CapsulePayload<_>, Positions>::decode_from(source)).unwrap();
    let mut pong = raw.try_into_type::<Notice>().unwrap();
    assert_eq!(pong.header.capsule_type(), Notice::Pong);
    assert_eq!(pong.header.capsule_type.metadata.0, [14]);
    assert_eq!(pong.header.length.metadata.0, [15]);
    assert_eq!(
        send(pong.payload.decode::<Value<[u8; 1], Positions>>())
            .unwrap()
            .value,
        [9]
    );
    let source = pong.payload.into_source().unwrap();
    assert_eq!(source.into_inner().get_ref().offset, wire.len());
}

#[test]
fn converting_a_whole_capsule_preserves_noncopy_metadata_field_by_field() {
    let mut input = Marked {
        wire: &[0x40, 5, 0x80, 0, 0, 2, 0x40, 9, 6, 0],
        offset: 0,
    };
    let capsule = send(
        input
            .decode_unpin::<Capsule<CapsuleType, Value<VarIntField<VarInt>, Positions>, Positions>>(
            ),
    )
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
