//! Capsules read from a segmented byte stream (RFC 9297 §3.2), compared with
//! an independent reading of the variable-length integers (RFC 9000 §16).
//!
//! Input: `[flags, s0, s1, s2, s3, o0, o1, o2, o3, stream...]`. `s*` are the
//! sizes of the pieces that the source hands out (0: any). `o*` choose what
//! to do with the value of each capsule in turn. Bit 0 of `flags` suspends
//! before each piece; bit 1 makes the source fail at the offset
//! `[o0, o1]` modulo the stream's length instead of ending there.
//!
//! Checked: the type, the length, the widths, the metadata and the number of
//! bytes consumed by each header; where and how a truncated or failing stream
//! is reported (§3.3); that skipping a value consumes exactly its length
//! and reports a shortfall on truncation; that reads through
//! the value limit stop at the end of the value; that a header written back
//! gives the bytes read, and a new header the shortest encodings; that a
//! short write reports the bytes written; that whole-value and staged
//! decoders stay inside the declared length; and that encoding a capsule
//! never writes past the declared length and reports a short payload.
#![no_main]

use bytes::BufMut as _;
use iku_capsule::{
    Capsule, CapsuleHeader, CapsulePayload, CapsuleType, DecodeTlvError, DecodeToEndError,
    EncodePayloadError, EncodeTlvError, PayloadError, ReadHeaderError, WriteHeaderError,
};
use iku_fuzz::{
    source::{Broken, Source, Span, complete},
    varint,
};
use libfuzzer_sys::fuzz_target;
use nitori_codec::{DecodeFrom as _, prelude::*};
use nitori_io::{adapters::ReadChunkSkip, prelude::*};

/// What the stream holds at an offset.
#[derive(Debug)]
enum Expected {
    MissingTypeBytes,
    MissingLengthBytes {
        type_width: usize,
    },
    Header {
        kind: varint::Integer,
        length: varint::Integer,
    },
}

fn expected(stream: &[u8]) -> Expected {
    let Some(kind) = varint::read(stream) else {
        return Expected::MissingTypeBytes;
    };
    let Some(length) = varint::read(&stream[kind.width..]) else {
        return Expected::MissingLengthBytes {
            type_width: kind.width,
        };
    };
    Expected::Header { kind, length }
}

fn check_header_writing(header: CapsuleHeader, wire: &[u8], room: u8) {
    let mut written = Vec::new();
    written.sync_encode_unpin(header).unwrap();
    assert_eq!(written, wire, "a header is not written back as it was read");

    let kind = header.capsule_type();
    let fresh = CapsuleHeader::new(kind, header.length());
    let mut shortest = varint::shortest(kind.get().get());
    shortest.extend(varint::shortest(header.length().get()));
    let mut written = Vec::new();
    written.sync_encode_unpin(fresh).unwrap();
    assert_eq!(written, shortest);

    let room = usize::from(room) % (wire.len() + 1);
    let mut storage = vec![0u8; room];
    let mut sink: &mut [u8] = &mut storage;
    match sink.sync_encode_unpin(header) {
        Ok(_) => assert_eq!(room, wire.len()),
        Err(WriteHeaderError::Type { source }) => assert_eq!(source.completed(), room),
        Err(WriteHeaderError::Length { source }) => assert_eq!(
            header.capsule_type_field().encoded_len() + source.completed(),
            room
        ),
    }
    assert_eq!(storage, wire[..room]);
}

