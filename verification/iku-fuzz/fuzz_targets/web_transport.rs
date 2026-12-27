//! The WebTransport capsules and fields of `iku_web_transport`, compared with
//! draft-ietf-webtrans-http3-17 and draft-ietf-webtrans-http2-16 over the
//! Capsule Protocol (RFC 9297 §3.2) and structured fields (RFC 9651).
//!
//! Input: `[mode, a, b, bytes...]`. `mode % 4` is a stream of capsules, a
//! close constructed from the input, field lines, or one header near the
//! limits of a value. For a stream, `a` and `b` are the sizes of the pieces
//! of the source and an odd `mode / 4` makes it suspend. For a header,
//! `[a, b] % 1100` is the declared length, and the first of `bytes` chooses
//! a close, a drain or another type. For a constructed close, the message is the character at the
//! start of `bytes` repeated `[a, b] % 1100` times. For fields, the lines of
//! `bytes` are separated by LF; an even `a` puts them under
//! `WT-Available-Protocols`, an odd `a` under `WT-Protocol`.
//!
//! Checked: the capsule types of the drafts; a `WT_CLOSE_SESSION` header is
//! accepted exactly with 4 to 1028 bytes of value and a
//! `WT_DRAIN_SESSION` header exactly with none; the value is read as a 32-bit
//! code and a UTF-8 message, inside the declared length, and a short stream or
//! bad UTF-8 is reported as such; writing the header and value gives the bytes
//! read; a message is limited to 1024 bytes; the two fields are a list of
//! strings and a string item as the reference reads them, and what is set
//! reads back.
#![no_main]

use iku_capsule::{CapsuleHeader, CapsulePayload, CapsuleType, PayloadError, ReadHeaderError};
use iku_fuzz::{
    sf,
    source::{Source, Span, complete},
    varint,
};
use iku_semantics::field::{
    FieldLine, FieldName, FieldSection, FieldValue, ReadField as _, SetField as _,
};
use iku_web_transport::{
    ApplicationErrorMessage, AvailableProtocols, AvailableProtocolsError, AvailableProtocolsKey,
    CloseSession, CloseSessionHeader, CloseSessionHeaderError, DrainSession,
    DrainSessionHeaderError, ReadCloseSessionError, ReadCloseSessionHostExt, SelectedProtocol,
    SelectedProtocolError, SelectedProtocolKey, WebTransportCapsuleType,
    WriteCloseSessionValueHostExt,
};
use libfuzzer_sys::fuzz_target;
use nitori_codec::prelude::*;
use nitori_io::adapters::ReadChunkSkip;
use sakuya_var_int::VarInt;

const CLOSE: u64 = 0x2843;
const DRAIN: u64 = 0x78ae;

fn check_type(value: u64) {
    let kind = CapsuleType::new(VarInt::new(value).unwrap());
    let found = WebTransportCapsuleType::from_capsule_type(kind);
    // WT_CLOSE_SESSION, WT_DRAIN_SESSION and the block of the other capsules.
    let known = value == CLOSE || value == DRAIN || (0x190b_4d38..=0x190b_4d44).contains(&value);
    assert_eq!(found.is_some(), known);
    if let Some(found) = found {
        assert_eq!(found.capsule_type(), kind);
        assert_eq!(
            found == WebTransportCapsuleType::CloseSession,
            value == CLOSE
        );
        assert_eq!(
            found == WebTransportCapsuleType::DrainSession,
            value == DRAIN
        );
    }
}

fn check_drain(header: CapsuleHeader) {
    let (kind, length) = (header.capsule_type().get().get(), header.length().get());
    match DrainSession::from_header(header) {
        Ok(DrainSession) => assert_eq!((kind, length), (DRAIN, 0)),
        Err(DrainSessionHeaderError::NotDrainSession { .. }) => assert_ne!(kind, DRAIN),
        Err(DrainSessionHeaderError::NotEmpty { source }) => {
            assert!(kind == DRAIN && length != 0);
            assert_eq!(source.length().get(), length);
        }
    }
}

