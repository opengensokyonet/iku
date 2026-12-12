use super::*;
use crate::field::{FieldLineWithoutIndexing, FieldName, FieldValue, PlainFieldLine};
use crate::target::{AsteriskTarget, HttpTargetRef, RequestTarget, TargetUri, TargetUriRef};
use bytes::Bytes;
use iku_uri::{Authority, PathAndQuery, Scheme};
use nitori_hetero::sum::{Sum, Sum4};

mod indexing;

fn uri() -> RequestTarget {
    RequestTarget::Uri(
        TargetUri::new(
            Scheme::HTTPS,
            Some(Authority::new(b"example.com").unwrap()),
            PathAndQuery::ROOT,
        )
        .unwrap(),
    )
}

fn authority_form() -> RequestTarget {
    RequestTarget::Authority(Authority::new(b"example.com:443").unwrap())
}

fn asterisk() -> RequestTarget {
    RequestTarget::Asterisk(
        AsteriskTarget::new(Scheme::HTTPS, Some(Authority::new(b"example.com").unwrap())).unwrap(),
    )
}

enum Plain {}
impl HeadTypes for Plain {
    type RequestControl = HttpRequestControl;
    type ResponseControl = StatusCode;
    type FieldLine = FieldLineWithoutIndexing;
}

fn new(method: Method, target: RequestTarget) -> Result<RequestHead<Plain>, RequestControlError> {
    Ok(RequestHead {
        control: HttpRequestControl::new(method, target)?,
        fields: FieldSection::new(),
    })
}

#[test]
fn request_head_accepts_get_with_a_uri() {
    let head = new(Method::GET, uri()).unwrap();
    assert_eq!(head.method(), &Method::GET);
    assert_eq!(head.target(), HttpTargetRef::from(&uri()));
    assert!(head.fields().is_empty());
}

#[test]
fn request_head_accepts_connect_with_the_authority_form() {
    // RFC 9110 §9.3.6.
    assert!(new(Method::CONNECT, authority_form()).is_ok());
}

#[test]
fn request_head_accepts_options_with_an_asterisk() {
    // RFC 9110 §7.1, §9.3.7.
    assert!(new(Method::OPTIONS, asterisk()).is_ok());
}

#[test]
fn request_head_accepts_options_with_a_uri() {
    assert!(new(Method::OPTIONS, uri()).is_ok());
}

#[test]
fn request_head_accepts_an_extension_method_with_a_uri() {
    let patch = Method::from_static("PATCH").unwrap();
    assert!(new(patch, uri()).is_ok());
}

#[test]
fn request_head_rejects_the_authority_form_without_connect() {
    for method in [Method::GET, Method::OPTIONS, Method::POST] {
        assert_eq!(
            new(method, authority_form()),
            Err(RequestControlError::AuthorityFormWithoutConnect)
        );
    }
}

#[test]
fn request_head_rejects_an_asterisk_without_options() {
    for method in [Method::GET, Method::CONNECT, Method::POST] {
        assert_eq!(
            new(method, asterisk()),
            Err(RequestControlError::AsteriskWithoutOptions)
        );
    }
}

#[test]
fn request_head_rejects_connect_with_a_uri_and_no_protocol() {
    assert_eq!(
        new(Method::CONNECT, uri()),
        Err(RequestControlError::ConnectWithoutAuthorityForm)
    );
}

#[test]
fn request_head_rejects_connect_without_a_port() {
    // No port, and an empty one (RFC 9110 §9.3.6).
    for authority in [&b"example.com"[..], b"example.com:", b"[::1]"] {
        let target = RequestTarget::Authority(Authority::new(authority).unwrap());
        assert_eq!(
            new(Method::CONNECT, target),
            Err(RequestControlError::ConnectWithoutPort),
            "{authority:?}"
        );
    }
    // Port 0 is a port.
    let target = RequestTarget::Authority(Authority::new(b"example.com:0").unwrap());
    assert!(new(Method::CONNECT, target).is_ok());
}

#[test]
fn request_head_rejects_connect_with_an_asterisk() {
    assert_eq!(
        new(Method::CONNECT, asterisk()),
        Err(RequestControlError::AsteriskWithoutOptions)
    );
}

