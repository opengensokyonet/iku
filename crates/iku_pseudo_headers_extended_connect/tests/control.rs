//! Extended CONNECT control data preserves field storage and enforces target URI rules.

use bytes::{Buf, Bytes};
use core::marker::PhantomData;
use iku_pseudo_headers::{
    AuthorityField, MethodField, ParsePseudoHeaderValue, Part as Http, PathField, PseudoHeader,
    PseudoHeaderCollector, PseudoHeaderKind, PseudoHeadersPart, SchemeField, StatusField,
    StorageFor,
};
use iku_pseudo_headers_extended_connect::{ExtendedConnect, Part, ProtocolField};
use iku_semantics::{
    field::{
        FieldIndexing::{Allow, Never, NoInsert},
        FieldLine, FieldName, FieldSection, FieldValue, WithIndexing,
    },
    head::{
        IndexedAsterisk, IndexedConnect, IndexedRequestControl, IndexedStandard, IntoPlain,
        RequestControl,
    },
    host::HostField,
    method::Method,
    target::{DoubleSlashPathError, EmptyPathError, MissingAuthorityError, TargetUriError},
    token::TokenError,
};
use iku_semantics_extended_connect::IndexedExtendedConnect;
use iku_uri::{Authority, PathAndQuery, Scheme};
use nitori_bytes::AsBuf;
use nitori_hetero::{
    list::Concat,
    sum::{Sum, Sum2, Sum4},
};

type Fields =
    <<Http as PseudoHeadersPart>::Fields as Concat<<Part as PseudoHeadersPart>::Fields>>::Output;
type Control = Sum![
    IndexedStandard,
    IndexedConnect,
    IndexedAsterisk,
    IndexedExtendedConnect
];

fn extended(explicit: bool) -> ExtendedConnect {
    let mut fields = PseudoHeaderCollector::<Fields>::new(PseudoHeaderKind::Request);
    for (line, (name, value, indexing)) in [
        (":method", "CONNECT", NoInsert),
        (":scheme", "HtTpS", Allow),
        (":protocol", "WebSocket", Never),
        (":path", "/Chat?A=b", NoInsert),
    ]
    .into_iter()
    .enumerate()
    {
        fields
            .read_field(
                line,
                name.as_bytes(),
                Bytes::from_static(value.as_bytes()),
                indexing,
            )
            .unwrap();
    }
    if explicit {
        fields
            .read_field(4, b":authority", Bytes::from_static(b"Chat.Example"), Allow)
            .unwrap();
    }
    let Sum2::V1(request) = Part::request(fields).unwrap() else {
        panic!("expected extended CONNECT");
    };
    request
}

fn host() -> WithIndexing<Authority> {
    let mut fields: FieldSection = FieldSection::new();
    fields.append(FieldLine {
        name: FieldName::HOST,
        value: FieldValue::from_static("CHAT.example").unwrap(),
        indexing: Never,
    });
    let WithIndexing {
        value: HostField::Authority(value),
        indexing,
    } = HostField::from_indexed_fields(&fields).unwrap().unwrap()
    else {
        panic!("expected a host authority");
    };
    WithIndexing { value, indexing }
}

