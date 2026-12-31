extern crate std;

use super::*;
use alloc::{
    string::{String, ToString},
    vec,
    vec::Vec,
};
use bytes::Bytes;
use nitori_codec::prelude::*;
use nitori_io::bridge::Std;
use std::io;

/// A source that gives one byte for each read, and then ends.
struct OneByte<'a>(&'a [u8]);

impl io::Read for OneByte<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let Some((&first, rest)) = self.0.split_first() else {
            return Ok(0);
        };
        if buffer.is_empty() {
            return Ok(0);
        }
        buffer[0] = first;
        self.0 = rest;
        Ok(1)
    }
}

/// A source that gives one byte for each read and then fails.
struct FailAfter<'a>(&'a [u8]);

impl io::Read for FailAfter<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let Some((&first, rest)) = self.0.split_first() else {
            return Err(io::Error::other("source failed"));
        };
        if buffer.is_empty() {
            return Ok(0);
        }
        buffer[0] = first;
        self.0 = rest;
        Ok(1)
    }
}

fn message(text: &str) -> ApplicationErrorMessage {
    ApplicationErrorMessage::new(text.to_string()).unwrap()
}

fn close(code: u32, text: &str) -> CloseSession {
    CloseSession::new(code, message(text))
}

fn var_int(value: u64) -> VarInt {
    VarInt::new(value).unwrap()
}

fn header_of(capsule_type: u64, length: u64) -> CapsuleHeader {
    CapsuleHeader::new(CapsuleType::new(var_int(capsule_type)), var_int(length))
}

fn close_header(length: u64) -> CapsuleHeader {
    header_of(0x2843, length)
}

/// The whole capsule: its header, then its value.
fn encode(close_session: &CloseSession) -> Vec<u8> {
    let mut out = Vec::new();
    out.sync_encode_unpin(close_session.header().capsule_header())
        .unwrap();
    out.sync_write_close_session_value_unpin(close_session)
        .unwrap();
    out
}

// ApplicationErrorMessage

#[test]
fn message_holds_up_to_1024_bytes() {
    assert!(
        ApplicationErrorMessage::new(String::new())
            .unwrap()
            .is_empty()
    );
    let longest = "a".repeat(1024);
    let held = ApplicationErrorMessage::new(longest.clone()).unwrap();
    assert_eq!(held.len(), 1024);
    assert_eq!(held.as_str(), longest);
    assert_eq!(held.into_string(), longest);
}

#[test]
fn message_over_1024_bytes_is_too_long() {
    let error = ApplicationErrorMessage::new("a".repeat(1025)).unwrap_err();
    assert_eq!(error.length(), 1025);
    assert_eq!(
        error.to_string(),
        "the application error message is 1025 bytes, above the limit of 1024 bytes"
    );
}

#[test]
fn message_limit_counts_bytes_not_characters() {
    // "€" is three bytes: 341 of them are 1023 bytes, 342 are 1026.
    assert!(ApplicationErrorMessage::new("€".repeat(341)).is_ok());
    assert_eq!(
        ApplicationErrorMessage::new("€".repeat(342))
            .unwrap_err()
            .length(),
        1026
    );
}

// CloseSessionHeader

#[test]
fn header_takes_lengths_from_4_to_1028() {
    for (length, message_len) in [(4, 0), (5, 1), (4 + 1024, 1024)] {
        let header = CloseSessionHeader::new(close_header(length)).unwrap();
        assert_eq!(header.message_len(), message_len);
        assert_eq!(header.capsule_header(), close_header(length));
    }
}

#[test]
fn header_keeps_the_widths_it_was_given() {
    use sakuya_var_int::{VarIntField, VarIntWidth};
    let wide = CapsuleHeader::with_widths(
        VarIntField::new(
            WebTransportCapsuleType::CloseSession.capsule_type(),
            VarIntWidth::Four,
        )
        .unwrap(),
        VarIntField::new(var_int(10), VarIntWidth::Two).unwrap(),
    );
    let header = CloseSessionHeader::new(wide).unwrap();
    assert_eq!(header.capsule_header(), wide);
    assert_eq!(header.message_len(), 6);
}

#[test]
fn header_of_another_type_is_not_a_close_session() {
    for code_point in [0, 0x2842, 0x78ae, 0x190B4D38] {
        let error = CloseSessionHeader::new(header_of(code_point, 4)).unwrap_err();
        assert_eq!(
            error,
            CloseSessionHeaderError::NotCloseSession {
                capsule_type: CapsuleType::new(var_int(code_point))
            }
        );
    }
    assert_eq!(
        CloseSessionHeader::new(header_of(0, 4))
            .unwrap_err()
            .to_string(),
        "capsule type 0x0 is not WT_CLOSE_SESSION (0x2843)"
    );
}

