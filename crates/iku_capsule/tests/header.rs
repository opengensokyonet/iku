//! Capsule header encoding widths and progress on partial reads and writes.

use iku_capsule::{
    CapsuleHeader, CapsuleType, ReadHeaderError, WriteHeaderError, WriteVarIntError,
};
use nitori_codec::prelude::*;
use sakuya_var_int::{VarInt, VarIntField, VarIntWidth};

fn header(capsule_type: u64, length: u64) -> CapsuleHeader {
    CapsuleHeader::new(
        CapsuleType::new(VarInt::new(capsule_type).unwrap()),
        VarInt::new(length).unwrap(),
    )
}

fn written(header: CapsuleHeader) -> Vec<u8> {
    let mut out = Vec::new();
    out.sync_encode_unpin(header).unwrap();
    out
}

#[test]
fn writes_one_byte_type_and_length() {
    assert_eq!(written(header(0, 3)), [0x00, 0x03]);
    assert_eq!(written(header(0, 0)), [0x00, 0x00]);
    assert_eq!(written(header(63, 63)), [0x3f, 0x3f]);
}

#[test]
fn writes_two_byte_widths() {
    assert_eq!(written(header(0x40, 0)), [0x40, 0x40, 0x00]);
    assert_eq!(written(header(0, 64)), [0x00, 0x40, 0x40]);
    assert_eq!(written(header(0x3fff, 0x3fff)), [0x7f, 0xff, 0x7f, 0xff]);
}

#[test]
fn writes_four_byte_widths() {
    assert_eq!(written(header(0x4000, 0)), [0x80, 0x00, 0x40, 0x00, 0x00]);
    assert_eq!(written(header(0, 0x4000)), [0x00, 0x80, 0x00, 0x40, 0x00]);
}

#[test]
fn writes_eight_byte_widths() {
    let max = (1u64 << 62) - 1;
    assert_eq!(
        written(header(1 << 30, 0)),
        [0xc0, 0, 0, 0, 0x40, 0, 0, 0, 0x00]
    );
    let mut expected = vec![0xff; 8];
    expected.push(0x00);
    assert_eq!(written(header(max, 0)), expected);
    let mut expected = vec![0x00];
    expected.extend([0xff; 8]);
    assert_eq!(written(header(0, max)), expected);
    assert_eq!(written(header(max, max)), [0xff; 16]);
}

#[test]
fn writes_mixed_widths() {
    assert_eq!(
        written(header(0x2f, 0x1_0000)),
        [0x2f, 0x80, 0x01, 0x00, 0x00]
    );
}

#[test]
fn appends_to_existing_bytes() {
    let mut out = vec![0xaa];
    out.sync_encode_unpin(header(0, 1)).unwrap();
    out.sync_encode_unpin(header(1, 2)).unwrap();
    assert_eq!(out, [0xaa, 0x00, 0x01, 0x01, 0x02]);
}

#[test]
fn round_trips_through_read() {
    let max = (1u64 << 62) - 1;
    let headers = [
        header(0, 0),
        header(0, 63),
        header(0, 64),
        header(63, 16383),
        header(64, 16384),
        header(16383, (1 << 30) - 1),
        header(16384, 1 << 30),
        header((1 << 30) - 1, 1 << 30),
        header(1 << 30, max),
        header(max, 0),
        header(max, max),
    ];
    let mut out = Vec::new();
    for header in headers {
        out.sync_encode_unpin(header).unwrap();
    }
    let mut input = out.as_slice();
    for expected in headers {
        assert_eq!(
            input.sync_decode_unpin::<Option<CapsuleHeader>>().unwrap(),
            Some(expected)
        );
    }
    assert_eq!(
        input.sync_decode_unpin::<Option<CapsuleHeader>>().unwrap(),
        None
    );
}

#[test]
fn writes_to_bytes_mut() {
    let mut out = bytes::BytesMut::new();
    out.sync_encode_unpin(header(0, 3)).unwrap();
    assert_eq!(&out[..], &[0x00, 0x03]);
}

#[test]
fn full_slice_reports_a_write_error() {
    // A fixed slice that is too small cannot take the header.
    let mut storage = [0u8; 1];
    let mut out: &mut [u8] = &mut storage;
    let error = out.sync_encode_unpin(header(0, 3)).unwrap_err();
    assert!(matches!(error, WriteHeaderError::Length {
            source: WriteVarIntError::WriteZero { source }
        } if source.completed == 0));
}

#[test]
fn error_display() {
    let mut storage = [0u8; 0];
    let mut out: &mut [u8] = &mut storage;
    let error = out.sync_encode_unpin(header(0, 3)).unwrap_err();
    assert_eq!(error.to_string(), "could not write type field");
}

