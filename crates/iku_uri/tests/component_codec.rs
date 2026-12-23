use bytes::{Buf, Bytes, BytesMut};
use iku_uri::{Authority, PathAndQuery, Scheme};
use nitori_codec::host::{DecodeHostExt, EncodeHostExt};
use nitori_io::KnownLen;

#[test]
fn bounded_inputs_are_consumed_and_preserve_spelling() {
    let storage = b"HtTpS".to_vec();
    let mut input = storage.as_slice();
    let scheme = input.sync_decode_unpin::<Scheme<&[u8]>>().unwrap();
    assert!(input.is_empty());
    assert!(core::ptr::eq(scheme.as_bytes(), storage.as_slice()));
    assert_eq!(scheme, Scheme::HTTPS);
    let mut output = BytesMut::new();
    output.sync_encode_unpin(&scheme).unwrap();
    assert_eq!(scheme.known_len(), output.len());
    assert_eq!(&output[..], b"https");
    assert_eq!(scheme.as_bytes(), b"HtTpS");

    let mut source = Bytes::from(b"__ExAmPlE.org:00443".to_vec());
    source.advance(2);
    let start = source.as_ptr();
    let authority = source.sync_decode_unpin::<Authority>().unwrap();
    assert!(source.is_empty());
    assert_eq!(authority.host_bytes().as_ptr(), start);
    assert_eq!(authority.host_bytes(), b"ExAmPlE.org");
    output.clear();
    output.sync_encode_unpin(&authority).unwrap();
    assert_eq!(&output[..], b"example.org:443");
    assert_eq!(output.len(), authority.known_len());
    assert_eq!(output.freeze(), authority.to_bytes());
}

#[test]
fn path_keeps_query_spelling_and_reports_invalid_escapes() {
    let mut source = Bytes::from_static(b"/PaTh?Q=%2F");
    let path = source.sync_decode_unpin::<PathAndQuery>().unwrap();
    let mut output = BytesMut::new();
    output.sync_encode_unpin(&path).unwrap();
    assert_eq!(path.known_len(), output.len());
    assert_eq!(&output[..], b"/PaTh?Q=%2F");

    let empty = Bytes::new().sync_decode_unpin::<PathAndQuery>().unwrap();
    assert_eq!(empty, PathAndQuery::EMPTY);
    output.clear();
    output.sync_encode_unpin(&empty).unwrap();
    assert_eq!(empty.known_len(), 0);
    assert!(output.is_empty());

    let mut invalid = b"/broken%G0".as_slice();
    let error = invalid
        .sync_decode_unpin::<PathAndQuery<&[u8]>>()
        .unwrap_err();
    assert_eq!(error, PathAndQuery::from_static("/broken%G0").unwrap_err());
    assert!(invalid.is_empty());
}

#[test]
fn segmented_values_encode_without_losing_chunk_or_port_boundaries() {
    for input in [
        "EXAMPLE.COM:",
        "Ex.Com:000",
        "[2001:DB8::A]:65535",
        "a%2Fb:13",
    ] {
        let bytes = input.as_bytes();
        let expected = Authority::new(bytes).unwrap().to_bytes();
        for split in 0..=bytes.len() {
            let authority = Authority::from_data(bytes[..split].chain(&bytes[split..])).unwrap();
            let mut output = BytesMut::new();
            output.sync_encode_unpin(&authority).unwrap();
            assert_eq!(authority.known_len(), expected.len());
            assert_eq!(output.freeze(), expected);
        }
    }
    let text = "a".repeat(127) + "BBB" + &"z".repeat(200) + "QQQ";
    let scheme = Scheme::new(text.as_bytes()).unwrap();
    let mut output = BytesMut::new();
    output.sync_encode_unpin(scheme).unwrap();
    assert_eq!(&output[..], text.to_ascii_lowercase().as_bytes());
}

#[test]
fn short_sink_keeps_the_encoded_prefix_and_reports_progress() {
    let scheme = Scheme::from_static("HtTpS").unwrap();
    let mut bytes = [0; 3];
    let mut limited = &mut bytes[..];
    let error = limited.sync_encode_unpin(&scheme).unwrap_err();
    assert_eq!(error.completed(), 3);
    assert_eq!(&bytes, b"htt");
}

#[derive(Default)]
struct Segments<'a>(&'a [u8], &'a [u8]);

impl nitori_bytes::AsBuf for Segments<'_> {
    type Buf<'a>
        = bytes::buf::Chain<&'a [u8], &'a [u8]>
    where
        Self: 'a;

    fn as_buf(&self) -> Self::Buf<'_> {
        self.0.chain(self.1)
    }
}

nitori_call::direct_receiver!(impl ['a] for Segments<'a>);

#[test]
fn decoding_takes_both_segments_without_coalescing() {
    use nitori_bytes::AsBuf;
    let text = b"Ex%41mple.COM:00443".to_vec();
    for split in 0..=text.len() {
        let (a, b) = text.split_at(split);
        let mut source = Segments(a, b);
        let value = source
            .sync_decode_unpin::<Authority<Segments<'_>>>()
            .unwrap();
        assert_eq!(source.as_buf().remaining(), 0);
        let cursor = value.as_buf();
        assert!(core::ptr::eq(*cursor.first_ref(), a));
        assert!(core::ptr::eq(*cursor.last_ref(), b));
        assert_eq!(value.to_bytes(), b"ex%41mple.com:443".as_slice());
        assert!(value.eq_normalized(&Authority::new(b"example.com").unwrap(), &Scheme::HTTPS));
    }
}