#[test]
fn header_without_room_for_the_code_is_too_short() {
    for length in 0..4 {
        let error = CloseSessionHeader::new(close_header(length)).unwrap_err();
        let CloseSessionHeaderError::TooShort { source } = error else {
            panic!("{length}: {error:?}");
        };
        assert_eq!(source.length(), var_int(length));
    }
    let error = CloseSessionHeader::new(close_header(3)).unwrap_err();
    assert_eq!(
        error.to_string(),
        "the value of a WT_CLOSE_SESSION is too short"
    );
    assert_eq!(
        core::error::Error::source(&error).unwrap().to_string(),
        "a WT_CLOSE_SESSION value of 3 bytes cannot hold the 4 bytes of the application error code"
    );
}

#[test]
fn header_with_a_message_over_the_limit_is_too_long() {
    for length in [4 + 1025, 4 + 4096, (1 << 62) - 1] {
        let error = CloseSessionHeader::new(close_header(length)).unwrap_err();
        let CloseSessionHeaderError::MessageTooLong { source } = error else {
            panic!("{length}: {error:?}");
        };
        assert_eq!(source.length(), length - 4);
    }
}

#[test]
fn header_checks_the_type_before_the_length() {
    let error = CloseSessionHeader::new(header_of(0, 0)).unwrap_err();
    assert!(matches!(
        error,
        CloseSessionHeaderError::NotCloseSession { .. }
    ));
}

// CloseSession

#[test]
fn close_session_holds_its_parts() {
    let value = close(7, "bye");
    assert_eq!(value.application_error_code(), 7);
    assert_eq!(value.application_error_message().as_str(), "bye");
    assert_eq!(value.into_application_error_message(), message("bye"));
}

#[test]
fn close_session_header_has_the_length_of_its_value() {
    let texts: [String; 5] = [
        String::new(),
        "x".into(),
        "bye".into(),
        "€".repeat(341),
        "a".repeat(1024),
    ];
    for text in &texts {
        let value = close(1, text);
        let header = value.header();
        assert_eq!(
            header.capsule_header().capsule_type(),
            WebTransportCapsuleType::CloseSession.capsule_type()
        );
        assert_eq!(
            header.capsule_header().length().get(),
            4 + text.len() as u64
        );
        assert_eq!(header.message_len(), text.len());
        // The header that a value makes is one that is accepted.
        assert_eq!(CloseSessionHeader::new(header.capsule_header()), Ok(header));
    }
}

// the wire

#[test]
fn value_is_written_as_the_code_in_big_endian_then_the_message() {
    let bytes = encode(&close(0x0102_0304, "hi"));
    assert_eq!(
        bytes,
        [0x68, 0x43, 6, 0x01, 0x02, 0x03, 0x04, b'h', b'i'],
        "type 0x2843 in two bytes, length 6"
    );
}

#[test]
fn empty_message_is_just_the_code() {
    assert_eq!(encode(&close(0, "")), [0x68, 0x43, 4, 0, 0, 0, 0]);
}

#[test]
fn write_to_a_vec_gives_the_unit_report() {
    let mut out = Vec::new();
    out.sync_write_close_session_value_unpin(&close(1, "x"))
        .unwrap();
    assert_eq!(out, [0, 0, 0, 1, b'x']);
}

#[test]
fn write_to_a_full_sink_fails_in_the_code_or_the_message() {
    let mut storage = [0u8; 2];
    let mut sink = storage.as_mut_slice();
    let error = sink
        .sync_write_close_session_value_unpin(&close(1, "xy"))
        .unwrap_err();
    assert!(matches!(error, WriteCloseSessionValueError::Code { .. }));

    let mut storage = [0u8; 5];
    let mut sink = storage.as_mut_slice();
    let error = sink
        .sync_write_close_session_value_unpin(&close(1, "xy"))
        .unwrap_err();
    assert!(matches!(error, WriteCloseSessionValueError::Message { .. }));
    assert_eq!(
        error.to_string(),
        "could not write the application error message"
    );
}

fn read_all(mut input: &[u8]) -> (CloseSession, Vec<u8>) {
    let header = input.sync_decode_unpin::<CapsuleHeader>().unwrap();
    let header = CloseSessionHeader::new(header).unwrap();
    let value = input.sync_read_close_session_unpin(header).unwrap();
    (value, input.to_vec())
}

