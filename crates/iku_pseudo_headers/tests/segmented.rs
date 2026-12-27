//! Keep both slices of a chained input through synchronous parsing.

use bytes::{Buf, Bytes, buf::Chain};
use core::{marker::PhantomPinned, ptr};
use iku_pseudo_headers::{
    ParsePseudoHeaderValue, Part, Path, PseudoHeaderCollector, PseudoHeaderKind, PseudoHeadersPart,
    Uniform,
};
use iku_semantics::{
    field::{FieldIndexing, FieldLine, WithIndexing},
    head::{HeadTypes, IndexedHttpRequestControl, RequestHead},
    method::Method,
    protocol::Protocol,
    status::StatusCode,
};
use nitori_bytes::AsBuf;
use nitori_hetero::sum::Sum3;

type Input<'a> = Chain<&'a [u8], &'a [u8]>;

fn check_cursor<B: Buf>(encoded: impl Fn() -> B, len: usize, bytes: Bytes, expected: &[u8]) {
    assert_eq!(bytes, expected);
    assert_eq!(len, bytes.len());
    // Every possible initial skip, including part of a chunk, several chunks
    // and the whole value. Then consume the suffix one byte at a time.
    for skip in 0..=len {
        let mut cursor = encoded();
        assert_eq!(cursor.remaining(), len);
        cursor.advance(skip);
        for offset in skip..=len {
            let suffix = &bytes[offset..];
            assert_eq!(cursor.remaining(), suffix.len());
            cursor.advance(0);
            assert_eq!(cursor.remaining(), suffix.len());
            let chunk = cursor.chunk();
            assert_eq!(chunk.is_empty(), suffix.is_empty());
            assert!(suffix.starts_with(chunk));
            if let Some(&byte) = suffix.first() {
                assert_eq!(cursor.get_u8(), byte);
            }
        }
    }
}

#[test]
fn encoded_values_support_partial_and_cross_chunk_advances() {
    let chunks = |bytes: &'static [u8]| bytes[..2].chain(&bytes[2..4]).chain(&bytes[4..]);
    let method = Method::parse_value(chunks(b"Patch")).unwrap();
    check_cursor(
        || method.encoded(),
        method.encoded_len(),
        method.to_bytes(),
        b"Patch",
    );
    let fixed = Method::<&[u8]>::connect();
    check_cursor(
        || fixed.encoded(),
        fixed.encoded_len(),
        fixed.to_bytes(),
        b"CONNECT",
    );
    let protocol = Protocol::parse_value(chunks(b"Web/Draft")).unwrap();
    check_cursor(
        || protocol.encoded(),
        protocol.encoded_len(),
        protocol.to_bytes(),
        b"Web/Draft",
    );
    let status = StatusCode::parse_value(b"2".as_slice().chain(b"04".as_slice())).unwrap();
    check_cursor(
        || status.encoded(),
        status.encoded_len(),
        status.to_bytes(),
        b"204",
    );
    let path = Path::parse_value(chunks(b"/a%2Fb?Q")).unwrap();
    check_cursor(
        || path.encoded(),
        path.encoded_len(),
        path.to_bytes(),
        b"/a%2Fb?Q",
    );
    for input in [b"*".as_slice(), b""] {
        let path = Path::parse_value(input).unwrap();
        check_cursor(
            || path.encoded(),
            path.encoded_len(),
            path.to_bytes(),
            input,
        );
    }
}

#[test]
fn path_cursor_shares_the_requested_range_and_advances_once() {
    let input = Bytes::from(b"/abc?q".to_vec());
    let path = Path::new(input.clone()).unwrap();
    let mut cursor = path.encoded();
    cursor.advance(1);
    let part = cursor.copy_to_bytes(3);
    assert_eq!(part, b"abc".as_slice());
    assert_eq!(part.as_ptr(), input[1..].as_ptr());
    assert_eq!(cursor.remaining(), 2);
    assert_eq!(cursor.copy_to_bytes(2).as_ptr(), input[4..].as_ptr());
    assert!(cursor.chunk().is_empty());

    let star = Path::<Bytes>::Asterisk;
    let mut cursor = star.encoded();
    let start = cursor.chunk().as_ptr();
    assert!(cursor.copy_to_bytes(0).is_empty());
    assert_eq!(cursor.remaining(), 1);
    let part = cursor.copy_to_bytes(1);
    assert_eq!(part, b"*".as_slice());
    assert_eq!(part.as_ptr(), start);
    assert!(cursor.chunk().is_empty());
    assert!(cursor.copy_to_bytes(0).is_empty());
}

// No Default or Unpin bound should be needed for storage.
struct Segments<'a>(&'a [u8], &'a [u8], PhantomPinned);

impl<'a> From<Input<'a>> for Segments<'a> {
    fn from(input: Input<'a>) -> Self {
        Self(input.first_ref(), input.last_ref(), PhantomPinned)
    }
}

impl AsBuf for Segments<'_> {
    type Buf<'a>
        = Input<'a>
    where
        Self: 'a;

    fn as_buf(&self) -> Self::Buf<'_> {
        self.0.chain(self.1)
    }
}

impl HeadTypes for Segments<'_> {
    type RequestControl = IndexedHttpRequestControl<Self, Self, Self, Self>;
    type ResponseControl = WithIndexing<StatusCode>;
    type FieldLine = FieldLine;
}

#[test]
fn chained_inputs_reach_the_request_head_without_coalescing() {
    type Fields = <Part as PseudoHeadersPart>::Fields;
    let path = String::from("/a%2Fb?q=1");
    let (first, last) = path.as_bytes().split_at(4);
    let mut fields =
        PseudoHeaderCollector::<Fields, Uniform<Segments<'_>>>::new(PseudoHeaderKind::Request)
            .unwrap();
    for (line, (name, a, b)) in [
        (":method", "G", "ET"),
        (":scheme", "Ht", "TpS"),
        (":authority", "Example.", "org"),
    ]
    .into_iter()
    .enumerate()
    {
        fields
            .read_field(
                line,
                name.as_bytes(),
                a.as_bytes().chain(b.as_bytes()),
                FieldIndexing::Allow,
            )
            .unwrap();
    }
    fields
        .read_field(3, b":path", first.chain(last), FieldIndexing::Never)
        .unwrap();
    let head = RequestHead::<Segments<'_>> {
        control: Part::request(fields).unwrap().into_control(None).unwrap(),
        fields: Default::default(),
    };
    let Sum3::V0(target) = head.target() else {
        panic!("expected a standard request")
    };
    assert_eq!(target.path_and_query.indexing, FieldIndexing::Never);
    let input = target.path_and_query.value.as_buf();
    assert!(ptr::eq(*input.first_ref(), first));
    assert!(ptr::eq(*input.last_ref(), last));
}
