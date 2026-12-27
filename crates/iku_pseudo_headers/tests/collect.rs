use bytes::{Buf, BufMut, Bytes};
use core::{error::Error, marker::PhantomData};
use iku_pseudo_headers::{
    AuthorityField, MethodField, ParsePseudoHeaderValue, Part, Path, PathField, PseudoHeader,
    PseudoHeaderCollector, PseudoHeaderKind, PseudoHeaderValueError, PseudoHeadersPart,
    ReadPseudoHeaderError, ReadPseudoHeaderList, SchemeField, StatusField, StorageFor, Uniform,
};
use iku_semantics::{
    field::{FieldIndexing, WithIndexing},
    method::{Method, MethodError},
    status::{ParseStatusCodeError, StatusCode, StatusCodeOutOfRangeError},
    token::TokenError,
};
use iku_uri::{AuthorityError, InvalidPortCharacterError, PathAndQueryError, Scheme, SchemeError};
use nitori_bytes::AsBuf;
use nitori_hetero::{list::List, sum};

type HttpFields = <Part as PseudoHeadersPart>::Fields;

#[test]
fn request_slots_preserve_spelling_and_indexing() {
    let mut collector =
        PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Request).unwrap();
    assert!(collector.get::<PathField, _>().is_none());
    collector
        .read_field(
            0,
            b":method",
            Bytes::from_static(b"OPTIONS"),
            FieldIndexing::Allow,
        )
        .unwrap();
    collector
        .read_field(
            1,
            b":scheme",
            Bytes::from_static(b"HtTp"),
            FieldIndexing::NoInsert,
        )
        .unwrap();
    collector
        .read_field(2, b":path", Bytes::from_static(b"*"), FieldIndexing::Never)
        .unwrap();

    assert_eq!(
        collector.get::<MethodField, _>().unwrap().value,
        Method::OPTIONS
    );
    let scheme = collector.get::<SchemeField, _>().unwrap();
    assert_eq!(scheme.value.as_bytes(), b"HtTp");
    assert_eq!(scheme.value, Scheme::HTTP);
    assert_eq!(scheme.indexing, FieldIndexing::NoInsert);
    assert_eq!(
        collector.take::<PathField, _>(),
        Some(WithIndexing {
            value: Path::Asterisk,
            indexing: FieldIndexing::Never
        })
    );
    assert!(collector.get::<PathField, _>().is_none());
    assert!(collector.take::<PathField, _>().is_none());
}

#[test]
fn rejects_wrong_direction_and_duplicate_without_replacing_a_value() {
    let mut collector =
        PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Response).unwrap();
    let wrong_kind = collector
        .read_field(4, b":method", Bytes::new(), FieldIndexing::Never)
        .unwrap_err();
    assert!(matches!(
        wrong_kind,
        ReadPseudoHeaderError::WrongKind {
            line: 4,
            name: b":method",
            kind: PseudoHeaderKind::Request,
            expected: PseudoHeaderKind::Response,
        }
    ));

    collector
        .read_field(
            5,
            b":status",
            Bytes::from_static(b"200"),
            FieldIndexing::NoInsert,
        )
        .unwrap();
    let duplicate = collector
        .read_field(6, b":status", Bytes::new(), FieldIndexing::Allow)
        .unwrap_err();
    assert!(matches!(
        duplicate,
        ReadPseudoHeaderError::Duplicate {
            line: 6,
            name: b":status"
        }
    ));
    let status = collector.take::<StatusField, _>().unwrap();
    assert_eq!(status.value.get(), 200);
    assert_eq!(status.indexing, FieldIndexing::NoInsert);
    assert!(collector.take::<StatusField, _>().is_none());
    let repeated = collector.read_field(
        7,
        b":status",
        Bytes::from_static(b"201"),
        FieldIndexing::Allow,
    );
    assert!(matches!(
        repeated,
        Err(ReadPseudoHeaderError::Duplicate { line: 7, .. })
    ));
}

type HttpValueError = PseudoHeaderValueError<
    <HttpFields as ReadPseudoHeaderList<Uniform<Bytes>, Bytes>>::ValueErrors,
>;

