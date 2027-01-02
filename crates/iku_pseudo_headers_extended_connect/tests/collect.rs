//! Collecting and validating the `:protocol` pseudo-header for extended CONNECT.

use bytes::Bytes;
use core::error::Error;
use iku_pseudo_headers::{
    Part as HttpPart, PseudoHeaderCollector, PseudoHeaderKind, PseudoHeadersPart,
    ReadPseudoHeaderError,
};
use iku_pseudo_headers_extended_connect::{Part, ProtocolField};
use iku_semantics::{
    field::{FieldIndexing, WithIndexing},
    token::{InvalidTokenCharacterError, Token, TokenError},
};
use nitori_hetero::{ErrorSum, list::Concat, sum};

type HttpFields = <HttpPart as PseudoHeadersPart>::Fields;
type ExtendedFields = <Part as PseudoHeadersPart>::Fields;
type CombinedFields = <HttpFields as Concat<ExtendedFields>>::Output;

#[test]
fn protocol_is_only_known_with_extended_connect_selected() {
    let mut http = PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Request);
    let mut extended = PseudoHeaderCollector::<CombinedFields>::new(PseudoHeaderKind::Request);
    let protocol = Bytes::from(b"WebSocket".to_vec());
    let start = protocol.as_ptr();
    let error = http
        .read_field(1, b":protocol", protocol.clone(), FieldIndexing::Never)
        .unwrap_err();
    assert!(matches!(
        error,
        ReadPseudoHeaderError::Unknown { line: 1, name } if name.as_ref() == b":protocol"
    ));

    extended
        .read_field(1, b":protocol", protocol, FieldIndexing::Never)
        .unwrap();
    let field: WithIndexing<Token> = extended.take::<ProtocolField, _>().unwrap();
    assert_eq!(field.value.as_bytes(), b"WebSocket");
    assert_eq!(field.value.to_bytes().as_ptr(), start);
    assert_eq!(field.indexing, FieldIndexing::Never);
}

#[test]
fn invalid_protocol_reports_the_first_non_token_byte_and_allows_retry() {
    for (input, offset, byte) in [
        (b"web socket".as_slice(), 3, b' '),
        (b"WebSocket/Case", 9, b'/'),
        (b"web/1", 3, b'/'),
        (b"/web", 0, b'/'),
        (b"web/", 3, b'/'),
    ] {
        let mut collector = PseudoHeaderCollector::<CombinedFields>::new(PseudoHeaderKind::Request);
        let error = collector
            .read_field(
                3,
                b":protocol",
                Bytes::from_static(input),
                FieldIndexing::Allow,
            )
            .unwrap_err();
        let ReadPseudoHeaderError::InvalidValue {
            line: 3,
            name: b":protocol",
            ref source,
        } = error
        else {
            panic!("expected an invalid protocol value");
        };
        let token = sum::get::<TokenError, _, _>(source.as_sum()).unwrap();
        assert_eq!(
            source.as_sum().as_error().downcast_ref::<TokenError>(),
            Some(token)
        );
        assert_eq!(error.source().unwrap().to_string(), source.to_string());
        assert_eq!(source.to_string(), token.to_string());
        let TokenError::InvalidCharacter { source: character } = token else {
            panic!("expected an invalid token character");
        };
        assert_eq!(
            source
                .source()
                .unwrap()
                .downcast_ref::<InvalidTokenCharacterError>(),
            Some(character)
        );
        assert_eq!(character.index(), offset);
        assert_eq!(character.byte(), byte);
        assert!(collector.get::<ProtocolField, _>().is_none());
        collector
            .read_field(
                4,
                b":protocol",
                Bytes::from_static(b"webtransport"),
                FieldIndexing::Never,
            )
            .unwrap();
        assert_eq!(
            collector
                .get::<ProtocolField, _>()
                .unwrap()
                .value
                .as_bytes(),
            b"webtransport"
        );
    }
}

#[test]
fn late_protocol_keeps_preceding_connect_fields_and_policies() {
    use iku_pseudo_headers::{AuthorityField, MethodField, Path, PathField, SchemeField};
    use iku_semantics::method::Method;
    use iku_uri::{Authority, PathAndQuery, Scheme};

    let mut collector = PseudoHeaderCollector::<CombinedFields>::new(PseudoHeaderKind::Request);
    for (line, (name, text, indexing)) in [
        (":method", "CONNECT", FieldIndexing::NoInsert),
        (":scheme", "HtTpS", FieldIndexing::Allow),
        (":authority", "ExAmPle.org:00443", FieldIndexing::Never),
        (":path", "/Chat?V=1", FieldIndexing::NoInsert),
        (":protocol", "WebSocket", FieldIndexing::Never),
    ]
    .into_iter()
    .enumerate()
    {
        collector
            .read_field(
                line,
                name.as_bytes(),
                Bytes::from_static(text.as_bytes()),
                indexing,
            )
            .unwrap();
    }
    let method = collector.take::<MethodField, _>().unwrap();
    assert_eq!(method.value, Method::CONNECT);
    assert_eq!(method.indexing, FieldIndexing::NoInsert);
    let scheme = collector.take::<SchemeField, _>().unwrap();
    assert_eq!(scheme.value, Scheme::HTTPS);
    assert_eq!(scheme.value.as_bytes(), b"HtTpS");
    let authority = collector.take::<AuthorityField, _>().unwrap();
    assert_eq!(authority.value, Authority::new(b"example.org:443").unwrap());
    assert_eq!(authority.indexing, FieldIndexing::Never);
    let path = collector.take::<PathField, _>().unwrap();
    assert_eq!(
        path.value,
        Path::PathAndQuery(PathAndQuery::from_static("/Chat?V=1").unwrap())
    );
    assert_eq!(path.indexing, FieldIndexing::NoInsert);
    let protocol = collector.take::<ProtocolField, _>().unwrap();
    assert_eq!(protocol.value.as_bytes(), b"WebSocket");
    assert_eq!(protocol.indexing, FieldIndexing::Never);
}