fn wide(capsule_type: (u64, VarIntWidth), length: (u64, VarIntWidth)) -> CapsuleHeader {
    CapsuleHeader::with_widths(
        VarIntField::new(
            CapsuleType::new(VarInt::new(capsule_type.0).unwrap()),
            capsule_type.1,
        )
        .unwrap(),
        VarIntField::new(VarInt::new(length.0).unwrap(), length.1).unwrap(),
    )
}

#[test]
fn new_writes_the_shortest_encodings() {
    assert_eq!(written(header(0x25, 3)), [0x25, 0x03]);
    assert_eq!(written(header(0x40, 64)), [0x40, 0x40, 0x40, 0x40]);
}

#[test]
fn with_widths_writes_the_given_widths() {
    use VarIntWidth::{Eight, Four, One, Two};
    assert_eq!(written(wide((0, Two), (3, One))), [0x40, 0x00, 0x03]);
    assert_eq!(written(wide((0, One), (3, Two))), [0x00, 0x40, 0x03]);
    assert_eq!(
        written(wide((0x25, Four), (3, Four))),
        [0x80, 0, 0, 0x25, 0x80, 0, 0, 0x03]
    );
    let mut expected = vec![0xc0, 0, 0, 0, 0, 0, 0, 0x25];
    expected.extend([0x40, 0x03]);
    assert_eq!(written(wide((0x25, Eight), (3, Two))), expected);
    assert_eq!(
        written(wide((0x3f, Two), (0x3f, Eight))),
        [0x40, 0x3f, 0xc0, 0, 0, 0, 0, 0, 0, 0x3f]
    );
}

#[test]
fn round_trip_keeps_non_shortest_encodings() {
    use VarIntWidth::{Eight, Four, One, Two};
    let headers = [
        wide((0, Two), (3, Four)),
        wide((0x25, Eight), (0, Eight)),
        wide((1, One), (2, Two)),
    ];
    let mut out = Vec::new();
    for header in headers {
        out.sync_encode_unpin(header).unwrap();
    }
    let mut input = out.as_slice();
    for expected in headers {
        let read = input.sync_decode_unpin::<CapsuleHeader>().unwrap();
        assert_eq!(read, expected);
        assert_eq!(read.length_field().width(), expected.length_field().width());
    }
    assert!(input.is_empty());
}

#[test]
fn write_zero_inside_length_counts_the_full_type_width() {
    let header = wide((5, VarIntWidth::Eight), (3, VarIntWidth::Two));
    let mut storage = [0u8; 9];
    let error = storage
        .as_mut_slice()
        .sync_encode_unpin(header)
        .unwrap_err();
    assert!(matches!(error, WriteHeaderError::Length {
            source: WriteVarIntError::WriteZero { source }
        } if source.completed + header.capsule_type_field().encoded_len() == 9));
    assert_eq!(storage, [0xc0, 0, 0, 0, 0, 0, 0, 5, 0x40]);
}

#[test]
fn each_prefix_reports_the_failed_field_and_its_progress() {
    for kind in VarIntWidth::ALL {
        for length in VarIntWidth::ALL {
            let header = wide((5, kind), (3, length));
            let bytes = written(header);
            let split = kind.encoded_len();
            for i in 0..bytes.len() {
                let mut input = &bytes[..i];
                let error = input.sync_decode_unpin::<CapsuleHeader>().unwrap_err();
                let completed = match error {
                    ReadHeaderError::Type { source } => {
                        assert!(i < split && source.is_incomplete());
                        source.completed()
                    }
                    ReadHeaderError::Length { source } => {
                        assert!(i >= split && source.is_incomplete());
                        split + source.completed()
                    }
                    other => panic!("{other:?}"),
                };
                assert_eq!(completed, i);
                assert!(input.is_empty());
            }
        }
    }
}

#[test]
fn receiver_failure_reports_progress_within_each_field() {
    use nitori_io::bridge::Std;
    use std::io::{self, Read};

    struct FailAfter<'a>(io::Cursor<&'a [u8]>);

    impl Read for FailAfter<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.0.read(buf)? {
                0 if !buf.is_empty() => Err(io::ErrorKind::ConnectionReset.into()),
                count => Ok(count),
            }
        }
    }

    let wire = written(wide((5, VarIntWidth::Four), (3, VarIntWidth::Four)));
    for offset in 0..wire.len() {
        let mut input = Std::new(FailAfter(io::Cursor::new(&wire[..offset])));
        let error = input.sync_decode_unpin::<CapsuleHeader>().unwrap_err();
        let (field_start, source) = match error {
            ReadHeaderError::Type { source } if offset < 4 => (0, source),
            ReadHeaderError::Length { source } if offset >= 4 => (4, source),
            other => panic!("wrong field at {offset}: {other:?}"),
        };
        assert_eq!(
            source.host_error().unwrap().kind(),
            io::ErrorKind::ConnectionReset
        );
        assert!(!source.is_incomplete());
        assert_eq!(source.completed(), offset - field_start);
        assert_eq!(input.get_ref().0.position(), offset as u64);
    }
}