fn reject(
    fields: &mut PseudoHeaderCollector<HttpFields>,
    name: &[u8],
    input: &'static [u8],
) -> HttpValueError {
    let error = fields
        .read_field(7, name, Bytes::from_static(input), FieldIndexing::Allow)
        .unwrap_err();
    assert_eq!(error.line(), 7);
    assert!(error.source().unwrap().is::<HttpValueError>());
    let ReadPseudoHeaderError::InvalidValue {
        line: 7,
        name: actual,
        source,
    } = error
    else {
        panic!("expected an invalid value at line 7");
    };
    assert_eq!(actual, name);
    source
}

#[test]
fn status_rejections_distinguish_syntax_from_range_and_allow_retry() {
    for input in [b"20".as_slice(), b"600"] {
        let mut fields =
            PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Response).unwrap();
        let error = reject(&mut fields, b":status", input);
        let status = sum::get::<ParseStatusCodeError, _, _>(error.as_sum()).unwrap();
        assert_eq!(error.to_string(), status.to_string());
        match (input, status) {
            (b"20", ParseStatusCodeError::NotThreeDigits) => assert!(error.source().is_none()),
            (b"600", ParseStatusCodeError::OutOfRange { source }) => {
                assert_eq!(source.code(), 600);
                assert_eq!(
                    error
                        .source()
                        .unwrap()
                        .downcast_ref::<StatusCodeOutOfRangeError>(),
                    Some(source)
                );
            }
            _ => panic!("unexpected status error for {input:?}: {status:?}"),
        }
        assert!(fields.get::<StatusField, _>().is_none());
        fields
            .read_field(
                8,
                b":status",
                Bytes::from_static(b"204"),
                FieldIndexing::Never,
            )
            .unwrap();
        assert_eq!(fields.get::<StatusField, _>().unwrap().value.get(), 204);
    }
}

#[test]
fn method_rejections_preserve_the_token_error_and_allow_retry() {
    for input in [b"".as_slice(), b"bad method"] {
        let mut fields =
            PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Request).unwrap();
        let error = reject(&mut fields, b":method", input);
        let method = sum::get::<MethodError, _, _>(error.as_sum()).unwrap();
        assert!(sum::get::<SchemeError, _, _>(error.as_sum()).is_none());
        assert_eq!(error.to_string(), method.to_string());
        let token = error
            .source()
            .unwrap()
            .downcast_ref::<TokenError>()
            .unwrap();
        assert_eq!(*token, method.token_error());
        match (input, token) {
            (b"", TokenError::Empty) => assert!(token.source().is_none()),
            (b"bad method", TokenError::InvalidCharacter { source }) => {
                assert_eq!(source.index(), 3);
                assert_eq!(source.byte(), b' ');
            }
            _ => panic!("unexpected method error for {input:?}: {token:?}"),
        }
        assert!(fields.get::<MethodField, _>().is_none());
        fields
            .read_field(
                8,
                b":method",
                Bytes::from_static(b"GET"),
                FieldIndexing::Never,
            )
            .unwrap();
        assert_eq!(fields.get::<MethodField, _>().unwrap().value, Method::GET);
    }
}

#[test]
fn authority_rejections_distinguish_port_errors_and_allow_retry() {
    for input in [b"a:x".as_slice(), b"a:65536"] {
        let mut fields =
            PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Request).unwrap();
        let error = reject(&mut fields, b":authority", input);
        let authority = sum::get::<AuthorityError, _, _>(error.as_sum()).unwrap();
        assert_eq!(error.to_string(), authority.to_string());
        match (input, authority) {
            (b"a:x", AuthorityError::InvalidPortCharacter { source }) => {
                assert_eq!(source.index(), 2);
                assert_eq!(source.byte(), b'x');
                assert_eq!(
                    error
                        .source()
                        .unwrap()
                        .downcast_ref::<InvalidPortCharacterError>(),
                    Some(source)
                );
            }
            (b"a:65536", AuthorityError::PortOutOfRange { source }) => {
                assert_eq!(source.index(), 2);
                // PortOutOfRange delegates directly to its leaf error.
                assert_eq!(error.to_string(), source.to_string());
                assert!(error.source().is_none());
            }
            _ => panic!("unexpected authority error for {input:?}: {authority:?}"),
        }
        assert!(fields.get::<AuthorityField, _>().is_none());
        fields
            .read_field(
                8,
                b":authority",
                Bytes::from_static(b"a:80"),
                FieldIndexing::Never,
            )
            .unwrap();
        assert_eq!(
            fields.get::<AuthorityField, _>().unwrap().value.port(),
            Some(80)
        );
    }
}

