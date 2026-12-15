use bytes::{Buf, Bytes, BytesMut};
use iku_semantics::{method::Method, protocol::Protocol, status::StatusCode};
use nitori_codec::host::{DecodeHostExt, EncodeHostExt};
use nitori_io::KnownLen;

#[test]
fn decoding_a_method_keeps_the_visible_storage_and_its_case() {
    let mut input = Bytes::from(b"__Patch".to_vec());
    input.advance(2);
    let start = input.as_ptr();
    let method = input.sync_decode_unpin::<Method>().unwrap();
    assert!(input.is_empty());
    assert_eq!(start, method.as_bytes().as_ptr());
    assert_eq!(method.as_bytes(), b"Patch");
    let mut sink = BytesMut::new();
    sink.sync_encode_unpin(&method).unwrap();
    assert_eq!(&sink[..], b"Patch");
    assert_eq!(method.known_len(), sink.len());
}

#[test]
fn protocol_borrows_the_input_and_retains_name_and_version_when_encoded() {
    let text = b"WebSocket/Draft02".to_vec();
    let mut input = text.as_slice();
    let protocol = input.sync_decode_unpin::<Protocol<&[u8]>>().unwrap();
    assert!(input.is_empty());
    assert!(core::ptr::eq(text.as_slice(), protocol.as_bytes()));
    assert_eq!(
        protocol,
        Protocol::from_static("websocket/Draft02").unwrap()
    );
    assert_ne!(
        protocol,
        Protocol::from_static("websocket/draft02").unwrap()
    );
    let mut sink = BytesMut::new();
    sink.sync_encode_unpin(&protocol).unwrap();
    assert_eq!(&sink[..], &text[..]);
    assert_eq!(protocol.known_len(), sink.len());
    sink.clear();
    let segmented = Protocol::new(text[..4].chain(&text[4..])).unwrap();
    sink.sync_encode_unpin(segmented).unwrap();
    assert_eq!(&sink[..], &text[..]);
}

#[test]
fn status_takes_exactly_one_whole_value() {
    for invalid in ["", "10", "099", "2000", "200 ", "600", "9+4"] {
        let mut input = invalid.as_bytes();
        let result = input.sync_decode_unpin::<StatusCode>();
        assert_eq!(result, StatusCode::parse(invalid.as_bytes()));
        assert!(result.is_err());
        assert!(input.is_empty());
    }
    let mut input = Bytes::from_static(b"204");
    let code = input.sync_decode_unpin::<StatusCode>().unwrap();
    assert!(input.is_empty());
    let mut sink = BytesMut::new();
    sink.sync_encode_unpin(code).unwrap();
    assert_eq!(&sink[..], b"204");
    assert_eq!(code.known_len(), sink.len());
}