#[test]
fn request_head_fields_can_be_changed_and_taken_apart() {
    let mut head = new(Method::GET, uri()).unwrap();
    head.fields_mut().append(FieldLineWithoutIndexing::new(
        FieldName::HOST,
        FieldValue::new(Bytes::from_static(b"example.com")).unwrap(),
    ));
    assert_eq!(head.fields().len(), 1);
    let RequestHead { control, fields } = head;
    assert_eq!(control.method(), &Method::GET);
    assert_eq!(control.target(), HttpTargetRef::from(&uri()));
    assert_eq!(fields.len(), 1);
}

#[test]
fn request_head_keeps_the_given_fields() {
    let mut fields = FieldSection::new();
    fields.append(FieldLineWithoutIndexing::new(
        FieldName::TE,
        FieldValue::from_static("trailers").unwrap(),
    ));
    let head = RequestHead::<Plain> {
        control: HttpRequestControl::new(Method::GET, uri()).unwrap(),
        fields: fields.clone(),
    };
    assert_eq!(head, head.clone());
    assert_eq!(head.fields(), &fields);
}

#[test]
fn request_head_errors_display() {
    use alloc::string::ToString;
    for error in [
        RequestControlError::AuthorityFormWithoutConnect,
        RequestControlError::AsteriskWithoutOptions,
        RequestControlError::ConnectWithoutAuthorityForm,
        RequestControlError::ConnectWithoutPort,
    ] {
        assert!(!error.to_string().is_empty());
    }
}

#[test]
fn response_head_gives_back_what_it_was_given() {
    let status = StatusCode::new(204).unwrap();
    let mut head = ResponseHead::<Plain> {
        control: status,
        fields: FieldSection::new(),
    };
    assert_eq!(head.status(), status);
    assert!(head.fields().is_empty());
    head.fields_mut().append(FieldLineWithoutIndexing::new(
        FieldName::CONTENT_LENGTH,
        FieldValue::from_static("0").unwrap(),
    ));
    assert_eq!(head.fields().len(), 1);
    let ResponseHead {
        control: status_back,
        fields,
    } = head;
    assert_eq!(status_back, status);
    assert_eq!(fields.len(), 1);
}

#[test]
fn response_head_works_in_const_context() {
    const HEAD: ResponseHead<Plain> = ResponseHead {
        control: match StatusCode::new(200) {
            Ok(status) => status,
            Err(_) => panic!(),
        },
        fields: FieldSection::new(),
    };
    assert_eq!(HEAD.status().get(), 200);
}

#[test]
fn each_request_form_has_a_checked_constructor() {
    let RequestTarget::Uri(target) = uri() else {
        unreachable!()
    };
    assert_eq!(
        HttpRequestControl::standard(Method::GET, target.clone())
            .unwrap()
            .target(),
        HttpTargetRef::from(&uri())
    );
    assert_eq!(
        HttpRequestControl::standard(Method::CONNECT, target),
        Err(RequestControlError::ConnectWithoutAuthorityForm)
    );
    let RequestTarget::Asterisk(target) = asterisk() else {
        unreachable!()
    };
    assert_eq!(
        HttpRequestControl::asterisk(target).method(),
        &Method::OPTIONS
    );
    let plain = HttpRequestControl::connect(Authority::new(b"example.com:443").unwrap()).unwrap();
    assert_eq!(plain.method(), &Method::CONNECT);
    assert_eq!(plain.target(), HttpTargetRef::from(&authority_form()));
}

struct Other(TargetUri);
impl RequestControl for Other {
    type Target<'a> = TargetUriRef<'a>;
    fn method(&self) -> &Method {
        static GET: Method = Method::GET;
        &GET
    }
    fn target(&self) -> TargetUriRef<'_> {
        TargetUriRef::from(&self.0)
    }
}

#[test]
fn constructing_http_requests_in_a_sum_preserves_the_target_view() {
    type Control = Sum![Other, Standard, Connect, Asterisk];
    let control = Control::new(Method::GET, uri()).unwrap();
    assert_eq!(control.method(), &Method::GET);
    let Sum4::V1(target) = control.target() else {
        panic!()
    };
    let RequestTarget::Uri(uri) = uri() else {
        unreachable!()
    };
    assert_eq!(target, TargetUriRef::from(&uri));
    let other: Control = Sum4::V0(Other(uri.clone()));
    let Sum4::V0(view) = other.target() else {
        panic!()
    };
    assert_eq!(view, TargetUriRef::from(&uri));
}