fn check_close_header(header: CapsuleHeader) -> Option<CloseSessionHeader> {
    let (kind, length) = (header.capsule_type().get().get(), header.length().get());
    match CloseSessionHeader::new(header) {
        Ok(close) => {
            assert!(kind == CLOSE && (4..=1028).contains(&length));
            assert_eq!(close.message_len() as u64, length - 4);
            assert_eq!(close.capsule_header(), header);
            return Some(close);
        }
        Err(CloseSessionHeaderError::NotCloseSession { .. }) => assert_ne!(kind, CLOSE),
        Err(CloseSessionHeaderError::TooShort { .. }) => assert!(kind == CLOSE && length < 4),
        Err(CloseSessionHeaderError::MessageTooLong { source }) => {
            assert!(kind == CLOSE && length > 1028);
            assert_eq!(source.length(), length - 4);
        }
    }
    None
}

fn check_stream(stream: &[u8], a: u8, b: u8, suspend: bool) {
    let mut source = Source::new(stream, [a, b, 1, 0], suspend, None);
    let polls = 2 * stream.len() + 8;
    loop {
        let start = source.offset();
        // A header is two integers; the stream may end only between headers.
        let rest = &stream[start..];
        let expected =
            varint::read(rest).and_then(|kind| Some((kind, varint::read(&rest[kind.width..])?)));
        let header = match complete(
            polls,
            source.decode_unpin::<CapsuleHeader<CapsuleType, Span>>(),
        ) {
            Ok(header) => header.without_metadata(),
            Err(ReadHeaderError::Type { source })
                if source.is_incomplete() && source.completed() == 0 =>
            {
                assert!(rest.is_empty(), "the stream has not ended");
                break;
            }
            Err(error) => {
                assert!(!rest.is_empty() && expected.is_none(), "{error:?}");
                break;
            }
        };
        let value_start = source.offset();
        let (kind, length) = expected.expect("two integers");
        assert_eq!(header.capsule_type().get().get(), kind.value);
        assert_eq!(header.length().get(), length.value);
        assert_eq!(value_start - start, kind.width + length.width);
        check_type(header.capsule_type().get().get());
        check_drain(header);
        let length = header.length().get();
        let available = (stream.len() - value_start) as u64;
        let Some(close) = check_close_header(header) else {
            if length > available {
                break;
            }
            let value = CapsulePayload::new(ReadChunkSkip::new(&mut source), header.length());
            complete(polls, value.finish()).unwrap();
            continue;
        };
        let mut value = CapsulePayload::new(&mut source, header.length());
        let result = complete(polls, value.read_close_session_unpin(close));
        let left = value.remaining().get();
        assert_eq!(length - left, length.min(available), "the value's bounds");
        let bytes = &stream[value_start..value_start + length.min(available) as usize];
        match result {
            Ok(session) => {
                assert!(length <= available);
                let code = u32::from_be_bytes(bytes[..4].try_into().unwrap());
                assert_eq!(session.application_error_code(), code);
                let message = session.application_error_message().as_str();
                assert_eq!(message.as_bytes(), &bytes[4..]);
                assert_eq!(
                    session.application_error_code.metadata,
                    Span {
                        start: value_start,
                        end: value_start + 4
                    }
                );
                if length > 4 {
                    assert_eq!(
                        session.application_error_message.metadata,
                        Span {
                            start: value_start + 4,
                            end: value_start + length as usize
                        }
                    );
                }
                let again = CloseSession::new(code, session.into_application_error_message());
                let mut written = Vec::new();
                written.sync_encode_unpin(header).unwrap();
                written
                    .sync_write_close_session_value_unpin(&again)
                    .unwrap();
                assert_eq!(written, &stream[start..value_start + length as usize]);
            }
            Err(ReadCloseSessionError::Code { .. }) => {
                assert!(available < 4);
                break;
            }
            Err(ReadCloseSessionError::MessageReceiver {
                source: PayloadError::Truncated { missing },
                completed,
            }) => {
                assert!(available >= 4 && available < length);
                assert_eq!(completed as u64, available - 4);
                assert_eq!(missing.get().get(), length - available);
                break;
            }
            Err(ReadCloseSessionError::MessageNotUtf8 { .. }) => {
                assert!(length <= available);
                assert!(std::str::from_utf8(&bytes[4..]).is_err());
            }
            Err(error) => panic!("unexpected failure: {error:?}"),
        }
    }
}