#[test]
fn invalid_path_leaves_its_slot_empty() {
    let mut fields = PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Request).unwrap();
    let error = reject(&mut fields, b":path", b"not/a/path");
    assert_eq!(
        sum::get::<PathAndQueryError, _, _>(error.as_sum()),
        Some(&PathAndQueryError::NotAbsolute)
    );
    assert!(fields.get::<PathField, _>().is_none());
}

struct Mixed<'a>(PhantomData<&'a [u8]>);

impl<'a> StorageFor<MethodField> for Mixed<'a> {
    type Data = &'a [u8];
}

impl StorageFor<SchemeField> for Mixed<'_> {
    type Data = Vec<u8>;
}

#[test]
fn selects_borrowed_and_owned_storage_by_marker() {
    let input = b"mIxEd".to_vec();
    let mut collector = PseudoHeaderCollector::<List![MethodField, SchemeField], Mixed<'_>>::new(
        PseudoHeaderKind::Request,
    )
    .unwrap();
    collector
        .read_field(0, b":method", input.as_slice(), FieldIndexing::NoInsert)
        .unwrap();
    collector
        .read_field(1, b":scheme", b"HtTpS".as_slice(), FieldIndexing::Never)
        .unwrap();

    let method: WithIndexing<Method<&[u8]>> = collector.take::<MethodField, _>().unwrap();
    assert_eq!(method.value.as_bytes(), b"mIxEd");
    assert_eq!(method.value.as_bytes().as_ptr(), input.as_ptr());
    assert_eq!(method.indexing, FieldIndexing::NoInsert);

    let scheme: WithIndexing<Scheme<Vec<u8>>> = collector.take::<SchemeField, _>().unwrap();
    assert_eq!(scheme.value.into_bytes(), b"HtTpS");
    assert_eq!(scheme.indexing, FieldIndexing::Never);
}

struct First;
struct Repeated;
struct Other;

impl PseudoHeader for First {
    const NAME: &'static [u8] = b":test";
    const KIND: PseudoHeaderKind = PseudoHeaderKind::Request;
    type Value<D: AsBuf> = ();
}

impl PseudoHeader for Repeated {
    const NAME: &'static [u8] = b":test";
    const KIND: PseudoHeaderKind = PseudoHeaderKind::Response;
    type Value<D: AsBuf> = ();
}

impl PseudoHeader for Other {
    const NAME: &'static [u8] = b":other";
    const KIND: PseudoHeaderKind = PseudoHeaderKind::Request;
    type Value<D: AsBuf> = ();
}

#[test]
fn duplicate_composed_names_are_rejected_without_parsing_bounds() {
    use nitori_hetero::list::Concat;

    type Tail = List![
        MethodField,
        SchemeField,
        AuthorityField,
        PathField,
        StatusField,
        Other,
        Repeated
    ];
    type Fields = <List![First] as Concat<Tail>>::Output;
    let error = PseudoHeaderCollector::<Fields>::new(PseudoHeaderKind::Request)
        .err()
        .unwrap();
    assert_eq!(error.name, b":test");

    let one = PseudoHeaderCollector::<List![First]>::new(PseudoHeaderKind::Request).unwrap();
    assert!(one.get::<First, _>().is_none());
}

#[test]
fn path_accepts_only_an_isolated_asterisk_or_a_checked_path() {
    for text in ["*", "", "/aB?X=%2f"] {
        let input = Bytes::from(text.to_owned());
        let value = Path::parse_value(input.clone()).unwrap();
        let mut output = Vec::new();
        output.put(value.encoded());
        assert_eq!(value.encoded_len(), output.len());
        assert_eq!(&output[..], text.as_bytes());
        assert_eq!(value.to_bytes(), output);
        if text.starts_with('/') {
            assert_eq!(value.to_bytes().as_ptr(), input.as_ptr());
        }
    }
    for text in ["**", "*?query", "?query", "/bad%"] {
        assert_eq!(
            Path::parse_value(text.as_bytes()),
            Path::new(text.as_bytes())
        );
        assert!(Path::parse_value(text.as_bytes()).is_err());
    }
}

#[test]
fn status_parses_exactly_three_digits_across_any_split() {
    for text in [
        "", "10", "099", "100", "204", "599", "600", "2000", "200 ", "9+4",
    ] {
        let bytes = text.as_bytes();
        for split in 0..=bytes.len() {
            let input = bytes[..split].chain(&bytes[split..]);
            assert_eq!(StatusCode::parse_value(input), StatusCode::parse(bytes));
        }
    }
}

