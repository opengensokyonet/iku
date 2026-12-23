use bytes::Bytes;
use core::marker::PhantomData;
use iku_pseudo_headers::{
    AuthorityField, MethodField, Part, Path, PathField, PseudoHeader, PseudoHeaderCollector,
    PseudoHeaderKind, PseudoHeadersPart, ReadPseudoHeaderError, SchemeField, StatusField,
    StorageFor,
};
use iku_semantics::{
    field::{FieldIndexing, WithIndexing},
    method::{Method, MethodError},
    status::ParseStatusCodeError,
};
use iku_uri::{PathAndQueryError, Scheme, SchemeError};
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

#[test]
fn retains_field_decoder_errors_and_leaves_failed_slots_empty() {
    let mut request = PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Request).unwrap();
    let bad_method = request
        .read_field(
            7,
            b":method",
            Bytes::from_static(b"bad method"),
            FieldIndexing::Allow,
        )
        .unwrap_err();
    assert_eq!(bad_method.line(), 7);
    let ReadPseudoHeaderError::InvalidValue {
        name: b":method",
        source,
        ..
    } = bad_method
    else {
        panic!("expected an invalid method value");
    };
    assert!(sum::get::<MethodError, _, _>(source.as_sum()).is_some());
    assert!(sum::get::<SchemeError, _, _>(source.as_sum()).is_none());
    assert!(request.get::<MethodField, _>().is_none());

    let bad_path = request
        .read_field(
            8,
            b":path",
            Bytes::from_static(b"not/a/path"),
            FieldIndexing::Allow,
        )
        .unwrap_err();
    let ReadPseudoHeaderError::InvalidValue {
        name: b":path",
        source,
        ..
    } = bad_path
    else {
        panic!("expected an invalid path value");
    };
    assert!(sum::get::<PathAndQueryError, _, _>(source.as_sum()).is_some());

    let mut response =
        PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Response).unwrap();
    let bad_status = response
        .read_field(
            9,
            b":status",
            Bytes::from_static(b"20"),
            FieldIndexing::Allow,
        )
        .unwrap_err();
    let ReadPseudoHeaderError::InvalidValue {
        name: b":status",
        source,
        ..
    } = bad_status
    else {
        panic!("expected an invalid status value");
    };
    assert!(matches!(
        sum::get::<ParseStatusCodeError, _, _>(source.as_sum()),
        Some(ParseStatusCodeError::NotThreeDigits)
    ));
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
fn duplicate_composed_names_are_rejected_without_decoding_bounds() {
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
fn path_codec_only_accepts_an_isolated_asterisk_or_a_checked_path() {
    use bytes::BytesMut;
    use nitori_codec::host::{DecodeHostExt, EncodeHostExt};
    use nitori_io::KnownLen;

    for text in ["*", "", "/aB?X=%2f"] {
        let mut input = text.as_bytes();
        let value = input.sync_decode_unpin::<Path<&[u8]>>().unwrap();
        assert!(input.is_empty());
        let mut output = BytesMut::new();
        output.sync_encode_unpin(&value).unwrap();
        assert_eq!(value.known_len(), output.len());
        assert_eq!(&output[..], text.as_bytes());
    }
    for text in ["**", "*?query", "?query", "/bad%"] {
        let mut input = text.as_bytes();
        assert!(input.sync_decode_unpin::<Path<&[u8]>>().is_err());
        assert!(input.is_empty());
    }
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
