//! Storage and encoding of HTTP methods, protocol identifiers and status codes.

use bytes::{Buf, BufMut, Bytes};
use iku_semantics::{method::Method, protocol::Protocol, status::StatusCode};

fn check_encoding(cursor: impl Buf, len: usize, bytes: Bytes, expected: &[u8]) {
    assert_eq!(len, expected.len());
    assert_eq!(cursor.remaining(), len);
    let mut output = Vec::new();
    output.put(cursor);
    assert_eq!(output, expected);
    assert_eq!(bytes, expected);
}

#[test]
fn method_shares_the_visible_storage_and_keeps_its_case() {
    let mut input = Bytes::from(b"__Patch".to_vec());
    input.advance(2);
    let start = input.as_ptr();
    let method = Method::new(input).unwrap();
    assert_eq!(start, method.as_bytes().as_ptr());
    assert_eq!(start, method.to_bytes().as_ptr());
    check_encoding(
        method.encoded(),
        method.encoded_len(),
        method.to_bytes(),
        b"Patch",
    );

    let fixed = Method::<&[u8]>::connect();
    assert_eq!(fixed.as_bytes().as_ptr(), fixed.to_bytes().as_ptr());
    check_encoding(
        fixed.encoded(),
        fixed.encoded_len(),
        fixed.to_bytes(),
        b"CONNECT",
    );
}

#[test]
fn protocol_borrows_the_input_and_retains_name_and_version_when_encoded() {
    let text = Bytes::from(b"WebSocket/Draft02".to_vec());
    let protocol = Protocol::new(text.clone()).unwrap();
    assert_eq!(text.as_ptr(), protocol.to_bytes().as_ptr());
    assert_eq!(
        protocol,
        Protocol::from_static("websocket/Draft02").unwrap()
    );
    assert_ne!(
        protocol,
        Protocol::from_static("websocket/draft02").unwrap()
    );
    check_encoding(
        protocol.encoded(),
        protocol.encoded_len(),
        protocol.to_bytes(),
        &text,
    );

    let segmented = Protocol::new(text[..4].chain(&text[4..])).unwrap();
    check_encoding(
        segmented.encoded(),
        segmented.encoded_len(),
        segmented.to_bytes(),
        &text,
    );
}

#[test]
fn every_status_shares_its_three_digits() {
    for number in 100..=599 {
        let code = StatusCode::new(number).unwrap();
        let bytes = code.to_bytes();
        assert_eq!(bytes.as_ptr(), code.to_bytes().as_ptr());
        check_encoding(
            code.encoded(),
            code.encoded_len(),
            bytes,
            number.to_string().as_bytes(),
        );
    }
}