#[test]
fn custom_parser_can_reject_then_keep_the_next_value_in_place() {
    use iku_semantics::token::Token;

    struct TagField;
    struct Tag<D: AsBuf>(Token<D>);

    impl PseudoHeader for TagField {
        const NAME: &'static [u8] = b":tag";
        const KIND: PseudoHeaderKind = PseudoHeaderKind::Request;
        type Value<D: AsBuf> = Tag<D>;
    }

    impl<D: AsBuf> ParsePseudoHeaderValue<D> for Tag<D> {
        type Error = TokenError;

        fn parse_value(data: D) -> Result<Self, Self::Error> {
            Token::new(data).map(Self)
        }
    }

    let mut fields =
        PseudoHeaderCollector::<List![TagField]>::new(PseudoHeaderKind::Request).unwrap();
    let error = fields
        .read_field(0, b":tag", Bytes::new(), FieldIndexing::Allow)
        .unwrap_err();
    let ReadPseudoHeaderError::InvalidValue {
        line: 0,
        name: b":tag",
        source,
    } = error
    else {
        panic!("expected a tag syntax error");
    };
    assert!(matches!(
        source.into_sum(),
        sum::Sum1::V0(TokenError::Empty)
    ));
    let data = Bytes::from(b"token".to_vec());
    let start = data.as_ptr();
    fields
        .read_field(1, b":tag", data, FieldIndexing::Never)
        .unwrap();
    let tag = fields.take::<TagField, _>().unwrap();
    assert_eq!(tag.value.0.as_bytes().as_ptr(), start);
    assert_eq!(tag.indexing, FieldIndexing::Never);
}

struct ExtraMethod;
struct AnotherMethod;
struct LastMethod;

macro_rules! method_field {
    ($marker:ident, $name:literal) => {
        impl PseudoHeader for $marker {
            const NAME: &'static [u8] = $name;
            const KIND: PseudoHeaderKind = PseudoHeaderKind::Request;
            type Value<D: AsBuf> = Method<D>;
        }
    };
}

method_field!(ExtraMethod, b":extra");
method_field!(AnotherMethod, b":another");
method_field!(LastMethod, b":last");

#[test]
fn markers_with_the_same_value_type_keep_distinct_slots_and_error_positions() {
    type Fields = List![
        MethodField,
        SchemeField,
        AuthorityField,
        PathField,
        StatusField,
        ExtraMethod,
        AnotherMethod,
        LastMethod
    ];
    let mut fields = PseudoHeaderCollector::<Fields>::new(PseudoHeaderKind::Request).unwrap();
    let error = fields
        .read_field(0, b":last", Bytes::new(), FieldIndexing::Allow)
        .unwrap_err();
    let ReadPseudoHeaderError::InvalidValue {
        line: 0,
        name: b":last",
        source,
    } = error
    else {
        panic!("expected the error in the final slot");
    };
    assert!(matches!(
        source.into_sum(),
        sum::Sum1::Next(sum::Sum7::V6(_))
    ));
    assert!(fields.take::<LastMethod, _>().is_none());
    fields
        .read_field(
            1,
            b":last",
            Bytes::from_static(b"GET"),
            FieldIndexing::Never,
        )
        .unwrap();
    fields
        .read_field(
            2,
            b":method",
            Bytes::from_static(b"POST"),
            FieldIndexing::Allow,
        )
        .unwrap();
    assert_eq!(fields.get::<LastMethod, _>().unwrap().value, Method::GET);
    assert_eq!(fields.get::<MethodField, _>().unwrap().value, Method::POST);
    assert!(fields.get::<AnotherMethod, _>().is_none());
}