#[test]
fn what_is_written_is_read_back() {
    for value in [
        close(0, ""),
        close(1, "x"),
        close(u32::MAX, "session over: 終了"),
        close(0x1234_5678, &"€".repeat(341)),
        close(2, &"a".repeat(1024)),
    ] {
        let (read, rest) = read_all(&encode(&value));
        assert_eq!(read, value);
        assert!(rest.is_empty());
    }
}

#[test]
fn payload_codec_matches_borrowed_writes_at_length_boundaries() {
    use iku_capsule::Capsule;

    let kind = WebTransportCapsuleType::CloseSession.capsule_type();
    for text in [
        String::new(),
        "x".repeat(59),
        "x".repeat(60),
        "🦀".repeat(256),
    ] {
        let value = close(u32::MAX, &text);
        let bytes = value.known_len();
        assert_eq!(bytes, 4 + text.len());
        let mut body = Vec::new();
        body.sync_encode_unpin(value.clone().into_receiver_access())
            .unwrap();
        assert_eq!(body.len(), bytes);
        assert_eq!(&body[..4], &u32::MAX.to_be_bytes());
        assert_eq!(&body[4..], text.as_bytes());

        let capsule = Capsule::new(kind, value.clone()).unwrap();
        assert_eq!(capsule.header, value.header().capsule_header());
        let mut wire = Vec::new();
        wire.sync_encode_unpin(capsule).unwrap();
        assert_eq!(wire, encode(&value));
        wire.push(0xff);
        let (decoded, remaining) = read_all(&wire);
        assert_eq!(decoded, value);
        assert_eq!(remaining, [0xff]);
    }
}

#[test]
fn owned_encoding_reports_the_field_that_ran_out_of_space() {
    for available in [3, 4, 5] {
        let mut storage = [0; 5];
        let mut sink = &mut storage[..available];
        let error = sink
            .sync_encode_unpin(close(0x0102_0304, "xy"))
            .unwrap_err();
        match error {
            WriteCloseSessionValueError::Code { source } => {
                assert_eq!(available, 3);
                assert_eq!(source.completed(), available);
            }
            WriteCloseSessionValueError::Message { source } => {
                assert!(available >= 4);
                assert_eq!(source.completed(), available - 4);
            }
        }
        assert_eq!(&storage[..available], &b"\x01\x02\x03\x04xy"[..available]);
    }
}

#[test]
fn read_stops_at_the_end_of_the_value() {
    let mut bytes = encode(&close(9, "bye"));
    // The next capsule: WT_DRAIN_SESSION.
    bytes.extend_from_slice(&[0x80, 0, 0x78, 0xae, 0x00]);
    let (read, rest) = read_all(&bytes);
    assert_eq!(read, close(9, "bye"));
    assert_eq!(rest, [0x80, 0, 0x78, 0xae, 0x00]);
}

#[test]
fn read_from_a_bytes_host() {
    let mut input = Bytes::from(encode(&close(5, "ok")));
    let header = input.sync_decode_unpin::<CapsuleHeader>().unwrap();
    let header = CloseSessionHeader::new(header).unwrap();
    assert_eq!(
        input.sync_read_close_session_unpin(header).unwrap(),
        close(5, "ok")
    );
    assert!(input.is_empty());
}

#[test]
fn read_across_reads_that_give_one_byte() {
    let bytes = encode(&close(0xdead_beef, "€ across reads"));
    let mut input = Std::new(OneByte(&bytes));
    let header = input.sync_decode_unpin::<CapsuleHeader>().unwrap();
    let header = CloseSessionHeader::new(header).unwrap();
    let read = input.sync_read_close_session_unpin(header).unwrap();
    assert_eq!(read, close(0xdead_beef, "€ across reads"));
    // Nothing is left of the capsule.
    assert!(matches!(input.sync_decode_unpin::<CapsuleHeader>(),
            Err(iku_capsule::ReadHeaderError::Type { source }) if source.is_incomplete() && source.completed() == 0));
}

#[test]
fn read_follows_the_header_call_on_the_same_stream() {
    let mut input: &[u8] = &[0x68, 0x43, 5, 0, 0, 0, 3, b'!'];
    let header = input.sync_decode_unpin::<CapsuleHeader>().unwrap();
    assert_eq!(header.capsule_type().get().get(), 0x2843);
    let header = CloseSessionHeader::new(header).unwrap();
    let value = input.sync_read_close_session_unpin(header).unwrap();
    assert_eq!(value.application_error_code(), 3);
    assert_eq!(value.application_error_message().as_str(), "!");
}

// the value errors

