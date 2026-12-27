use bytes::Bytes;
use core::error::Error;
use iku_pseudo_headers::{
    Part as HttpPart, PseudoHeaderCollector, PseudoHeaderKind, PseudoHeadersPart,
    ReadPseudoHeaderError,
};
use iku_pseudo_headers_extended_connect::{Part, ProtocolField};
use iku_semantics::{
    field::{FieldIndexing, WithIndexing},
    protocol::{Protocol, ProtocolError},
    token::TokenError,
};
use nitori_hetero::{list::Concat, sum};

type HttpFields = <HttpPart as PseudoHeadersPart>::Fields;
type ExtendedFields = <Part as PseudoHeadersPart>::Fields;
type CombinedFields = <HttpFields as Concat<ExtendedFields>>::Output;

#[test]
fn protocol_is_only_known_with_extended_connect_selected() {
    let mut http = PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Request).unwrap();
    let mut extended =
        PseudoHeaderCollector::<CombinedFields>::new(PseudoHeaderKind::Request).unwrap();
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
    let field: WithIndexing<Protocol> = extended.take::<ProtocolField, _>().unwrap();
    assert_eq!(field.value.as_bytes(), b"WebSocket");
    assert_eq!(field.value.to_bytes().as_ptr(), start);
    assert_eq!(field.indexing, FieldIndexing::Never);
}

#[test]
fn protocol_rejections_distinguish_name_from_version_and_allow_retry() {
    for input in [b"web socket".as_slice(), b"web/ "] {
        let mut collector =
            PseudoHeaderCollector::<CombinedFields>::new(PseudoHeaderKind::Request).unwrap();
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
        let protocol = sum::get::<ProtocolError, _, _>(source.as_sum()).unwrap();
        assert_eq!(error.source().unwrap().to_string(), source.to_string());
        assert_eq!(source.to_string(), protocol.to_string());
        let (token, offset) = match (input, protocol) {
            (b"web socket", ProtocolError::Name { source }) => (source, 3),
            (b"web/ ", ProtocolError::Version { source }) => (source, 0),
            _ => panic!("unexpected protocol error for {input:?}: {protocol:?}"),
        };
        assert_eq!(
            source.source().unwrap().downcast_ref::<TokenError>(),
            Some(token)
        );
        let TokenError::InvalidCharacter { source: character } = token else {
            panic!("expected an invalid token character");
        };
        assert_eq!(character.index(), offset);
        assert_eq!(character.byte(), b' ');
        assert!(collector.get::<ProtocolField, _>().is_none());
        collector
            .read_field(
                4,
                b":protocol",
                Bytes::from_static(b"web/1"),
                FieldIndexing::Never,
            )
            .unwrap();
        assert_eq!(
            collector
                .get::<ProtocolField, _>()
                .unwrap()
                .value
                .as_bytes(),
            b"web/1"
        );
    }
}

#[test]
fn late_protocol_keeps_preceding_connect_fields_and_policies() {
    use iku_pseudo_headers::{AuthorityField, MethodField, Path, PathField, SchemeField};
    use iku_semantics::method::Method;
    use iku_uri::{Authority, PathAndQuery, Scheme};

    let mut collector =
        PseudoHeaderCollector::<CombinedFields>::new(PseudoHeaderKind::Request).unwrap();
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