#[test]
fn rejects_unknown_pseudo_header_names() {
    // RFC 9113 §8.3, RFC 9114 §4.3: undefined pseudo-headers make the message malformed.
    let mut request = PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Request).unwrap();
    request
        .read_field(
            0,
            b":method",
            Bytes::from_static(b"GET"),
            FieldIndexing::Allow,
        )
        .unwrap();
    for (line, name) in [
        (1, b":unknown".as_slice()),
        (2, b":protocol"),
        (3, b"host"),
        (4, b""),
    ] {
        let error = request
            .read_field(
                line,
                name,
                Bytes::from_static(b"value"),
                FieldIndexing::Never,
            )
            .unwrap_err();
        assert_eq!(error.line(), line);
        assert!(matches!(
            error,
            ReadPseudoHeaderError::Unknown {
                line: reported_line,
                name: reported_name,
            } if reported_line == line && reported_name.as_ref() == name
        ));
    }
    assert_eq!(request.get::<MethodField, _>().unwrap().value, Method::GET);

    let mut response =
        PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Response).unwrap();
    let error = response
        .read_field(
            0,
            b":unknown",
            Bytes::from_static(b"200"),
            FieldIndexing::Allow,
        )
        .unwrap_err();
    assert_eq!(error.line(), 0);
    assert!(matches!(
        error,
        ReadPseudoHeaderError::Unknown {
            line: 0,
            name,
        } if name.as_ref() == b":unknown"
    ));
}

#[test]
fn rejects_uppercase_pseudo_header_names() {
    // RFC 9113 §8.2.1, §8.3; RFC 9114 §4.2, §4.3: pseudo-header names must be lowercase.
    let mut request = PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Request).unwrap();
    for (line, (name, value)) in [
        (b":METHOD".as_slice(), b"GET".as_slice()),
        (b":Scheme", b"https"),
        (b":Authority", b"example.com"),
        (b":Path", b"/"),
    ]
    .into_iter()
    .enumerate()
    {
        let error = request
            .read_field(line, name, Bytes::from_static(value), FieldIndexing::Allow)
            .unwrap_err();
        assert_eq!(error.line(), line);
        assert!(matches!(
            error,
            ReadPseudoHeaderError::Unknown {
                line: reported_line,
                name: reported_name,
            } if reported_line == line && reported_name.as_ref() == name
        ));
    }
    // Rejected uppercase names do not occupy or mark the lowercase slots.
    request
        .read_field(
            4,
            b":method",
            Bytes::from_static(b"GET"),
            FieldIndexing::Allow,
        )
        .unwrap();
    assert_eq!(request.get::<MethodField, _>().unwrap().value, Method::GET);

    let mut response =
        PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Response).unwrap();
    for (line, name) in [(0, b":STATUS".as_slice()), (1, b":Status")] {
        let error = response
            .read_field(line, name, Bytes::from_static(b"200"), FieldIndexing::Allow)
            .unwrap_err();
        assert!(matches!(
            error,
            ReadPseudoHeaderError::Unknown {
                line: reported_line,
                name: reported_name,
            } if reported_line == line && reported_name.as_ref() == name
        ));
    }
    response
        .read_field(
            2,
            b":status",
            Bytes::from_static(b"200"),
            FieldIndexing::Allow,
        )
        .unwrap();
    assert_eq!(response.get::<StatusField, _>().unwrap().value.get(), 200);
}

#[test]
fn rejects_status_in_requests_and_other_request_pseudo_headers_in_responses() {
    // RFC 9113 §8.3, RFC 9114 §4.3: response pseudo-headers are forbidden in
    // requests, and request pseudo-headers are forbidden in responses.
    let mut request = PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Request).unwrap();
    let error = request
        .read_field(
            2,
            b":status",
            Bytes::from_static(b"200"),
            FieldIndexing::Allow,
        )
        .unwrap_err();
    assert_eq!(error.line(), 2);
    assert!(matches!(
        error,
        ReadPseudoHeaderError::WrongKind {
            line: 2,
            name: b":status",
            kind: PseudoHeaderKind::Response,
            expected: PseudoHeaderKind::Request,
        }
    ));
    assert!(request.get::<StatusField, _>().is_none());

    let mut response =
        PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Response).unwrap();
    for (line, (name, value)) in [
        (b":scheme".as_slice(), b"https".as_slice()),
        (b":authority", b"example.com"),
        (b":path", b"/"),
    ]
    .into_iter()
    .enumerate()
    {
        let error = response
            .read_field(line, name, Bytes::from_static(value), FieldIndexing::Allow)
            .unwrap_err();
        assert_eq!(error.line(), line);
        assert!(matches!(
            error,
            ReadPseudoHeaderError::WrongKind {
                line: reported_line,
                name: reported_name,
                kind: PseudoHeaderKind::Request,
                expected: PseudoHeaderKind::Response,
            } if reported_line == line && reported_name == name
        ));
    }
}
