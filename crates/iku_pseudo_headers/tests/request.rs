//! Required pseudo-headers and indexing policies for each request form and for responses.

use bytes::Bytes;
use iku_pseudo_headers::{
    IntoRequestControlError, MethodField, MissingStatusError, Part, PseudoHeaderCollector,
    PseudoHeaderKind, PseudoHeadersPart, RequestPseudoHeaders, RequestPseudoHeadersError,
    StatusField, Uniform,
};
use iku_semantics::{
    field::{
        FieldIndexing::{self, Allow, Never, NoInsert},
        WithIndexing,
    },
    head::RequestControlError,
    target::{DoubleSlashPathError, EmptyPathError, MissingAuthorityError},
};
use iku_uri::Authority;
use nitori_hetero::list::List;

type Fields = <Part as PseudoHeadersPart>::Fields;
type Field<'a> = (&'static str, &'a str, FieldIndexing);

const GET: Field<'static> = (":method", "GET", Allow);
const OPTIONS: Field<'static> = (":method", "OPTIONS", NoInsert);
const CONNECT: Field<'static> = (":method", "CONNECT", NoInsert);
const HTTPS: Field<'static> = (":scheme", "https", Allow);
const AUTHORITY: Field<'static> = (":authority", "example.net", Never);
const AUTHORITY_WITH_PORT: Field<'static> = (":authority", "example.net:8443", Never);
const PATH: Field<'static> = (":path", "/api?item=1", NoInsert);
const ASTERISK: Field<'static> = (":path", "*", Never);

