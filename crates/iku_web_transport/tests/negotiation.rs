//! The negotiation fields are read and set through the heads of a request and
//! a response, the same way for both and for both kinds of field line.

use iku_semantics::{
    field::{FieldLine, FieldLineWithoutIndexing, FieldName, FieldValue, ReadField, SetField},
    head::{Connect, ConnectRequests, HeadTypes, RequestHead, ResponseHead},
    status::StatusCode,
};
use iku_structured_fields::String as ProtocolString;
use iku_uri::Authority;
use iku_web_transport::{
    AvailableProtocols, AvailableProtocolsError, AvailableProtocolsKey, SelectedProtocol,
    SelectedProtocolError, SelectedProtocolKey,
};

enum Indexed {}
impl HeadTypes for Indexed {
    type RequestControl = Connect;
    type ResponseControl = StatusCode;
    type FieldLine = FieldLine;
}

enum Plain {}
impl HeadTypes for Plain {
    type RequestControl = Connect;
    type ResponseControl = StatusCode;
    type FieldLine = FieldLineWithoutIndexing;
}

fn protocol(text: &'static str) -> ProtocolString {
    ProtocolString::from_static(text).unwrap()
}

fn available(protocols: &[&'static str]) -> AvailableProtocols {
    protocols.iter().map(|&text| protocol(text)).collect()
}

fn selected(text: &'static str) -> SelectedProtocol {
    SelectedProtocol::new(protocol(text))
}

fn control() -> Connect {
    Connect::connect(Authority::new(b"example.org:443").unwrap()).unwrap()
}

fn line(name: &'static str, value: &'static str) -> FieldLine {
    FieldLine::with_default_indexing(
        FieldName::from_static(name).unwrap(),
        FieldValue::from_static(value).unwrap(),
    )
}

fn plain_line(name: &'static str, value: &'static str) -> FieldLineWithoutIndexing {
    FieldLineWithoutIndexing {
        name: FieldName::from_static(name).unwrap(),
        value: FieldValue::from_static(value).unwrap(),
    }
}

#[test]
fn a_client_offers_protocols_in_the_request_and_a_server_reads_them() {
    let mut request = RequestHead::<Indexed> {
        control: control(),
        fields: [line("x-other", "1")].into_iter().collect(),
    };
    assert_eq!(request.read_field(AvailableProtocolsKey), Ok(None));
    let Ok(()) = request.set_field(AvailableProtocolsKey, available(&["first", "second"]));
    assert_eq!(
        request.read_field(AvailableProtocolsKey),
        Ok(Some(available(&["first", "second"])))
    );
    // The field is one line after the others.
    let lines: Vec<_> = request.fields().iter().collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1].value.as_bytes(), b"\"first\", \"second\"");
}

#[test]
fn a_server_selects_a_protocol_in_the_response_and_a_client_reads_it() {
    let mut response = ResponseHead::<Indexed> {
        control: StatusCode::new(200).unwrap(),
        fields: Default::default(),
    };
    assert_eq!(response.read_field(SelectedProtocolKey), Ok(None));
    let Ok(()) = response.set_field(SelectedProtocolKey, selected("second"));
    assert_eq!(response.status(), StatusCode::new(200).unwrap());
    let read = response.read_field(SelectedProtocolKey).unwrap().unwrap();
    assert_eq!(read, selected("second"));
    // Whether the protocol is one of those offered is for the client.
    let offered = available(&["first", "second"]);
    assert!(offered.protocols().contains(read.protocol()));
    assert!(!available(&["first"]).protocols().contains(read.protocol()));
}

#[test]
fn heads_with_lines_without_indexing_work_the_same() {
    let mut request = RequestHead::<Plain> {
        control: control(),
        fields: [plain_line("wt-available-protocols", "\"old\"")]
            .into_iter()
            .collect(),
    };
    let Ok(()) = request.set_field(AvailableProtocolsKey, available(&["a", "b"]));
    assert_eq!(
        request.read_field(AvailableProtocolsKey),
        Ok(Some(available(&["a", "b"])))
    );
    assert_eq!(request.fields().len(), 1);

    let mut response = ResponseHead::<Plain> {
        control: StatusCode::new(200).unwrap(),
        fields: Default::default(),
    };
    let Ok(()) = response.set_field(SelectedProtocolKey, selected("a"));
    assert_eq!(
        response.read_field(SelectedProtocolKey),
        Ok(Some(selected("a")))
    );
}

#[test]
fn an_invalid_field_is_told_from_an_absent_one() {
    let request = RequestHead::<Indexed> {
        control: control(),
        fields: [line("wt-available-protocols", "\"a\", 1")]
            .into_iter()
            .collect(),
    };
    // §3.3: a recipient treats it as absent; this is what it tells apart.
    assert_eq!(
        request.read_field(AvailableProtocolsKey),
        Err(AvailableProtocolsError::MemberNotString { member: 1 })
    );
    let response = ResponseHead::<Indexed> {
        control: StatusCode::new(200).unwrap(),
        fields: [line("wt-protocol", "token")].into_iter().collect(),
    };
    assert_eq!(
        response.read_field(SelectedProtocolKey),
        Err(SelectedProtocolError::NotString)
    );
}

#[test]
fn setting_replaces_an_invalid_field() {
    let mut response = ResponseHead::<Indexed> {
        control: StatusCode::new(200).unwrap(),
        fields: [line("wt-protocol", "1"), line("wt-protocol", "2")]
            .into_iter()
            .collect(),
    };
    assert!(response.read_field(SelectedProtocolKey).is_err());
    let Ok(()) = response.set_field(SelectedProtocolKey, selected("ok"));
    assert_eq!(
        response.read_field(SelectedProtocolKey),
        Ok(Some(selected("ok")))
    );
    assert_eq!(response.fields().len(), 1);
}