#[test]
fn control_preserves_the_selected_authority_and_each_independent_policy() {
    for explicit in [true, false] {
        let parsed = extended(explicit);
        let original_path = parsed.path.value.as_bytes().as_ptr();
        let original_protocol = parsed.protocol.value.as_bytes().as_ptr();
        let control = parsed.into_control(Some(host())).unwrap();
        let returned: ExtendedConnect = ExtendedConnect::from(&control);
        assert_eq!(returned.path.value.as_bytes().as_ptr(), original_path);
        assert_eq!(
            returned.protocol.value.as_bytes().as_ptr(),
            original_protocol
        );
        assert_eq!(returned.protocol.value.as_bytes(), b"WebSocket");
        assert_eq!(returned.path.value.as_bytes(), b"/Chat?A=b");
        assert_eq!(returned.scheme.value.as_bytes(), b"HtTpS");
        let authority = returned.authority.unwrap();
        let (expected, policy) = if explicit {
            (b"Chat.Example", Allow)
        } else {
            (b"CHAT.example", Never)
        };
        assert_eq!(authority.value.host_bytes(), expected);
        assert_eq!(authority.indexing, policy);
        assert_eq!(returned.method_indexing, NoInsert);
        assert_eq!(returned.scheme.indexing, Allow);
        assert_eq!(returned.protocol.indexing, Never);
        assert_eq!(returned.path.indexing, NoInsert);

        let sum: Control = Sum4::V3(control);
        let Sum4::V3(mark) = sum.indexing() else {
            panic!("wrong policy alternative");
        };
        assert_eq!(mark.authority, Some(policy));
        assert_eq!(mark.protocol, Never);
        let Sum4::V3(plain) = sum.into_plain() else {
            panic!("wrong plain alternative");
        };
        assert_eq!(plain.method(), &Method::CONNECT);
        assert_eq!(plain.protocol.as_bytes().as_ptr(), original_protocol);
        assert_eq!(plain.protocol.to_bytes(), b"WebSocket".as_slice());
        assert_eq!(
            plain.target().path_and_query.as_bytes().as_ptr(),
            original_path
        );
        assert_eq!(plain.target().authority.unwrap().host_bytes(), expected);
    }
}

#[test]
fn protocol_field_requires_one_token_at_every_split() {
    type Value<D> = <ProtocolField as PseudoHeader>::Value<D>;
    assert_eq!(Value::parse_value(Bytes::new()), Err(TokenError::Empty));
    for input in [b"websocket".as_slice(), b"WebSocket", b"webtransport"] {
        for split in 0..=input.len() {
            let (first, last) = input.split_at(split);
            let value = Value::parse_value(first.chain(last)).unwrap();
            assert_eq!(value.to_bytes(), input);
        }
    }
    let versioned = b"WebSocket/Case";
    for split in 0..=versioned.len() {
        let (first, last) = versioned.split_at(split);
        assert!(matches!(
            Value::parse_value(first.chain(last)),
            Err(TokenError::InvalidCharacter { source })
                if source.byte() == b'/' && source.index() == 9
        ));
    }
}

struct Mixed<'a>(PhantomData<&'a [u8]>);

struct BorrowedMethod<'a>(&'a [u8]);

impl<'a> From<&'a [u8]> for BorrowedMethod<'a> {
    fn from(bytes: &'a [u8]) -> Self {
        Self(bytes)
    }
}

impl AsBuf for BorrowedMethod<'_> {
    type Buf<'a>
        = &'a [u8]
    where
        Self: 'a;

    fn as_buf(&self) -> Self::Buf<'_> {
        self.0
    }
}

impl<'a> StorageFor<MethodField> for Mixed<'a> {
    type Data = BorrowedMethod<'a>;
}

impl StorageFor<SchemeField> for Mixed<'_> {
    type Data = Vec<u8>;
}

impl<'a> StorageFor<AuthorityField> for Mixed<'a> {
    type Data = &'a [u8];
}

impl<'a> StorageFor<PathField> for Mixed<'a> {
    type Data = &'a [u8];
}

impl<'a> StorageFor<ProtocolField> for Mixed<'a> {
    type Data = &'a [u8];
}

impl StorageFor<StatusField> for Mixed<'_> {
    type Data = Vec<u8>;
}

type MixedControl<'a> =
    IndexedExtendedConnect<BorrowedMethod<'a>, Vec<u8>, &'a [u8], &'a [u8], &'a [u8]>;

