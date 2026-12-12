use super::*;
use crate::field::FieldLine;
use alloc::format;
use iku_uri::Host;

fn section(lines: &[&'static str]) -> FieldSection {
    lines
        .iter()
        .map(|value| {
            FieldLine::with_default_indexing(
                FieldName::HOST,
                FieldValue::new(Bytes::from_static(value.as_bytes())).unwrap(),
            )
        })
        .collect()
}

fn read(lines: &[&'static str]) -> Result<Option<HostField>, HostFieldError> {
    HostField::from_fields(&section(lines))
}

#[test]
fn host_field_is_none_without_a_line() {
    assert_eq!(HostField::from_fields(&<FieldSection>::new()), Ok(None));
    let mut fields = FieldSection::new();
    fields.append(FieldLine::with_default_indexing(
        FieldName::TE,
        FieldValue::from_static("x").unwrap(),
    ));
    assert_eq!(HostField::from_fields(&fields), Ok(None));
}

#[test]
fn host_field_reads_an_empty_value() {
    // RFC 9112 §3.2: a client sends an empty Host for a URI without authority.
    let host = read(&[""]).unwrap().unwrap();
    assert_eq!(host, HostField::Empty);
    assert_eq!(host.authority(), None);
    assert_eq!(host.to_field_value().as_bytes(), b"");
}

#[test]
fn host_field_reads_a_host_name() {
    // RFC 9112 §3.2 example, `Host: www.example.org`.
    let host = read(&["www.example.org"]).unwrap().unwrap();
    let authority = host.authority().unwrap();
    assert_eq!(authority.host(), Host::RegName(b"www.example.org"));
    assert_eq!(authority.port(), None);
    assert_eq!(host.to_field_value().as_bytes(), b"www.example.org");
}

#[test]
fn host_field_reads_a_host_and_port() {
    let host = read(&["example.com:8080"]).unwrap().unwrap();
    let authority = host.authority().unwrap();
    assert_eq!(authority.host_bytes(), b"example.com");
    assert_eq!(authority.port(), Some(8080));
    assert_eq!(host.to_field_value().as_bytes(), b"example.com:8080");
}

#[test]
fn host_field_lowercases_the_host_on_the_way_back() {
    let host = read(&["Example.COM"]).unwrap().unwrap();
    assert_eq!(host.to_field_value().as_bytes(), b"example.com");
}

#[test]
fn host_field_reads_an_ip_literal() {
    let host = read(&["[2001:db8::7]:80"]).unwrap().unwrap();
    assert_eq!(host.to_field_value().as_bytes(), b"[2001:db8::7]:80");
}

#[test]
fn host_field_round_trips_through_a_field_value() {
    for text in [
        "example.com",
        "example.com:8080",
        "192.0.2.16:1",
        "[::1]",
        "",
    ] {
        let value = FieldValue::new(Bytes::copy_from_slice(text.as_bytes())).unwrap();
        let mut fields = FieldSection::new();
        fields.append(FieldLine::with_default_indexing(FieldName::HOST, value));
        let host = HostField::from_fields(&fields).unwrap().unwrap();
        assert_eq!(host.to_field_value().as_bytes(), text.as_bytes());
    }
}

#[test]
fn host_field_rejects_two_lines() {
    assert_eq!(read(&["a", "b"]), Err(HostFieldError::Repeated));
    // Even two equal lines, and even when empty.
    assert_eq!(read(&["a", "a"]), Err(HostFieldError::Repeated));
    assert_eq!(read(&["", ""]), Err(HostFieldError::Repeated));
}

#[test]
fn host_field_rejects_userinfo() {
    let error = read(&["user@example.com"]).unwrap_err();
    assert!(matches!(
        error,
        HostFieldError::InvalidAuthority {
            source: AuthorityError::Userinfo { .. }
        }
    ));
}

#[test]
fn host_field_rejects_a_bad_port() {
    assert!(matches!(
        read(&["example.com:65536"]),
        Err(HostFieldError::InvalidAuthority {
            source: AuthorityError::PortOutOfRange { .. }
        })
    ));
}

#[test]
fn host_field_rejects_a_value_with_inner_space() {
    assert!(matches!(
        read(&["a b"]),
        Err(HostFieldError::InvalidAuthority {
            source: AuthorityError::InvalidRegNameCharacter { .. }
        })
    ));
}

#[test]
fn host_field_errors_display() {
    assert_eq!(
        format!("{}", HostFieldError::Repeated),
        "there are several host lines"
    );
    let error = read(&["a@b"]).unwrap_err();
    assert_eq!(format!("{error}"), "the host value is not an authority");
}

#[test]
fn segmented_host_keeps_its_spelling_until_written() {
    use bytes::Buf as _;
    use nitori_bytes::AsBuf as _;

    let original = Bytes::from_static(b"ExAmple.Org:0080");
    let field = HostField::from_data(original.slice(..3).chain(original.slice(3..))).unwrap();
    let mut raw = field.authority().unwrap().as_buf();
    assert!(core::ptr::eq(raw.chunk(), &original[..3]));
    assert_eq!(raw.copy_to_bytes(raw.remaining()), original);
    assert_eq!(field.to_field_value().as_bytes(), b"example.org:80");
}

#[test]
fn host_from_bytes_shares_the_original_host() {
    let raw = Bytes::from(b"NEWS.Example:443".to_vec());
    let mut fields = FieldSection::new();
    fields.append(FieldLine::with_default_indexing(
        FieldName::HOST,
        FieldValue::new(raw.clone()).unwrap(),
    ));
    let host = HostField::from_fields(&fields).unwrap().unwrap();
    let authority = host.authority().unwrap();
    assert!(core::ptr::eq(authority.host_bytes(), &raw[..12]));
    assert_eq!(host.to_field_value().as_bytes(), b"news.example:443");
}

#[test]
fn host_equality_does_not_require_comparable_storage() {
    use crate::token::tests::hash_writes;
    let a = HostField::from_data(b"EX".as_slice().chain(b"AMPLE:080".as_slice())).unwrap();
    let b = HostField::from_data(b"exam".as_slice().chain(b"ple:80".as_slice())).unwrap();
    assert_eq!(a, b);
    assert_eq!(hash_writes(&a), hash_writes(&b));
}

#[test]
fn indexed_host_uses_its_own_policy_and_shares_its_bytes() {
    use crate::field::FieldIndexing::{Allow, Never, NoInsert};

    let raw = Bytes::from(b"NEWS.Example:00443".to_vec());
    let fields: FieldSection = [
        FieldLine::with_indexing_policy(
            FieldName::TE,
            FieldValue::from_static("trailers").unwrap(),
            Never,
        ),
        FieldLine::with_indexing_policy(
            FieldName::HOST,
            FieldValue::new(raw.clone()).unwrap(),
            NoInsert,
        ),
        FieldLine::with_indexing_policy(
            FieldName::CONTENT_LENGTH,
            FieldValue::from_static("0").unwrap(),
            Allow,
        ),
    ]
    .into_iter()
    .collect();

    let host = HostField::from_indexed_fields(&fields).unwrap().unwrap();
    assert_eq!(host.indexing, NoInsert);
    let authority = host.value.authority().unwrap();
    assert_eq!(authority.host_bytes(), b"NEWS.Example");
    assert!(core::ptr::eq(authority.host_bytes(), &raw[..12]));
    assert_eq!(authority.port(), Some(443));
}

#[test]
fn indexed_host_distinguishes_absence_from_an_empty_value() {
    use crate::field::FieldIndexing::Never;

    let mut fields = FieldSection::new();
    fields.append(FieldLine::with_indexing_policy(
        FieldName::TE,
        FieldValue::from_static("trailers").unwrap(),
        Never,
    ));
    assert_eq!(HostField::from_indexed_fields(&fields), Ok(None));

    fields.append(FieldLine::with_indexing_policy(
        FieldName::HOST,
        FieldValue::from_static("").unwrap(),
        Never,
    ));
    assert_eq!(
        HostField::from_indexed_fields(&fields),
        Ok(Some(WithIndexing {
            value: HostField::Empty,
            indexing: Never,
        })),
    );
}

#[test]
fn indexed_host_checks_for_repeats_before_validating_values() {
    use crate::field::FieldIndexing::{Allow, Never};

    let mut fields = FieldSection::new();
    fields.append(FieldLine::with_indexing_policy(
        FieldName::HOST,
        FieldValue::from_static("user@host").unwrap(),
        Never,
    ));
    assert!(matches!(
        HostField::from_indexed_fields(&fields),
        Err(HostFieldError::InvalidAuthority {
            source: AuthorityError::Userinfo { .. },
        }),
    ));

    fields.append(FieldLine::with_indexing_policy(
        FieldName::TE,
        FieldValue::from_static("trailers").unwrap(),
        Allow,
    ));
    fields.append(FieldLine::with_indexing_policy(
        FieldName::HOST,
        FieldValue::from_static("host").unwrap(),
        Allow,
    ));
    assert_eq!(
        HostField::from_indexed_fields(&fields),
        Err(HostFieldError::Repeated),
    );
}

#[test]
fn indexed_host_accepts_a_segmented_field_value() {
    use crate::field::FieldIndexing::Never;

    let first = Bytes::from_static(b"Example.");
    let second = Bytes::from_static(b"COM:0080");
    let value = FieldValue::new(first.chain(second)).unwrap();
    let mut fields = FieldSection::new();
    fields.append(FieldLine::with_indexing_policy(
        FieldName::HOST,
        value,
        Never,
    ));
    let host = HostField::from_indexed_fields(&fields).unwrap().unwrap();

    assert_eq!(host.indexing, Never);
    let authority = host.value.authority().unwrap();
    assert_eq!(authority.host_bytes(), b"Example.COM");
    assert_eq!(authority.port(), Some(80));
    assert_eq!(host.value.to_field_value().as_bytes(), b"example.com:80");
}

#[test]
fn plain_host_needs_only_a_plain_field_line() {
    use crate::field::{FieldLineWithoutIndexing, PlainFieldLine};

    let mut fields = FieldSection::new();
    fields.append(FieldLineWithoutIndexing::new(
        FieldName::HOST,
        FieldValue::from_static("example.com").unwrap(),
    ));
    let host = HostField::from_fields(&fields).unwrap().unwrap();
    assert_eq!(host.authority().unwrap().host_bytes(), b"example.com");
}