fn collect(fields: &[Field<'static>]) -> PseudoHeaderCollector<Fields> {
    let mut collector = PseudoHeaderCollector::<Fields>::new(PseudoHeaderKind::Request);
    for (line, &(name, value, indexing)) in fields.iter().enumerate() {
        collector
            .read_field(
                line,
                name.as_bytes(),
                Bytes::from_static(value.as_bytes()),
                indexing,
            )
            .unwrap();
    }
    collector
}

#[test]
fn standard_request_retains_value_policies() {
    let Ok(RequestPseudoHeaders::Standard {
        method,
        scheme,
        authority: Some(authority),
        path,
    }) = Part::request(collect(&[GET, HTTPS, AUTHORITY, PATH]))
    else {
        panic!("expected a standard request");
    };

    assert_eq!(method.value.as_bytes(), b"GET");
    assert_eq!(method.indexing, Allow);
    assert_eq!(scheme.value.as_bytes(), b"https");
    assert_eq!(scheme.indexing, Allow);
    assert_eq!(authority.value.host_bytes(), b"example.net");
    assert_eq!(authority.indexing, Never);
    assert_eq!(path.value.as_bytes(), b"/api?item=1");
    assert_eq!(path.indexing, NoInsert);
}

#[test]
fn asterisk_options_retains_policies_for_the_implicit_values() {
    let Ok(RequestPseudoHeaders::Asterisk {
        method_indexing,
        scheme,
        authority: None,
        path_indexing,
    }) = Part::request(collect(&[OPTIONS, HTTPS, ASTERISK]))
    else {
        panic!("expected an asterisk request without an authority");
    };

    assert_eq!(method_indexing, NoInsert);
    assert_eq!(scheme.value.as_bytes(), b"https");
    assert_eq!(scheme.indexing, Allow);
    assert_eq!(path_indexing, Never);

    let Ok(RequestPseudoHeaders::Asterisk {
        authority: Some(authority),
        ..
    }) = Part::request(collect(&[OPTIONS, HTTPS, AUTHORITY, ASTERISK]))
    else {
        panic!("expected an asterisk request with an authority");
    };
    assert_eq!(authority.value.host_bytes(), b"example.net");
    assert_eq!(authority.indexing, Never);
}

#[test]
fn connect_retains_the_authority_and_the_implicit_method_policy() {
    let Ok(RequestPseudoHeaders::Connect {
        method_indexing,
        authority,
    }) = Part::request(collect(&[CONNECT, AUTHORITY_WITH_PORT]))
    else {
        panic!("expected a CONNECT request");
    };

    assert_eq!(method_indexing, NoInsert);
    assert_eq!(authority.value.host_bytes(), b"example.net");
    assert_eq!(authority.value.port(), Some(8443));
    assert_eq!(authority.indexing, Never);
}

#[test]
fn rejects_connect_without_an_explicit_port_or_with_scheme_or_path() {
    assert!(matches!(
        Part::request(collect(&[CONNECT])),
        Err(RequestPseudoHeadersError::ConnectWithoutAuthority)
    ));
    assert!(matches!(
        Part::request(collect(&[CONNECT, AUTHORITY])),
        Err(RequestPseudoHeadersError::InconsistentRequest {
            source: RequestControlError::ConnectWithoutPort,
        })
    ));
    assert!(matches!(
        Part::request(collect(&[CONNECT, AUTHORITY_WITH_PORT, HTTPS])),
        Err(RequestPseudoHeadersError::ConnectWithScheme)
    ));
    assert!(matches!(
        Part::request(collect(&[CONNECT, AUTHORITY_WITH_PORT, PATH])),
        Err(RequestPseudoHeadersError::ConnectWithPath)
    ));
}

#[test]
fn rejects_asterisk_for_other_methods() {
    for method in [GET, (":method", "options", NoInsert)] {
        assert!(
            matches!(
                Part::request(collect(&[method, HTTPS, ASTERISK])),
                Err(RequestPseudoHeadersError::InconsistentRequest {
                    source: RequestControlError::AsteriskWithoutOptions,
                })
            ),
            "accepted asterisk for {}",
            method.1
        );
    }
}

#[test]
fn rejects_a_request_missing_method_scheme_or_path() {
    assert!(matches!(
        Part::request(collect(&[HTTPS, AUTHORITY, PATH])),
        Err(RequestPseudoHeadersError::MissingMethod)
    ));
    assert!(matches!(
        Part::request(collect(&[GET, AUTHORITY, PATH])),
        Err(RequestPseudoHeadersError::MissingScheme)
    ));
    assert!(matches!(
        Part::request(collect(&[GET, HTTPS, AUTHORITY])),
        Err(RequestPseudoHeadersError::MissingPath)
    ));
    assert!(matches!(
        Part::request(collect(&[OPTIONS, ASTERISK])),
        Err(RequestPseudoHeadersError::MissingScheme)
    ));
}

#[test]
fn another_scheme_can_have_an_empty_path() {
    const COAP: Field<'static> = (":scheme", "coap", Allow);
    const EMPTY: Field<'static> = (":path", "", Never);
    // An OPTIONS request too: HTTP/2 asks for `*` of http and https alone
    // (RFC 9113 §8.3.1).
    for fields in [
        [GET, COAP, AUTHORITY, EMPTY],
        [EMPTY, AUTHORITY, COAP, GET],
        [OPTIONS, COAP, AUTHORITY, EMPTY],
    ] {
        let Ok(RequestPseudoHeaders::Standard { path, .. }) = Part::request(collect(&fields))
        else {
            panic!("expected a standard request");
        };
        assert_eq!(path.value.as_bytes(), b"");
        assert_eq!(path.indexing, Never);
    }
}

#[test]
fn rejects_an_empty_path_for_http_and_https() {
    const EMPTY: Field<'static> = (":path", "", Never);
    for scheme in [HTTPS, (":scheme", "HTTP", Allow)] {
        for fields in [
            [GET, scheme, AUTHORITY, EMPTY],
            [EMPTY, AUTHORITY, scheme, GET],
            [OPTIONS, scheme, AUTHORITY, EMPTY],
        ] {
            assert_eq!(
                Part::request(collect(&fields)).err(),
                Some(RequestPseudoHeadersError::EmptyPath {
                    source: EmptyPathError,
                })
            );
        }
    }
}

#[test]
fn standard_options_can_borrow_values_without_authority() {
    let method = String::from("OPTIONS");
    let scheme = String::from("https");
    let path = String::from("/api?item=1");
    let mut collector =
        PseudoHeaderCollector::<Fields, Uniform<&[u8]>>::new(PseudoHeaderKind::Request);
    for (line, (name, value)) in [
        (b":method".as_slice(), method.as_bytes()),
        (b":scheme".as_slice(), scheme.as_bytes()),
        (b":path".as_slice(), path.as_bytes()),
    ]
    .into_iter()
    .enumerate()
    {
        collector.read_field(line, name, value, Never).unwrap();
    }

    let Ok(RequestPseudoHeaders::Standard {
        method: stored_method,
        scheme: stored_scheme,
        authority: None,
        path: stored_path,
    }) = Part::request(collector)
    else {
        panic!("expected a standard OPTIONS request without an authority");
    };

    assert!(core::ptr::eq(
        stored_method.value.as_bytes(),
        method.as_bytes()
    ));
    assert!(core::ptr::eq(
        stored_scheme.value.as_bytes(),
        scheme.as_bytes()
    ));
    assert!(core::ptr::eq(stored_path.value.as_bytes(), path.as_bytes()));
}

#[test]
fn response_requires_status_and_retains_its_policy() {
    type ResponseFields = List![StatusField, MethodField];

    let mut collector = PseudoHeaderCollector::<ResponseFields>::new(PseudoHeaderKind::Response);
    collector
        .read_field(0, b":status", Bytes::from_static(b"103"), Never)
        .unwrap();
    let Ok(status) = Part::response(collector) else {
        panic!("expected an informational response");
    };
    assert_eq!(status.value.get(), 103);
    assert_eq!(status.indexing, Never);

    let empty = PseudoHeaderCollector::<ResponseFields>::new(PseudoHeaderKind::Response);
    assert!(matches!(Part::response(empty), Err(MissingStatusError)));
}

#[test]
fn from_fields_defers_double_slash_path_without_authority_to_into_control() {
    const FOO: Field<'static> = (":scheme", "foo", Allow);
    const DOUBLE_SLASH: Field<'static> = (":path", "//evil.com/a", Never);
    let host = || WithIndexing {
        value: Authority::new(b"example.org").unwrap(),
        indexing: Allow,
    };

    // Without :authority, from_fields preserves the request so a Host header
    // can still supply the authority; into_control rejects it when none does.
    let parsed = Part::request(collect(&[GET, FOO, DOUBLE_SLASH])).unwrap();
    assert_eq!(
        parsed.into_control(None),
        Err(IntoRequestControlError::DoubleSlashPath {
            source: DoubleSlashPathError,
        })
    );
    let parsed = Part::request(collect(&[GET, FOO, DOUBLE_SLASH])).unwrap();
    assert!(parsed.into_control(Some(host())).is_ok());

    // An https request using Host instead of :authority can carry a // path.
    let parsed = Part::request(collect(&[GET, HTTPS, DOUBLE_SLASH])).unwrap();
    assert!(parsed.into_control(Some(host())).is_ok());
    let parsed = Part::request(collect(&[GET, HTTPS, DOUBLE_SLASH])).unwrap();
    assert_eq!(
        parsed.into_control(None),
        Err(IntoRequestControlError::MissingAuthority {
            source: MissingAuthorityError,
        })
    );
}