#[test]
fn extended_control_projects_each_field_storage_and_retains_borrows() {
    fn assert_equal<T: Eq + core::fmt::Debug>(left: &T, right: &T) {
        assert_eq!(left, right);
    }

    let method = *b"CONNECT";
    let scheme = *b"HtTpS";
    let path = *b"/Chat?A=b";
    let protocol = *b"webtransport";
    let host = *b"Chat.Example";
    let mut fields = PseudoHeaderCollector::<Fields, Mixed<'_>>::new(PseudoHeaderKind::Request);
    for (line, (name, value, indexing)) in [
        (b":method".as_slice(), method.as_slice(), Never),
        (b":scheme".as_slice(), scheme.as_slice(), NoInsert),
        (b":path".as_slice(), path.as_slice(), Allow),
        (b":protocol".as_slice(), protocol.as_slice(), NoInsert),
    ]
    .into_iter()
    .enumerate()
    {
        fields.read_field(line, name, value, indexing).unwrap();
    }
    let Sum2::V1(parsed) = Part::request(fields).unwrap() else {
        panic!("expected extended CONNECT");
    };
    let mut control: MixedControl<'_> = parsed
        .into_control(Some(WithIndexing {
            value: Authority::from_data(host.as_slice()).unwrap(),
            indexing: Never,
        }))
        .unwrap();
    assert_eq!(control.method(), &Method::CONNECT);
    *control.indexing_mut().path_and_query = Never;
    let target = control.target();
    assert_eq!(target.scheme.value.as_bytes(), scheme.as_slice());
    assert_eq!(
        target.authority.unwrap().value.host_bytes().as_ptr(),
        host.as_ptr()
    );
    assert_eq!(
        target.path_and_query.value.as_bytes().as_ptr(),
        path.as_ptr()
    );
    assert_eq!(
        control.protocol.value.as_bytes().as_ptr(),
        protocol.as_ptr()
    );

    let returned: ExtendedConnect<Mixed<'_>> = ExtendedConnect::from(&control);
    let mut different: ExtendedConnect<Mixed<'_>> = ExtendedConnect::from(&control);
    assert_equal(&returned, &different);
    different.path.indexing = Allow;
    assert_ne!(returned, different);

    let debug = format!("{returned:?}");
    assert!(debug.starts_with("ExtendedConnect"));
    for field in [
        "method_indexing:",
        "protocol:",
        "scheme:",
        "authority:",
        "path:",
    ] {
        assert!(debug.contains(field), "{debug}");
    }

    assert_eq!(returned.method_indexing, Never);
    assert_eq!(returned.scheme.indexing, NoInsert);
    assert_eq!(returned.authority.unwrap().indexing, Never);
    assert_eq!(returned.path.indexing, Never);
    assert_eq!(returned.protocol.indexing, NoInsert);
    assert_eq!(
        returned.protocol.value.to_bytes(),
        b"webtransport".as_slice()
    );
    assert_eq!(
        returned.protocol.value.as_bytes().as_ptr(),
        protocol.as_ptr()
    );

    let plain = control.into_plain();
    assert_eq!(plain.method(), &Method::CONNECT);
    assert_eq!(
        plain.target().path_and_query.as_bytes().as_ptr(),
        path.as_ptr()
    );
    assert_eq!(plain.protocol.into_bytes().as_ptr(), protocol.as_ptr());
}

#[test]
fn https_requires_an_authority_when_constructing_the_semantic_target() {
    assert_eq!(
        extended(false).into_control(None),
        Err(TargetUriError::MissingAuthority {
            source: MissingAuthorityError,
        })
    );
    assert!(extended(true).into_control(None).is_ok());
}

#[test]
fn https_requires_a_path_when_constructing_the_semantic_target() {
    let mut request = extended(true);
    request.path.value = PathAndQuery::EMPTY;
    assert_eq!(
        request.into_control(None),
        Err(TargetUriError::EmptyPath {
            source: EmptyPathError,
        })
    );
    let mut request = extended(true);
    request.path.value = PathAndQuery::EMPTY;
    request.scheme.value = Scheme::from_static("coap").unwrap();
    let control = request.into_control(None).unwrap();
    assert!(control.target().path_and_query.value.is_empty());
}

#[test]
fn double_slash_path_without_authority_is_rejected_when_constructing_the_semantic_target() {
    let make = || {
        let mut request = extended(false);
        request.scheme.value = Scheme::from_static("coap").unwrap();
        request.path.value = PathAndQuery::from_static("//a").unwrap();
        request
    };
    assert_eq!(
        make().into_control(None),
        Err(TargetUriError::DoubleSlashPath {
            source: DoubleSlashPathError,
        })
    );
    assert!(make().into_control(Some(host())).is_ok());
}

#[test]
fn extension_contributes_no_response_form() {
    let mut fields = PseudoHeaderCollector::<Fields>::new(PseudoHeaderKind::Response);
    fields
        .read_field(0, b":status", Bytes::from_static(b"200"), Never)
        .unwrap();
    let status = Http::response(fields).unwrap();
    assert_eq!(status.indexing, Never);
    assert_eq!(status.value.get(), 200);
}
