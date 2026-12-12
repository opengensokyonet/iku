use bytes::Bytes;
use iku_pseudo_headers::{
    Part as Http, PseudoHeaderCollector, PseudoHeaderKind, PseudoHeadersPart,
};
use iku_pseudo_headers_extended_connect::{ExtendedConnect, Part};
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
    target::MissingAuthorityError,
};
use iku_semantics_extended_connect::IndexedExtendedConnect;
use iku_uri::Authority;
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
    let mut fields = PseudoHeaderCollector::<Fields>::new(PseudoHeaderKind::Request).unwrap();
    for (line, (name, value, indexing)) in [
        (":method", "CONNECT", NoInsert),
        (":scheme", "HtTpS", Allow),
        (":protocol", "WebSocket/Case", Never),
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
        let returned = ExtendedConnect::from(&control);
        assert_eq!(returned.path.value.as_bytes().as_ptr(), original_path);
        assert_eq!(
            returned.protocol.value.as_bytes().as_ptr(),
            original_protocol
        );
        assert_eq!(returned.protocol.value.as_bytes(), b"WebSocket/Case");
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
        assert_eq!(
            plain.target().path_and_query.as_bytes().as_ptr(),
            original_path
        );
        assert_eq!(plain.target().authority.unwrap().host_bytes(), expected);
    }
}

#[test]
fn https_requires_an_authority_when_constructing_the_semantic_target() {
    assert_eq!(
        extended(false).into_control(None),
        Err(MissingAuthorityError)
    );
    assert!(extended(true).into_control(None).is_ok());
}

#[test]
fn extension_contributes_no_response_form() {
    let mut fields = PseudoHeaderCollector::<Fields>::new(PseudoHeaderKind::Response).unwrap();
    fields
        .read_field(0, b":status", Bytes::from_static(b"200"), Never)
        .unwrap();
    let status = Http::response(fields).unwrap();
    assert_eq!(status.indexing, Never);
    assert_eq!(status.value.get(), 200);
}
