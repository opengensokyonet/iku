use bytes::{Buf, BufMut, Bytes};
use core::cell::Cell;
use iku_uri::{Authority, PathAndQuery, Scheme};
use nitori_bytes::AsBuf;

// Consecutive chunks can cover different amounts of the same prefix.
struct AlternatingPrefix<'a> {
    bytes: &'a [u8],
    short: Cell<bool>,
}

impl<'a> AlternatingPrefix<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            short: Cell::new(false),
        }
    }
}

impl AsBuf for AlternatingPrefix<'_> {
    type Buf<'a>
        = AlternatingPrefix<'a>
    where
        Self: 'a;

    fn as_buf(&self) -> Self::Buf<'_> {
        AlternatingPrefix::new(self.bytes)
    }
}

impl Buf for AlternatingPrefix<'_> {
    fn remaining(&self) -> usize {
        self.bytes.len()
    }

    fn chunk(&self) -> &[u8] {
        if self.short.replace(!self.short.get()) {
            &self.bytes[..self.bytes.len().min(1)]
        } else {
            self.bytes
        }
    }

    fn advance(&mut self, count: usize) {
        self.bytes.advance(count);
    }
}

#[test]
fn scheme_checks_the_whole_prefix_with_alternating_chunks() {
    let scheme = Scheme::new(AlternatingPrefix::new(b"aB")).unwrap();
    check_encoding(
        scheme.encoded(),
        scheme.encoded_len(),
        scheme.to_bytes(),
        b"ab",
    );
}

#[test]
fn authority_checks_the_host_with_alternating_chunks() {
    let authority = Authority::from_data(AlternatingPrefix::new(b"ab:80")).unwrap();
    check_encoding(
        authority.encoded(),
        authority.encoded_len(),
        authority.to_bytes(),
        b"ab:80",
    );
}

fn check_encoding(mut cursor: impl Buf, len: usize, owned: Bytes, expected: &[u8]) {
    assert_eq!(len, expected.len());
    assert_eq!(owned, expected);
    // Consume only part of each chunk, including the normalized port suffix.
    for (index, byte) in expected.iter().enumerate() {
        assert_eq!(cursor.remaining(), len - index);
        assert_eq!(cursor.get_u8(), *byte);
    }
    assert!(!cursor.has_remaining());
    assert!(cursor.chunk().is_empty());
}

#[test]
fn lowercase_scheme_shares_the_visible_range_and_mixed_case_retains_its_spelling() {
    let mut source = Bytes::from(b"__https".to_vec());
    source.advance(2);
    let start = source.as_ptr();
    let scheme = Scheme::new(source).unwrap();
    assert_eq!(scheme.encoded().chunk().as_ptr(), start);
    assert_eq!(scheme.to_bytes().as_ptr(), start);
    check_encoding(
        scheme.encoded(),
        scheme.encoded_len(),
        scheme.to_bytes(),
        b"https",
    );

    let mixed = Scheme::new(Bytes::from(b"HtTpS".to_vec())).unwrap();
    assert_eq!(mixed, Scheme::HTTPS);
    check_encoding(
        mixed.encoded(),
        mixed.encoded_len(),
        mixed.to_bytes(),
        b"https",
    );
    assert_eq!(mixed.as_bytes(), b"HtTpS");
    assert_ne!(mixed.to_bytes().as_ptr(), mixed.as_bytes().as_ptr());
}

#[test]
fn authority_shares_canonical_bytes_and_preserves_input_when_normalizing() {
    for text in [
        "example.org",
        "example.org:",
        "example.org:0",
        "example.org:443",
    ] {
        let source = Bytes::from(text.to_owned());
        let start = source.as_ptr();
        let authority = Authority::from_data(source).unwrap();
        let bytes = authority.to_bytes();
        assert_eq!(bytes.as_ptr(), start);
        check_encoding(
            authority.encoded(),
            authority.encoded_len(),
            bytes,
            text.trim_end_matches(':').as_bytes(),
        );
    }
    let mut source = Bytes::from(b"__ExAmPlE.org:00443".to_vec());
    source.advance(2);
    let start = source.as_ptr();
    let authority = Authority::from_data(source).unwrap();
    check_encoding(
        authority.encoded(),
        authority.encoded_len(),
        authority.to_bytes(),
        b"example.org:443",
    );
    assert_eq!(authority.host_bytes().as_ptr(), start);
    assert_eq!(authority.host_bytes(), b"ExAmPlE.org");
}

#[test]
fn path_keeps_query_spelling_and_reports_invalid_escapes() {
    let source = Bytes::from(b"/PaTh?Q=%2F".to_vec());
    let start = source.as_ptr();
    let path = PathAndQuery::new(source).unwrap();
    assert_eq!(path.to_bytes().as_ptr(), start);
    check_encoding(
        path.encoded(),
        path.encoded_len(),
        path.to_bytes(),
        b"/PaTh?Q=%2F",
    );

    let empty = PathAndQuery::new(Bytes::new()).unwrap();
    assert_eq!(empty, PathAndQuery::EMPTY);
    check_encoding(empty.encoded(), empty.encoded_len(), empty.to_bytes(), b"");

    let error = PathAndQuery::new(b"/broken%G0".as_slice()).unwrap_err();
    assert_eq!(error, PathAndQuery::from_static("/broken%G0").unwrap_err());
}

#[test]
fn segmented_values_encode_without_losing_chunk_or_port_boundaries() {
    for (input, expected) in [
        ("EXAMPLE.COM:", "example.com"),
        ("Ex.Com:000", "ex.com:0"),
        ("example.com:00443", "example.com:443"),
        ("[2001:DB8::A]:65535", "[2001:db8::a]:65535"),
        ("a%2Fb:13", "a%2fb:13"),
    ] {
        let bytes = input.as_bytes();
        for split in 0..=bytes.len() {
            let authority = Authority::from_data(bytes[..split].chain(&bytes[split..])).unwrap();
            check_encoding(
                authority.encoded(),
                authority.encoded_len(),
                authority.to_bytes(),
                expected.as_bytes(),
            );
        }
    }
    let text = "a".repeat(127) + "BBB" + &"z".repeat(200) + "QQQ";
    let bytes = text.as_bytes();
    let scheme = Scheme::new(bytes[..130].chain(&bytes[130..])).unwrap();
    check_encoding(
        scheme.encoded(),
        scheme.encoded_len(),
        scheme.to_bytes(),
        text.to_ascii_lowercase().as_bytes(),
    );
}

#[test]
fn cursor_resumes_after_writing_a_prefix() {
    let scheme = Scheme::from_static("HtTpS").unwrap();
    let mut cursor = scheme.encoded();
    let mut prefix = [0; 3];
    prefix.as_mut_slice().put((&mut cursor).take(3));
    assert_eq!(&prefix, b"htt");
    assert_eq!(cursor.remaining(), 2);
    assert_eq!(cursor.chunk(), b"ps");
}

#[test]
fn parsing_retains_both_segments_without_coalescing() {
    let text = b"Ex%41mple.COM:00443".to_vec();
    for split in 0..=text.len() {
        let (a, b) = text.split_at(split);
        let value = Authority::from_data(a.chain(b)).unwrap();
        let cursor = value.as_buf();
        assert!(core::ptr::eq(*cursor.first_ref(), a));
        assert!(core::ptr::eq(*cursor.last_ref(), b));
        assert_eq!(value.to_bytes(), b"ex%41mple.com:443".as_slice());
        assert!(value.eq_normalized(&Authority::new(b"example.com").unwrap(), &Scheme::HTTPS));
    }
}