/// The stream holds one capsule header at its start: `header` of `wire`
/// bytes.
fn check_whole<const N: usize>(stream: &[u8], wire: usize, length: u64) {
    let available = stream.len() - wire;
    let mut input = stream;
    let decoded = input.sync_decode_unpin::<Capsule<CapsuleType, [u8; N]>>();
    let read = usize::try_from(length.min(N as u64))
        .unwrap()
        .min(available);
    assert_eq!(
        input.len(),
        available - read,
        "the decoder left the capsule"
    );
    match decoded {
        Ok(capsule) => {
            assert_eq!(length, N as u64);
            assert_eq!(&capsule.payload[..], &stream[wire..wire + N]);
            let mut written = Vec::new();
            written.sync_encode_unpin(capsule).unwrap();
            assert_eq!(written, stream[..wire + N]);
        }
        Err(DecodeTlvError::Payload {
            source: DecodeToEndError::Unread { left },
        }) => {
            assert!(length > N as u64 && available >= N);
            assert_eq!(left.get().get(), length - N as u64);
        }
        Err(DecodeTlvError::Payload {
            source: DecodeToEndError::Value { .. },
        }) => {
            assert!(length < N as u64 || available < N);
        }
        Err(error) => panic!("unexpected failure: {error:?}"),
    }
}

fn check_staged(stream: &[u8], wire: usize, length: u64) {
    // A slice is always ready.
    let capsule = complete(
        1,
        Capsule::<CapsuleType, CapsulePayload<_>>::decode_from(stream),
    )
    .unwrap();
    let mut payload = capsule.payload;
    let mut read = 0;
    while let Ok([byte]) = payload.sync_decode_unpin::<[u8; 1]>() {
        assert_eq!(byte, stream[wire + read]);
        read += 1;
    }
    let available = (stream.len() - wire) as u64;
    assert_eq!(read as u64, length.min(available));
    match payload.into_source() {
        Ok(rest) => {
            assert!(length <= available);
            assert_eq!(rest, &stream[wire + read..]);
        }
        Err(payload) => assert_eq!(payload.remaining().get(), length - available),
    }
}

/// Encodes a capsule whose payload is `size` bytes under a header that
/// declares another length.
fn check_encoding(header: CapsuleHeader, wire: &[u8], size: usize) {
    let length = header.length().get();
    let payload = vec![0x5a; size];
    let capsule = Capsule { header, payload };
    let mut written = Vec::new();
    let result = written.sync_encode_unpin(capsule);
    assert_eq!(&written[..wire.len()], wire);
    let value = &written[wire.len()..];
    assert!(value.iter().all(|&byte| byte == 0x5a));
    assert_eq!(
        value.len() as u64,
        length.min(size as u64),
        "the declared length does not bound the payload"
    );
    match result {
        Ok(_) => assert_eq!(size as u64, length),
        Err(EncodeTlvError::Payload {
            source: EncodePayloadError::ShortPayload { source },
        }) => {
            assert!((size as u64) < length);
            assert_eq!(source.missing().get().get(), length - size as u64);
        }
        Err(EncodeTlvError::Payload {
            source: EncodePayloadError::Value { .. },
        }) => assert!(size as u64 > length),
        Err(error) => panic!("unexpected failure: {error:?}"),
    }

    let kind = header.capsule_type();
    let payload = vec![0x5a; size];
    let fresh = Capsule::new(kind, &payload[..]).unwrap();
    let mut written = Vec::new();
    written.sync_encode_unpin(fresh).unwrap();
    let mut expected = varint::shortest(kind.get().get());
    expected.extend(varint::shortest(size as u64));
    expected.resize(expected.len() + size, 0x5a);
    assert_eq!(written, expected);
}