fn value_error(header_length: u64, value: &[u8]) -> ReadCloseSessionError<io::Error> {
    let header = CloseSessionHeader::new(close_header(header_length)).unwrap();
    let mut input = Std::new(OneByte(value));
    input.sync_read_close_session_unpin(header).unwrap_err()
}

#[test]
fn stream_ending_inside_the_code_is_a_code_error() {
    for value in [&[][..], &[0], &[0, 0, 1]] {
        let error = value_error(4, value);
        let ReadCloseSessionError::Code { source } = &error else {
            panic!("{value:?}: {error:?}");
        };
        assert_eq!(source.completed(), value.len());
        assert!(source.host_error().is_none());
        assert_eq!(
            error.to_string(),
            "could not read the application error code"
        );
    }
}

#[test]
fn stream_ending_inside_the_message_is_a_message_incomplete_error() {
    let error = value_error(4 + 5, &[0, 0, 0, 1, b'a', b'b']);
    let ReadCloseSessionError::MessageIncomplete { source } = &error else {
        panic!("{error:?}");
    };
    assert_eq!(source.completed(), 2);
    assert_eq!(source.expected(), 5);
    assert_eq!(
        error.to_string(),
        "the stream ended inside the application error message"
    );
}

#[test]
fn stream_ending_at_the_start_of_the_message_is_a_message_incomplete_error() {
    let error = value_error(4 + 1, &[0, 0, 0, 1]);
    let ReadCloseSessionError::MessageIncomplete { source } = &error else {
        panic!("{error:?}");
    };
    assert_eq!(source.completed(), 0);
    assert_eq!(source.expected(), 1);
}

#[test]
fn message_that_is_not_utf8_is_a_message_not_utf8_error() {
    let cases: [(&[u8], usize); 4] = [
        (&[0xff], 0),
        (b"ab\xc3", 2),
        (b"a\xc3\x28", 1),
        (b"\xe2\x82", 0),
    ];
    for (message, valid_up_to) in cases {
        let mut value = vec![0, 0, 0, 1];
        value.extend_from_slice(message);
        let error = value_error(4 + message.len() as u64, &value);
        let ReadCloseSessionError::MessageNotUtf8 { source } = &error else {
            panic!("{message:?}: {error:?}");
        };
        assert_eq!(source.valid_up_to(), valid_up_to, "{message:?}");
        assert_eq!(
            error.to_string(),
            "the application error message is not UTF-8"
        );
    }
}

#[test]
fn invalid_utf8_leaves_the_next_capsule_intact() {
    let mut input: &[u8] = &[
        0x68, 0x43, 7, 0, 0, 0, 1, 0xff, b'a', b'b', // Invalid first message byte.
        0x68, 0x43, 6, 0, 0, 0, 2, b'o', b'k',
    ];
    let header = input.sync_decode_unpin::<CapsuleHeader>().unwrap();
    let checked = CloseSessionHeader::new(header).unwrap();
    assert!(matches!(
        input.sync_read_close_session_unpin(checked),
        Err(ReadCloseSessionError::MessageNotUtf8 { source }) if source.valid_up_to() == 0
    ));
    let (next, rest) = read_all(input);
    assert_eq!(next, close(2, "ok"));
    assert!(rest.is_empty());
}

#[test]
fn reading_that_fails_is_reported_with_the_count() {
    let header = CloseSessionHeader::new(close_header(4 + 3)).unwrap();
    let mut input = Std::new(FailAfter(&[0, 0, 0, 1, b'a']));
    let error = input.sync_read_close_session_unpin(header).unwrap_err();
    let ReadCloseSessionError::MessageReceiver { completed, .. } = &error else {
        panic!("{error:?}");
    };
    assert_eq!(*completed, 1);
    assert_eq!(
        error.to_string(),
        "could not read the application error message"
    );
    assert_eq!(
        core::error::Error::source(&error).unwrap().to_string(),
        "source failed"
    );

    let mut input = Std::new(FailAfter(&[0, 0]));
    let error = input.sync_read_close_session_unpin(header).unwrap_err();
    let ReadCloseSessionError::Code { source } = &error else {
        panic!("{error:?}");
    };
    assert!(source.host_error().is_some());
    assert_eq!(source.completed(), 2);
}

#[test]
fn display_of_the_header_errors() {
    let error = CloseSessionHeader::new(close_header(4 + 2000)).unwrap_err();
    assert_eq!(
        error.to_string(),
        "the application error message of a WT_CLOSE_SESSION is too long"
    );
    assert_eq!(
        core::error::Error::source(&error).unwrap().to_string(),
        "the application error message is 2000 bytes, above the limit of 1024 bytes"
    );
}
