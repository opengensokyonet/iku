//! Storage selected by each pseudo-header survives construction of a whole head.

use core::{marker::PhantomData, ptr};
use iku_pseudo_headers::{
    AuthorityField, MethodField, Part, PathField, PseudoHeaderCollector, PseudoHeaderKind,
    PseudoHeadersPart, RequestPseudoHeaders, SchemeField, StatusField, StorageFor,
};
use iku_semantics::{
    field::{
        FieldIndexing,
        FieldIndexing::{Allow, Never, NoInsert},
        FieldLine, FieldLineWithoutIndexing, WithIndexing,
    },
    head::{
        HeadTypes, HttpRequestControl, IndexedHeadTypes, IndexedHttpRequestControl,
        IndexedRequestControl, IntoPlain, RequestControl, RequestHead,
    },
    method::Method,
    status::StatusCode,
};
use iku_uri::Authority;
use nitori_hetero::sum::Sum3;

struct Mixed<'a>(PhantomData<&'a [u8]>);

impl<'a> StorageFor<MethodField> for Mixed<'a> {
    type Data = &'a [u8];
}
impl StorageFor<SchemeField> for Mixed<'_> {
    type Data = Vec<u8>;
}
impl<'a> StorageFor<AuthorityField> for Mixed<'a> {
    type Data = &'a [u8];
}
impl StorageFor<PathField> for Mixed<'_> {
    type Data = Vec<u8>;
}
impl<'a> StorageFor<StatusField> for Mixed<'a> {
    type Data = &'a [u8];
}

struct Plain<'a>(PhantomData<&'a [u8]>);

impl<'a> HeadTypes for Mixed<'a> {
    type RequestControl = IndexedHttpRequestControl<&'a [u8], Vec<u8>, &'a [u8], Vec<u8>>;
    type ResponseControl = WithIndexing<StatusCode>;
    type FieldLine = FieldLine;
}

impl<'a> HeadTypes for Plain<'a> {
    type RequestControl = HttpRequestControl<&'a [u8], Vec<u8>, &'a [u8], Vec<u8>>;
    type ResponseControl = StatusCode;
    type FieldLine = FieldLineWithoutIndexing;
}

impl<'a> IndexedHeadTypes for Mixed<'a> {
    type Plain = Plain<'a>;
}

type Collector<'a> = PseudoHeaderCollector<<Part as PseudoHeadersPart>::Fields, Mixed<'a>>;

#[test]
fn mixed_storage_requests_compare_and_format_by_their_fields() {
    fn request<'a>(
        method: &'a [u8],
        authority: &'a [u8],
        path: Option<&'a [u8]>,
        method_indexing: FieldIndexing,
    ) -> RequestPseudoHeaders<Mixed<'a>> {
        let mut fields = Collector::new(PseudoHeaderKind::Request).unwrap();
        fields
            .read_field(0, b":method", method, method_indexing)
            .unwrap();
        fields
            .read_field(1, b":authority", authority, Never)
            .unwrap();
        if let Some(path) = path {
            fields
                .read_field(2, b":scheme", b"HtTpS".as_slice(), Allow)
                .unwrap();
            fields.read_field(3, b":path", path, Allow).unwrap();
        }
        Part::request(fields).unwrap()
    }

    fn assert_equal<T: Eq + core::fmt::Debug>(left: &T, right: &T) {
        assert_eq!(left, right);
    }

    let host = *b"Example.org:443";
    let equivalent_host = *b"example.org:443";
    let [standard, connect, asterisk] = [
        ("Standard", b"GET".as_slice(), Some(b"/items".as_slice())),
        ("Connect", b"CONNECT".as_slice(), None),
        ("Asterisk", b"OPTIONS".as_slice(), Some(b"*".as_slice())),
    ]
    .map(|(variant, method, path)| {
        let parsed = request(method, &host, path, NoInsert);
        assert_equal(&parsed, &request(method, &equivalent_host, path, NoInsert));
        assert_ne!(parsed, request(method, &host, path, Never));
        let debug = format!("{parsed:?}");
        assert!(debug.starts_with(variant));
        assert!(debug.contains("authority:"));
        parsed
    });

    assert_ne!(standard, connect);
    assert_ne!(standard, asterisk);
    assert_ne!(connect, asterisk);
}