fn check_constructed(a: u8, b: u8, bytes: &[u8]) {
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(4)]);
    let unit = text.chars().next().unwrap_or('x');
    let mut message = String::new();
    for _ in 0..usize::from(u16::from_be_bytes([a, b])) % 1100 {
        message.push(unit);
    }
    let length = message.len();
    let Ok(message) = ApplicationErrorMessage::new(message.clone()) else {
        assert!(length > 1024);
        return;
    };
    assert!(length <= 1024);
    let code = bytes
        .iter()
        .fold(0u32, |n, &b| n.rotate_left(8) ^ u32::from(b));
    let close = CloseSession::new(code, message);
    let header = close.header().capsule_header();
    let mut wire = Vec::new();
    wire.sync_encode_unpin(header).unwrap();
    wire.sync_write_close_session_value_unpin(&close).unwrap();
    let mut expected = varint::shortest(CLOSE);
    expected.extend(varint::shortest(length as u64 + 4));
    expected.extend(code.to_be_bytes());
    expected.extend(close.application_error_message().as_str().bytes());
    assert_eq!(wire, expected);
    check_stream(&wire, a, b, a & 1 != 0);
    let value = &wire[wire.len() - length - 4..];
    let mut input = value;
    let read = input.sync_read_close_session_unpin(close.header()).unwrap();
    assert_eq!(read.application_error_code(), code);
    assert_eq!(
        read.application_error_message(),
        close.application_error_message()
    );

    let mut drain = Vec::new();
    drain.sync_encode_unpin(DrainSession::header()).unwrap();
    assert_eq!(drain, [0x80, 0, 0x78, 0xae, 0]);
    check_stream(&drain, a, b, false);
}

/// A header whose declared length is around the limits, which a stream of
/// arbitrary bytes rarely declares.
fn check_limits(length: u16, bytes: &[u8]) {
    let kind = match bytes.first().copied().unwrap_or(0) {
        0 => CLOSE,
        1 => DRAIN,
        other => 0x190b_4d36 + u64::from(other % 16),
    };
    let mut wire = varint::shortest(kind);
    wire.extend(varint::shortest(length.into()));
    check_stream(&wire, 0, 0, false);
}

/// The strings of a `WT-Available-Protocols` field of `lines`, or the first
/// thing wrong with them in order: the index of a member that is not a string,
/// or `None` for lines that are not a list.
fn available(lines: &[&[u8]]) -> Result<Vec<Vec<u8>>, Option<usize>> {
    let mut strings = Vec::new();
    for line in lines {
        if line.is_empty() && lines.len() > 1 {
            return Err(None);
        }
        let parsed = sf::list(line);
        for member in parsed.members {
            match member {
                sf::Member::Item(sf::Item {
                    bare: sf::Bare::String(string),
                    ..
                }) => strings.push(string),
                _ => return Err(Some(strings.len())),
            }
        }
        if !parsed.whole {
            return Err(None);
        }
    }
    Ok(strings)
}

fn section(name: &'static str, lines: &[&[u8]]) -> Option<FieldSection> {
    let name = FieldName::from_static(name).unwrap();
    lines
        .iter()
        .map(|line| {
            let value = FieldValue::from_buf(*line).ok()?;
            Some(FieldLine::with_default_indexing(name.clone(), value))
        })
        .collect()
}

