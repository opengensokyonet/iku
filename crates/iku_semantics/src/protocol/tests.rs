use super::*;
use crate::token::tests::{Borrowed, hash_writes};
use alloc::format;

fn protocol(text: &'static str) -> Result<Protocol, ProtocolError> {
    Protocol::from_static(text)
}

#[test]
fn protocol_without_a_version() {
    let p = protocol("websocket").unwrap();
    assert_eq!(p.name(), b"websocket");
    assert_eq!(p.version(), None);
    assert_eq!(p.as_bytes(), b"websocket");
}

#[test]
fn only_unversioned_protocols_convert_to_tokens_without_copying() {
    let input = *b"WebSocket";
    let (first, last) = input.split_at(3);
    let name = Token::new(first.chain(last)).unwrap();
    let upgrade = Protocol::from(name);
    assert_eq!(upgrade, protocol("websocket").unwrap());
    let name = Token::try_from(upgrade).unwrap();
    assert_eq!(name, Token::from_static("WebSocket").unwrap());
    assert_ne!(name, Token::from_static("websocket").unwrap());
    let storage = name.into_bytes();
    assert!(core::ptr::eq(*storage.first_ref(), first));
    assert!(core::ptr::eq(*storage.last_ref(), last));

    let versioned = Protocol::new(first.chain(b"Socket/Case".as_slice())).unwrap();
    assert_eq!(Token::try_from(versioned), Err(VersionedProtocolError));
}

#[test]
fn protocol_with_a_version() {
    let p = protocol("HTTP/2.0").unwrap();
    assert_eq!(p.name(), b"HTTP");
    assert_eq!(p.version(), Some(&b"2.0"[..]));
    assert_eq!(p.as_bytes(), b"HTTP/2.0");
}

#[test]
fn protocol_new_takes_bytes() {
    let p = Protocol::new(Bytes::from_static(b"webtransport")).unwrap();
    assert_eq!(p.name(), b"webtransport");
}

#[test]
fn protocol_rejects_empty_input_as_a_name_error() {
    assert_eq!(
        protocol(""),
        Err(ProtocolError::Name {
            source: TokenError::Empty
        })
    );
}

#[test]
fn protocol_rejects_an_empty_name_before_a_slash() {
    assert_eq!(
        protocol("/1"),
        Err(ProtocolError::Name {
            source: TokenError::Empty
        })
    );
}

#[test]
fn protocol_rejects_an_empty_version_after_a_slash() {
    assert_eq!(
        protocol("a/"),
        Err(ProtocolError::Version {
            source: TokenError::Empty
        })
    );
}

#[test]
fn protocol_rejects_a_name_that_is_not_a_token() {
    let error = protocol("web socket").unwrap_err();
    assert!(matches!(
        error,
        ProtocolError::Name { source: TokenError::InvalidCharacter { source } }
            if source.index() == 3 && source.byte() == b' '
    ));
}

#[test]
fn protocol_rejects_a_version_that_is_not_a_token() {
    let error = protocol("a/b c").unwrap_err();
    // The index is counted from the start of the version.
    assert!(matches!(
        error,
        ProtocolError::Version { source: TokenError::InvalidCharacter { source } }
            if source.index() == 1 && source.byte() == b' '
    ));
}

#[test]
fn protocol_rejects_a_second_slash_in_the_version() {
    // `/` is not a tchar, so a version cannot hold one.
    assert!(matches!(
        protocol("a/b/c"),
        Err(ProtocolError::Version { source: TokenError::InvalidCharacter { source } })
            if source.index() == 1 && source.byte() == b'/'
    ));
}

#[test]
fn protocol_display_and_debug() {
    let p = protocol("a/1").unwrap();
    assert_eq!(format!("{p}"), "a/1");
    assert_eq!(format!("{p:?}"), "Protocol(a/1)");
}

