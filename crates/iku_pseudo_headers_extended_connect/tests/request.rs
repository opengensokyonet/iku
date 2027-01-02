//! Request form selection and validation with and without `:protocol`.

use bytes::Bytes;
use iku_pseudo_headers::{
    Part as HttpPart, PseudoHeaderCollector, PseudoHeaderKind, PseudoHeadersPart,
    RequestPseudoHeaders, RequestPseudoHeadersError, Uniform,
};
use iku_pseudo_headers_extended_connect::{ExtendedConnect, Part, RequestError};
use iku_semantics::{
    field::FieldIndexing::{self, Allow, Never, NoInsert},
    head::RequestControlError,
    target::EmptyPathError,
};
use nitori_hetero::{list::Concat, sum::Sum2};

type HttpFields = <HttpPart as PseudoHeadersPart>::Fields;
type Fields = <HttpFields as Concat<<Part as PseudoHeadersPart>::Fields>>::Output;
type Field<'a> = (&'static str, &'a str, FieldIndexing);

const GET: Field<'static> = (":method", "GET", Allow);
const CONNECT: Field<'static> = (":method", "CONNECT", NoInsert);
const HTTPS: Field<'static> = (":scheme", "https", Allow);
const AUTHORITY: Field<'static> = (":authority", "example.net", NoInsert);
const PATH: Field<'static> = (":path", "/chat?room=1", Never);
const PROTOCOL: Field<'static> = (":protocol", "WebSocket", Never);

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
fn extended_connect_accepts_protocol_before_or_after_the_other_fields() {
    for fields in [
        [PROTOCOL, HTTPS, CONNECT, PATH, AUTHORITY],
        [CONNECT, HTTPS, AUTHORITY, PATH, PROTOCOL],
    ] {
        let Ok(Sum2::V1(ExtendedConnect {
            method_indexing,
            protocol,
            scheme,
            authority: Some(authority),
            path,
        })) = Part::request(collect(&fields))
        else {
            panic!("expected Extended CONNECT with an authority");
        };

        assert_eq!(method_indexing, NoInsert);
        assert_eq!(protocol.value.as_bytes(), b"WebSocket");
        assert_eq!(protocol.indexing, Never);
        assert_eq!(scheme.value.as_bytes(), b"https");
        assert_eq!(scheme.indexing, Allow);
        assert_eq!(authority.value.host_bytes(), b"example.net");
        assert_eq!(authority.value.port(), None);
        assert_eq!(authority.indexing, NoInsert);
        assert_eq!(path.value.as_bytes(), b"/chat?room=1");
        assert_eq!(path.indexing, Never);
    }
}

#[test]
fn protocol_absence_selects_a_base_request_form() {
    assert!(matches!(
        Part::request(collect(&[GET, HTTPS, PATH])),
        Ok(Sum2::V0(RequestPseudoHeaders::Standard {
            authority: None,
            ..
        }))
    ));
    assert!(matches!(
        Part::request(collect(&[
            CONNECT,
            (":authority", "example.net:8443", Never),
        ])),
        Ok(Sum2::V0(RequestPseudoHeaders::Connect { .. }))
    ));
    assert!(matches!(
        Part::request(collect(&[
            (":method", "OPTIONS", Allow),
            HTTPS,
            (":path", "*", Never),
        ])),
        Ok(Sum2::V0(RequestPseudoHeaders::Asterisk { .. }))
    ));
}

#[test]
fn rejects_protocol_with_a_non_connect_method_or_an_asterisk_path() {
    for method in [GET, (":method", "connect", Allow)] {
        assert!(
            matches!(
                Part::request(collect(&[method, HTTPS, AUTHORITY, PATH, PROTOCOL])),
                Err(RequestError::ProtocolWithoutConnect)
            ),
            "accepted Extended CONNECT with method {}",
            method.1
        );
    }
    assert!(matches!(
        Part::request(collect(&[
            CONNECT,
            HTTPS,
            AUTHORITY,
            (":path", "*", Never),
            PROTOCOL,
        ])),
        Err(RequestError::Http {
            source: RequestPseudoHeadersError::InconsistentRequest {
                source: RequestControlError::AsteriskWithoutOptions,
            },
        })
    ));
}

#[test]
fn rejects_a_protocol_request_missing_method_scheme_or_path() {
    assert!(matches!(
        Part::request(collect(&[HTTPS, AUTHORITY, PATH, PROTOCOL])),
        Err(RequestError::Http {
            source: RequestPseudoHeadersError::MissingMethod,
        })
    ));
    assert!(matches!(
        Part::request(collect(&[CONNECT, AUTHORITY, PATH, PROTOCOL])),
        Err(RequestError::Http {
            source: RequestPseudoHeadersError::MissingScheme,
        })
    ));
    assert!(matches!(
        Part::request(collect(&[CONNECT, HTTPS, AUTHORITY, PROTOCOL])),
        Err(RequestError::Http {
            source: RequestPseudoHeadersError::MissingPath,
        })
    ));
}

#[test]
fn another_scheme_can_have_an_empty_path() {
    const COAP: Field<'static> = (":scheme", "coap", Allow);
    const EMPTY: Field<'static> = (":path", "", Never);
    for fields in [
        [CONNECT, PROTOCOL, COAP, AUTHORITY, EMPTY],
        [EMPTY, AUTHORITY, COAP, PROTOCOL, CONNECT],
    ] {
        let Ok(Sum2::V1(ExtendedConnect { path, .. })) = Part::request(collect(&fields)) else {
            panic!("expected Extended CONNECT");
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
            [CONNECT, PROTOCOL, scheme, AUTHORITY, EMPTY],
            [EMPTY, AUTHORITY, scheme, PROTOCOL, CONNECT],
        ] {
            assert_eq!(
                Part::request(collect(&fields)).err(),
                Some(RequestError::Http {
                    source: RequestPseudoHeadersError::EmptyPath {
                        source: EmptyPathError,
                    },
                })
            );
        }
    }
}

#[test]
fn extended_connect_can_borrow_values_without_authority() {
    let protocol_text = String::from("WebSocket");
    let path_text = String::from("/chat?room=1");
    let mut collector =
        PseudoHeaderCollector::<Fields, Uniform<&[u8]>>::new(PseudoHeaderKind::Request);
    for (line, (name, value)) in [
        (b":protocol".as_slice(), protocol_text.as_bytes()),
        (b":method".as_slice(), b"CONNECT".as_slice()),
        (b":scheme".as_slice(), b"https".as_slice()),
        (b":path".as_slice(), path_text.as_bytes()),
    ]
    .into_iter()
    .enumerate()
    {
        collector.read_field(line, name, value, Never).unwrap();
    }
    let Ok(Sum2::V1(ExtendedConnect {
        protocol,
        authority: None,
        path,
        ..
    })) = Part::request(collector)
    else {
        panic!("expected Extended CONNECT without an authority");
    };
    assert!(core::ptr::eq(
        protocol.value.as_bytes(),
        protocol_text.as_bytes()
    ));
    assert!(core::ptr::eq(path.value.as_bytes(), path_text.as_bytes()));
}
