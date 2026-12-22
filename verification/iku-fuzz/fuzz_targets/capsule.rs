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
//! is reported (§3.3); that skipping a value consumes exactly its length, asks
//! for at most 16 KiB at once and reports how far it got; that reads through
//! the value limit stop at the end of the value; that a header written back
//! gives the bytes read, and a new header the shortest encodings; that a
//! short write reports the bytes written; that whole-value and staged
//! decoders stay inside the declared length; and that encoding a capsule
//! never writes past the declared length and reports a short payload.
#![no_main]

use bytes::BufMut as _;
use iku_capsule::{
    Capsule, CapsuleHeader, CapsulePayload, CapsuleType, DecodeWholeCapsuleError,
    EncodeCapsuleError, ReadCapsuleHeaderError, ReadCapsuleHeaderHostExt, SkipCapsuleValueError,
    SkipCapsuleValueHostExt, WriteCapsuleHeaderHostExt,
};
use iku_fuzz::{
    source::{Source, Span, complete},
    varint,
};
use libfuzzer_sys::fuzz_target;
use nitori_codec::{DecodeFrom as _, prelude::*};
use nitori_io::{calls::WriteAllError, prelude::*};

/// What the stream holds at an offset.
enum Expected {
    End,
    TruncatedType,
    TruncatedLength,
    Header {
        kind: varint::Integer,
        length: varint::Integer,
    },
}

fn expected(stream: &[u8]) -> Expected {
    if stream.is_empty() {
        return Expected::End;
    }
    let Some(kind) = varint::read(stream) else {
        return Expected::TruncatedType;
    };
    let Some(length) = varint::read(&stream[kind.width..]) else {
        return Expected::TruncatedLength;
    };
    Expected::Header { kind, length }
}

fn check_header_writing(header: CapsuleHeader, wire: &[u8], room: u8) {
    let mut written = Vec::new();
    written.sync_write_capsule_header_unpin(header).unwrap();
    assert_eq!(written, wire, "a header is not written back as it was read");
    let mut encoded = Vec::new();
    encoded.sync_encode_unpin(header).unwrap();
    assert_eq!(encoded, wire);

    let kind = header.capsule_type();
    let fresh = CapsuleHeader::new(kind, header.length());
    let mut shortest = varint::shortest(kind.get().get());
    shortest.extend(varint::shortest(header.length().get()));
    let mut written = Vec::new();
    written.sync_write_capsule_header_unpin(fresh).unwrap();
    assert_eq!(written, shortest);

    let room = usize::from(room) % (wire.len() + 1);
    let mut storage = vec![0u8; room];
    let mut sink: &mut [u8] = &mut storage;
    match sink.sync_write_capsule_header_unpin(header) {
        Ok(_) => assert_eq!(room, wire.len()),
        Err(error) => match error.write_error() {
            WriteAllError::WriteZero { source } => assert_eq!(source.completed, room),
            WriteAllError::Receiver { .. } => unreachable!("a slice does not fail"),
        },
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
        Err(DecodeWholeCapsuleError::Remaining { remaining }) => {
            assert!(length > N as u64 && available >= N);
            assert_eq!(remaining.get(), length - N as u64);
        }
        Err(DecodeWholeCapsuleError::Payload { .. }) => {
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
        Err(payload) => assert_eq!(payload.remaining(), length - available),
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
        Err(EncodeCapsuleError::ShortPayload { source }) => {
            assert!((size as u64) < length);
            assert_eq!(source.missing().get(), length - size as u64);
        }
        Err(EncodeCapsuleError::Payload { .. }) => assert!(size as u64 > length),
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
        let result = complete(polls, source.read_capsule_header_unpin());
        let (kind, length) = match expected(&visible[start..]) {
            Expected::End => {
                match result {
                    Ok(None) => assert!(fail_at.is_none()),
                    Err(ReadCapsuleHeaderError::Type { .. }) => assert!(fail_at.is_some()),
                    other => panic!("at the end: {other:?}"),
                }
                break;
            }
            Expected::TruncatedType => {
                assert!(
                    matches!(result, Err(ReadCapsuleHeaderError::Type { .. })),
                    "{result:?}"
                );
                break;
            }
            Expected::TruncatedLength => {
                assert!(
                    matches!(result, Err(ReadCapsuleHeaderError::Length { .. })),
                    "{result:?}"
                );
                break;
            }
            Expected::Header { kind, length } => (kind, length),
        };
        let header = result.unwrap().expect("there is a header");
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
        let mut left = length.value;
        if operation & 1 != 0 {
            // Read some of the value through its limit, then drop the rest.
            let wanted = usize::from(operation >> 1);
            let mut bytes = Vec::with_capacity(wanted);
            let mut value = header.value_limit(&mut source);
            while bytes.len() < wanted {
                let room = wanted - bytes.len();
                match complete(polls, value.read_unpin(&mut (&mut bytes).limit(room))) {
                    Ok(Some(_)) => {}
                    Ok(None) => break,
                    Err(_) => {
                        assert!(fail_at.is_some());
                        break;
                    }
                }
            }
            left = *value.quota();
            assert_eq!(
                bytes.len() as u64,
                (wanted as u64).min(length.value).min(available)
            );
            assert_eq!(bytes, visible[value_start..value_start + bytes.len()]);
            assert_eq!(left, length.value - bytes.len() as u64);
        }
        let before = source.offset();
        let available = (visible.len() - before) as u64;
        let skipped = complete(polls, source.skip_capsule_value_unpin(left));
        assert!(source.largest_request() <= 16 * 1024);
        assert_eq!((source.offset() - before) as u64, left.min(available));
        match skipped {
            Ok(()) => assert!(left <= available),
            Err(SkipCapsuleValueError::Incomplete { progress }) => {
                assert!(fail_at.is_none() && left > available);
                assert_eq!((progress.length(), progress.completed()), (left, available));
                break;
            }
            Err(SkipCapsuleValueError::Receiver { progress, .. }) => {
                assert!(fail_at.is_some() && left > available);
                assert_eq!((progress.length(), progress.completed()), (left, available));
                break;
            }
        }
    }
    assert!(source.offset() <= visible.len());
});