#[test]
fn protocol_preserves_spelling_and_ignores_case_in_the_name() {
    assert_eq!(
        protocol("WebSocket").unwrap(),
        protocol("websocket").unwrap()
    );
    let mixed = protocol("WebTransport/Draft02").unwrap();
    assert_eq!(mixed.as_bytes(), b"WebTransport/Draft02");
    assert_eq!(mixed.name(), b"WebTransport");
    assert_eq!(mixed.version(), Some(&b"Draft02"[..]));
    assert_eq!(format!("{mixed}"), "WebTransport/Draft02");
    assert_ne!(mixed, protocol("webtransport/draft02").unwrap());
    assert_ne!(protocol("AB/c").unwrap(), protocol("A/bc").unwrap());
}

#[test]
fn protocol_errors_display() {
    assert_eq!(
        format!("{}", protocol("").unwrap_err()),
        "the protocol name is not a token"
    );
    assert_eq!(
        format!("{}", protocol("a/").unwrap_err()),
        "the protocol version is not a token"
    );
}

#[test]
fn every_split_preserves_protocol_equality_hash_and_spelling() {
    for (input, equivalent) in [
        ("WebTransport/Draft02", "webtransport/Draft02"),
        ("WebSocket", "websocket"),
    ] {
        let expected = protocol(equivalent).unwrap();
        let input_bytes = input.as_bytes();
        for split in 0..=input_bytes.len() {
            let (first, last) = input_bytes.split_at(split);
            let parsed = Protocol::new(first.chain(last)).unwrap();
            assert_eq!(parsed, expected, "{input} at {split}");
            assert_eq!(
                hash_writes(&parsed),
                hash_writes(&expected),
                "{input} at {split}"
            );
            assert_eq!(format!("{parsed}"), input, "{input} at {split}");
        }
    }
}

#[test]
fn protocol_keeps_borrowed_storage_and_lends_independent_cursors() {
    let input = *b"HTTP/2.0";
    let parsed = Protocol::new(Borrowed(&input)).unwrap();
    let mut cursor = parsed.as_buf();
    cursor.advance(5);
    assert_eq!(cursor.chunk(), b"2.0");
    assert!(core::ptr::eq(parsed.as_bytes(), input.as_slice()));
    assert!(core::ptr::eq(parsed.as_buf().chunk(), input.as_slice()));
    assert!(core::ptr::eq(parsed.name(), &input[..4]));
    assert!(core::ptr::eq(parsed.version().unwrap(), &input[5..]));
    assert!(core::ptr::eq(parsed.into_bytes().0, input.as_slice()));
}

#[test]
fn protocol_positions_use_the_remaining_input() {
    let mut input = b"(HT".as_slice().chain(b"TP/V2".as_slice());
    input.advance(1);
    let parsed = Protocol::new(input).unwrap();
    assert_eq!(parsed, protocol("http/V2").unwrap());
    assert_ne!(parsed, protocol("http/v2").unwrap());
    assert_eq!(format!("{parsed:?}"), "Protocol(HTTP/V2)");
    assert_eq!(parsed.into_bytes().remaining(), b"HTTP/V2".len());

    let mut bad = b"(a/".as_slice().chain(b"b/c".as_slice());
    bad.advance(1);
    assert!(matches!(
        Protocol::new(bad).unwrap_err(),
        ProtocolError::Version { source: TokenError::InvalidCharacter { source } }
            if source.index() == 1 && source.byte() == b'/'
    ));
}

#[test]
fn every_split_preserves_protocol_error_kind_and_index() {
    for input in ["", "/1", "name/", "na me/1/2", "name/v 1", "name/v/1"] {
        let error = protocol(input).unwrap_err();
        let bytes = input.as_bytes();
        for split in 0..=bytes.len() {
            let (first, last) = bytes.split_at(split);
            assert_eq!(
                Protocol::new(first.chain(last)).unwrap_err(),
                error,
                "{input:?} at {split}"
            );
        }
    }
}