fn check_available(lines: &[&[u8]], fields: FieldSection) {
    let ours = fields.read_field(AvailableProtocolsKey);
    let strings = |value: &AvailableProtocols| -> Vec<Vec<u8>> {
        value
            .protocols()
            .iter()
            .map(|p| p.as_str().as_bytes().to_vec())
            .collect()
    };
    if lines.is_empty() {
        assert_eq!(ours, Ok(None));
        return;
    }
    match ours {
        Ok(value) => {
            let value = value.expect("there are lines");
            assert_eq!(Ok(strings(&value)), available(lines));
            let members: Vec<_> = strings(&value)
                .into_iter()
                .map(|s| {
                    sf::Member::Item(sf::Item {
                        bare: sf::Bare::String(s),
                        parameters: Vec::new(),
                    })
                })
                .collect();
            let written = value.to_field_value();
            assert_eq!(
                written.map(|v| v.as_bytes().to_vec()),
                sf::write_list(&members)
            );
            let mut set = fields.clone();
            set.set_field(AvailableProtocolsKey, value.clone()).unwrap();
            let again = set.read_field(AvailableProtocolsKey);
            // The empty list is not sent (RFC 9651 §4.1).
            let sent = (!members.is_empty()).then_some(value);
            assert_eq!(again, Ok(sent));
        }
        Err(AvailableProtocolsError::NotList { .. }) => {
            assert_eq!(available(lines), Err(None));
        }
        Err(AvailableProtocolsError::MemberNotString { member }) => {
            assert_eq!(available(lines), Err(Some(member)));
        }
    }
}

fn check_selected(lines: &[&[u8]], fields: FieldSection) {
    let ours = fields.read_field(SelectedProtocolKey);
    if lines.is_empty() {
        assert_eq!(ours, Ok(None));
        return;
    }
    let reference = match lines {
        [line] => sf::item(line),
        _ => None,
    };
    match ours {
        Ok(value) => {
            let value: SelectedProtocol = value.expect("there is a line");
            let string = value.protocol().as_str().as_bytes().to_vec();
            assert_eq!(
                reference.map(|i| i.bare),
                Some(sf::Bare::String(string.clone()))
            );
            let mut expected = Vec::new();
            sf::write_item(
                &sf::Item {
                    bare: sf::Bare::String(string),
                    parameters: Vec::new(),
                },
                &mut expected,
            );
            assert_eq!(value.to_field_value().as_bytes(), expected);
            let mut set = fields.clone();
            set.set_field(SelectedProtocolKey, value.clone()).unwrap();
            assert_eq!(set.len(), 1);
            assert_eq!(set.read_field(SelectedProtocolKey), Ok(Some(value)));
        }
        Err(SelectedProtocolError::NotItem { .. }) => assert!(reference.is_none()),
        Err(SelectedProtocolError::NotString) => {
            assert!(reference.is_some_and(|i| !matches!(i.bare, sf::Bare::String(_))));
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let [mode, a, b, bytes @ ..] = data else {
        return;
    };
    match mode % 4 {
        0 => check_stream(bytes, *a, *b, mode / 4 % 2 == 1),
        1 => check_constructed(*a, *b, bytes),
        3 => check_limits(u16::from_be_bytes([*a, *b]) % 1100, bytes),
        _ => {
            if bytes.len() > 1024 {
                return;
            }
            // No line at all is an empty input.
            let lines: Vec<&[u8]> = if bytes.is_empty() {
                Vec::new()
            } else {
                bytes.split(|&b| b == b'\n').take(8).collect()
            };
            if a % 2 == 0 {
                if let Some(fields) = section("wt-available-protocols", &lines) {
                    check_available(&lines, fields);
                }
            } else if let Some(fields) = section("wt-protocol", &lines) {
                check_selected(&lines, fields);
            }
        }
    }
});
