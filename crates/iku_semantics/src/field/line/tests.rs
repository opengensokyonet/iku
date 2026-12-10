use super::*;
use bytes::Bytes;

fn name(text: &'static str) -> FieldName {
    FieldName::from_static(text).unwrap()
}

fn value(text: &'static str) -> FieldValue {
    FieldValue::new(Bytes::from_static(text.as_bytes())).unwrap()
}

#[test]
fn default_for_marks_sensitive_names_never() {
    for sensitive in [
        FieldName::AUTHORIZATION,
        FieldName::PROXY_AUTHORIZATION,
        FieldName::COOKIE,
        FieldName::SET_COOKIE,
    ] {
        assert_eq!(
            FieldIndexing::default_for(&sensitive),
            FieldIndexing::Never,
            "{sensitive}"
        );
    }

    for text in [
        "Authorization",
        "PROXY-AUTHORIZATION",
        "Cookie",
        "Set-Cookie",
    ] {
        assert_eq!(
            FieldIndexing::default_for(&name(text)),
            FieldIndexing::Never,
            "{text}"
        );
    }
}

#[test]
fn default_for_allows_other_names() {
    for text in [
        "host",
        "content-length",
        "x-custom",
        "cookie2",
        "set-cookie2",
        "www-authenticate",
    ] {
        assert_eq!(
            FieldIndexing::default_for(&name(text)),
            FieldIndexing::Allow,
            "{text}"
        );
    }
}

#[test]
fn with_default_indexing_matches_from_tuple() {
    for (field_name, field_value, expected) in [
        ("authorization", "Bearer tok", FieldIndexing::Never),
        ("proxy-authorization", "Basic abc", FieldIndexing::Never),
        ("cookie", "a=1", FieldIndexing::Never),
        ("set-cookie", "a=1; HttpOnly", FieldIndexing::Never),
        ("host", "example.com", FieldIndexing::Allow),
        ("x-test", "value", FieldIndexing::Allow),
    ] {
        let line = FieldLine::with_default_indexing(name(field_name), value(field_value));
        assert_eq!(line.name, name(field_name));
        assert_eq!(line.value, value(field_value));
        assert_eq!(line.indexing, expected);
        assert_eq!(
            FieldLine::from((name(field_name), value(field_value))),
            line
        );
    }
}

#[test]
fn explicit_no_insert_distinguishes_from_default() {
    let default_line = FieldLine::with_default_indexing(name("x-secret"), value("1"));
    let no_insert_line = FieldLine {
        name: name("x-secret"),
        value: value("1"),
        indexing: FieldIndexing::NoInsert,
    };
    assert_ne!(default_line, no_insert_line);
}
