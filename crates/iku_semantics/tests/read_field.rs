//! Reading typed fields from field lines and cached values, including error positions.

use core::{borrow::Borrow, ptr};

use bytes::Buf;
use iku_semantics::{
    content_length::{ContentLength, ContentLengthError, ContentLengthKey},
    field::{
        Field, FieldDefinition, FieldLine, FieldLineWithoutIndexing, FieldName, FieldSection,
        FieldValue, PlainFieldLine, ReadField, SetField,
    },
    host::{HostField, HostFieldError, HostKey},
};
use iku_uri::AuthorityError;
use nitori_bytes::AsBuf;

fn indexed_line(name: FieldName, text: &'static str) -> FieldLine {
    FieldLine::with_default_indexing(name, FieldValue::from_static(text).unwrap())
}

fn check_host(head: &impl ReadField<HostKey>) {
    let output = head.read_field(HostKey).unwrap().unwrap();
    let authority = output.borrow().authority().unwrap();
    assert_eq!(authority.port(), Some(443));
    let mut octets = authority.as_buf();
    assert_eq!(
        octets.copy_to_bytes(octets.remaining()).as_ref(),
        b"Example.org:443",
    );
}

#[test]
fn both_builtin_line_types_read_segmented_names_and_values() {
    fn check<L: Field>(fields: &FieldSection<L>) {
        check_host(fields);
        assert_eq!(
            fields.read_field(ContentLengthKey),
            Ok(Some(ContentLength::new(42))),
        );
    }

    let host = *b"Example.org:443";
    let (first, last) = host.split_at(5);
    let lines = || {
        [
            (b"ho".as_slice().chain(b"st".as_slice()), first.chain(last)),
            (
                b"content-".as_slice().chain(b"length".as_slice()),
                b"04".as_slice().chain(b"2, 42".as_slice()),
            ),
        ]
        .map(|(name, value)| {
            (
                FieldName::from_lowercase(name).unwrap(),
                FieldValue::new(value).unwrap(),
            )
        })
    };
    let indexed: FieldSection<_> = lines()
        .into_iter()
        .map(|(name, value)| FieldLine::with_default_indexing(name, value))
        .collect();
    let plain: FieldSection<_> = lines()
        .into_iter()
        .map(|(name, value)| FieldLineWithoutIndexing::new(name, value))
        .collect();
    check(&indexed);
    check(&plain);

    let host: HostField = plain.read_field(HostKey).unwrap().unwrap();
    drop(plain);
    assert_eq!(host.authority().unwrap().host_bytes(), b"Example.org");
}

#[test]
fn read_field_distinguishes_absence_from_empty_host() {
    assert_eq!(HostKey::name(), FieldName::HOST);
    assert_eq!(ContentLengthKey::name(), FieldName::CONTENT_LENGTH);

    let mut fields = FieldSection::<FieldLine>::new();
    assert_eq!(fields.read_field(HostKey), Ok(None));
    assert_eq!(fields.read_field(ContentLengthKey), Ok(None));

    fields.append(indexed_line(HostKey::name(), ""));
    assert_eq!(fields.read_field(HostKey), Ok(Some(HostField::Empty)));
    assert_eq!(fields.read_field(ContentLengthKey), Ok(None));
}

#[test]
fn typed_host_errors_preserve_the_authority_error_and_repeated_line_rule() {
    let mut fields: FieldSection = [indexed_line(FieldName::HOST, "u@example.org")]
        .into_iter()
        .collect();
    assert!(matches!(
        fields.read_field(HostKey),
        Err(HostFieldError::InvalidAuthority {
            source: AuthorityError::Userinfo { source },
        }) if source.index() == 1
    ));

    fields.append(indexed_line(FieldName::HOST, "example.org"));
    assert_eq!(fields.read_field(HostKey), Err(HostFieldError::Repeated));
}

#[test]
fn typed_length_errors_preserve_the_member_and_byte_positions() {
    let fields = |second| -> FieldSection {
        [
            indexed_line(FieldName::CONTENT_LENGTH, "042"),
            indexed_line(FieldName::CONTENT_LENGTH, second),
        ]
        .into_iter()
        .collect()
    };
    assert_eq!(
        fields("4x").read_field(ContentLengthKey),
        Err(ContentLengthError::NotDecimal {
            member: 1,
            index: 1,
            byte: b'x',
        }),
    );
    assert_eq!(
        fields("43").read_field(ContentLengthKey),
        Err(ContentLengthError::DifferentValues {
            member: 1,
            first: 42,
            second: 43,
        }),
    );
}

struct CachedHost<D: AsBuf>(HostField<D>);

impl<D: AsBuf> SetField<HostKey, D> for CachedHost<D> {
    type Error = !;

    fn set_field(&mut self, _: HostKey, value: HostField<D>) -> Result<(), Self::Error> {
        self.0 = value;
        Ok(())
    }
}

impl<D: AsBuf> ReadField<HostKey> for CachedHost<D> {
    type Data<'a>
        = D
    where
        Self: 'a;
    type Output<'a>
        = &'a HostField<D>
    where
        Self: 'a;

    fn read_field(&self, _: HostKey) -> Result<Option<Self::Output<'_>>, HostFieldError> {
        Ok(Some(&self.0))
    }
}

#[test]
fn an_external_head_can_lend_its_cached_host_to_the_same_consumer() {
    let input = *b"Example.org:443";
    let (first, last) = input.split_at(5);
    let mut head = CachedHost(HostField::Empty);
    let Ok(()) = head.set_field(HostKey, HostField::from_data(first.chain(last)).unwrap());
    check_host(&head);

    let host = head.read_field(HostKey).unwrap().unwrap();
    assert!(ptr::eq(host, &head.0));
    let mut octets = host.authority().unwrap().as_buf();
    assert!(ptr::eq(octets.chunk(), first));
    octets.advance(first.len());
    assert!(ptr::eq(octets.chunk(), last));
}
