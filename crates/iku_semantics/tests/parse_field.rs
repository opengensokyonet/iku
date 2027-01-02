//! Parsing typed fields from repeated lines and segmented values.

use core::ptr;

use bytes::{Buf, Bytes};
use iku_semantics::{
    content_length::{ContentLength, ContentLengthError, ContentLengthKey},
    field::{FieldDefinition, FieldName, FieldValue, FieldValueError, ParseField},
    host::{HostField, HostFieldError, HostKey},
};
use iku_uri::AuthorityError;
use nitori_bytes::{AsBuf, Join};

fn values<D: AsBuf, const N: usize>(input: [D; N]) -> impl Iterator<Item = FieldValue<D>> {
    input.into_iter().map(|data| FieldValue::new(data).unwrap())
}

#[test]
fn host_distinguishes_absence_empty_values_and_repeated_lines() {
    assert_eq!(HostKey::parse_field(values::<&[u8], 0>([])), Ok(None));
    assert_eq!(
        HostKey::parse_field(values([b"".as_slice()])),
        Ok(Some(HostField::Empty)),
    );

    let invalid = b"u@example.org".as_slice();
    assert!(matches!(
        HostKey::parse_field(values([invalid])),
        Err(HostFieldError::InvalidAuthority {
            source: AuthorityError::Userinfo { source },
        }) if source.index() == 1
    ));
    assert_eq!(
        HostKey::parse_field(values([invalid, b"example.org"])),
        Err(HostFieldError::Repeated),
    );
}

#[test]
fn host_keeps_the_original_borrowed_chunks() {
    let input = *b"Example.org:0443";
    let (first, last) = input.split_at(5);
    let host = HostKey::parse_field(values([first.chain(last)]))
        .unwrap()
        .unwrap();
    let authority = host.authority().unwrap();
    assert_eq!(authority.port(), Some(443));
    let mut cursor = authority.as_buf();
    assert!(ptr::eq(cursor.chunk(), first));
    cursor.advance(first.len());
    assert!(ptr::eq(cursor.chunk(), last));
}

#[test]
fn host_moves_owned_bytes_without_copying() {
    let input = Bytes::from(b"Example.org:443".to_vec());
    let address = input.as_ptr();
    let host: HostField<Bytes> = HostKey::parse_field(values([input])).unwrap().unwrap();
    let authority = host.authority().unwrap();
    assert_eq!(authority.as_buf().chunk().as_ptr(), address);
    assert_eq!(authority.host_bytes(), b"Example.org");
}

#[test]
fn content_length_reads_split_numbers_and_keeps_cross_line_positions() {
    let parse = |second: &[u8]| {
        let (first, last) = second.split_at(2);
        ContentLengthKey::parse_field(values([
            b"42, 0".as_slice().chain(b"42".as_slice()),
            first.chain(last),
        ]))
    };
    assert_eq!(parse(b"0042"), Ok(Some(ContentLength::new(42))));
    assert_eq!(
        parse(b"004x"),
        Err(ContentLengthError::NotDecimal {
            member: 2,
            index: 3,
            byte: b'x',
        }),
    );
    assert_eq!(
        parse(b"0043"),
        Err(ContentLengthError::DifferentValues {
            member: 2,
            first: 42,
            second: 43,
        }),
    );
}

struct JoinedExample;

impl FieldDefinition for JoinedExample {
    fn name() -> FieldName {
        FieldName::from_static("x-example").unwrap()
    }

    type Value<D: AsBuf> = FieldValue<D>;
    type Error = FieldValueError;
}

impl<D: AsBuf + Join<'static>> ParseField<D> for JoinedExample {
    fn parse_field(
        mut values: impl Iterator<Item = FieldValue<D>>,
    ) -> Result<Option<FieldValue<D>>, FieldValueError> {
        let Some(first) = values.next() else {
            return Ok(None);
        };
        let joined = first
            .into_bytes()
            .join(b"| ", values.map(FieldValue::into_bytes));
        FieldValue::new(joined).map(Some)
    }
}

#[test]
fn an_external_parser_can_require_join_for_its_own_field() {
    fn check<D: AsBuf + Join<'static>>(store: impl Fn(&'static [u8]) -> D) {
        let joined: FieldValue<D> =
            JoinedExample::parse_field(values([store(b"third"), store(b""), store(b"first")]))
                .unwrap()
                .unwrap();
        assert_eq!(joined, FieldValue::from_static("third| | first").unwrap());
        assert_eq!(
            JoinedExample::parse_field(values([store(b"first"), store(b"")])),
            Err(FieldValueError::TrailingWhitespace),
        );
    }

    check(Bytes::from_static);
    check(|input| input.to_vec());
}