fuzz_target!(|data: &[u8]| {
    let [flags, s0, s1, s2, s3, o0, o1, o2, o3, stream @ ..] = data else {
        return;
    };
    let operations = [*o0, *o1, *o2, *o3];
    let fail_at =
        (flags & 2 != 0).then(|| usize::from(u16::from_be_bytes([*o0, *o1])) % (stream.len() + 1));
    // What the reader can see: the bytes before the end or the failure.
    let visible = &stream[..fail_at.unwrap_or(stream.len())];
    let mut source = Source::new(stream, [*s0, *s1, *s2, *s3], flags & 1 != 0, fail_at);
    // Every piece is at least one byte and suspends at most once.
    let polls = 2 * stream.len() + 8;
    for turn in 0.. {
        let start = source.offset();
        let result = complete(
            polls,
            source.decode_unpin::<CapsuleHeader<CapsuleType, Span>>(),
        );
        let (kind, length, header) = match (expected(&visible[start..]), result) {
            (Expected::Header { kind, length }, Ok(header)) => (kind, length, header),
            (expected, result) => {
                let (field_start, error) = match (expected, result) {
                    (Expected::MissingTypeBytes, Err(ReadHeaderError::Type { source })) => {
                        (start, source)
                    }
                    (
                        Expected::MissingLengthBytes { type_width },
                        Err(ReadHeaderError::Length { source }),
                    ) => (start + type_width, source),
                    (expected, result) => panic!("expected {expected:?}, got {result:?}"),
                };
                assert_eq!(source.offset(), visible.len());
                assert_eq!(error.completed(), visible.len() - field_start);
                assert_eq!(error.is_incomplete(), fail_at.is_none());
                assert_eq!(error.host_error(), fail_at.map(|_| &Broken));
                break;
            }
        };
        let wire = kind.width + length.width;
        let middle = start + kind.width;
        assert_eq!(header.capsule_type().get().get(), kind.value);
        assert_eq!(header.length().get(), length.value);
        assert_eq!(header.capsule_type_field().encoded_len(), kind.width);
        assert_eq!(header.length_field().encoded_len(), length.width);
        assert_eq!(header.capsule_type.metadata, Span { start, end: middle });
        assert_eq!(
            header.length.metadata,
            Span {
                start: middle,
                end: start + wire
            }
        );
        assert_eq!(source.offset(), start + wire, "a header read too much");

        let operation = operations[turn % operations.len()];
        check_header_writing(
            header.without_metadata(),
            &stream[start..start + wire],
            operation,
        );
        if fail_at.is_none() {
            check_whole::<0>(&stream[start..], wire, length.value);
            check_whole::<4>(&stream[start..], wire, length.value);
            check_staged(&stream[start..], wire, length.value);
        }
        if length.value <= 96 {
            check_encoding(
                header.without_metadata(),
                &stream[start..start + wire],
                usize::from(operation % 100),
            );
        }

        let value_start = start + wire;
        let available = (visible.len() - value_start) as u64;
        let mut value = CapsulePayload::new(ReadChunkSkip::new(&mut source), header.length());
        if operation & 1 != 0 {
            let wanted = usize::from(operation >> 1);
            let mut bytes = Vec::with_capacity(wanted);
            while bytes.len() < wanted {
                let room = wanted - bytes.len();
                match complete(polls, value.read_unpin(&mut (&mut bytes).limit(room))) {
                    Ok(Some(_)) => {}
                    Ok(None) => break,
                    Err(PayloadError::Truncated { missing }) => {
                        assert!(fail_at.is_none());
                        assert_eq!(missing.get().get(), length.value - available);
                        break;
                    }
                    Err(PayloadError::Host { .. }) => {
                        assert!(fail_at.is_some());
                        break;
                    }
                    Err(error) => panic!("{error:?}"),
                }
            }
            assert_eq!(
                bytes.len() as u64,
                (wanted as u64).min(length.value).min(available)
            );
            assert_eq!(bytes, visible[value_start..value_start + bytes.len()]);
            assert_eq!(value.remaining().get(), length.value - bytes.len() as u64);
        }
        let skipped = complete(polls, value.finish()).map(|_| ());
        assert_eq!(
            (source.offset() - value_start) as u64,
            length.value.min(available)
        );
        match skipped {
            Ok(()) => assert!(length.value <= available),
            Err(PayloadError::Truncated { missing }) => {
                assert!(fail_at.is_none() && length.value > available);
                assert_eq!(missing.get().get(), length.value - available);
                break;
            }
            Err(PayloadError::Host { .. }) => {
                assert!(fail_at.is_some() && length.value > available);
                break;
            }
            Err(PayloadError::Failed) => {
                assert!(
                    operation & 1 != 0
                        && (operation >> 1) as u64 > available
                        && length.value > available
                );
                break;
            }
            Err(error) => panic!("{error:?}"),
        }
    }
    assert!(source.offset() <= visible.len());
});