#[test]
fn borrowed_and_owned_values_survive_the_whole_head_conversion() {
    let method = String::from("Patch");
    let host = String::from("Host.example:443");
    let mut fields = Collector::new(PseudoHeaderKind::Request).unwrap();
    fields
        .read_field(0, b":method", method.as_bytes(), Never)
        .unwrap();
    fields
        .read_field(1, b":scheme", b"HtTpS".as_slice(), NoInsert)
        .unwrap();
    fields
        .read_field(2, b":path", b"/items?q".as_slice(), Allow)
        .unwrap();
    let scheme = fields
        .get::<SchemeField, _>()
        .unwrap()
        .value
        .as_bytes()
        .as_ptr();
    let pseudo = Part::request(fields).unwrap();
    let RequestPseudoHeaders::Standard { path, .. } = &pseudo else {
        panic!()
    };
    let path = path.value.as_bytes().as_ptr();
    let fallback = WithIndexing {
        value: Authority::from_data(host.as_bytes()).unwrap(),
        indexing: Never,
    };
    let mut head = RequestHead::<Mixed<'_>> {
        control: pseudo.into_control(Some(fallback)).unwrap(),
        fields: Default::default(),
    };
    let Sum3::V0(policies) = head.indexing_mut() else {
        panic!()
    };
    assert_eq!(*policies.method, Never);
    assert_eq!(*policies.scheme, NoInsert);
    assert_eq!(policies.authority.as_deref(), Some(&Never));
    *policies.path_and_query = NoInsert;

    let round_trip = RequestPseudoHeaders::<Mixed<'_>>::from(&head.control);
    let RequestPseudoHeaders::Standard {
        path: marked_path, ..
    } = round_trip
    else {
        panic!()
    };
    assert_eq!(marked_path.indexing, NoInsert);

    let plain = head.try_into_plain().unwrap();
    assert!(ptr::eq(plain.method().as_bytes(), method.as_bytes()));
    let Sum3::V0(target) = plain.target() else {
        panic!()
    };
    assert_eq!(target.scheme.as_bytes().as_ptr(), scheme);
    assert_eq!(target.scheme.as_bytes(), b"HtTpS");
    assert_eq!(
        target.authority.unwrap().host_bytes().as_ptr(),
        host.as_ptr()
    );
    assert_eq!(target.path_and_query.as_bytes().as_ptr(), path);
}

#[test]
fn fixed_methods_share_the_method_type_of_the_whole_sum() {
    let host = String::from("example.org:443");
    for connect in [true, false] {
        let mut fields = Collector::new(PseudoHeaderKind::Request).unwrap();
        let method = if connect { "CONNECT" } else { "OPTIONS" };
        fields
            .read_field(0, b":method", method.as_bytes(), NoInsert)
            .unwrap();
        fields
            .read_field(1, b":authority", host.as_bytes(), Never)
            .unwrap();
        if !connect {
            fields
                .read_field(2, b":scheme", b"https".as_slice(), Allow)
                .unwrap();
            fields
                .read_field(3, b":path", b"*".as_slice(), Never)
                .unwrap();
        }
        let control = Part::request(fields).unwrap().into_control(None).unwrap();
        let fixed: &Method<&[u8]> = control.method();
        assert_eq!(fixed.as_bytes(), method.as_bytes());
        let again = RequestPseudoHeaders::<Mixed<'_>>::from(&control);
        let plain = again.into_control(None).unwrap().into_plain();
        assert_eq!(plain.method(), fixed);
        let authority = match plain.target() {
            Sum3::V1(a) if connect => a,
            Sum3::V2(t) if !connect => t.authority.unwrap(),
            _ => panic!(),
        };
        assert_eq!(authority.host_bytes().as_ptr(), host.as_ptr());
    }
}
