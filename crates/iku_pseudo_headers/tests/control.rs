//! Request control conversions preserve the selected authority and indexing policies.

use bytes::Bytes;
use core::{error::Error, ptr};
use iku_pseudo_headers::{IntoRequestControlError, PseudoHeader, RequestPseudoHeaders, StorageFor};
use iku_semantics::{
    field::{FieldIndexing, FieldLine, FieldName, FieldValue, ReadField, SetField, WithIndexing},
    head::{
        HeadTypes, IndexedHttpRequestControl, IntoPlain, RequestControl, RequestControlError,
        RequestHead,
    },
    host::{HostField, HostKey},
    method::Method,
    status::StatusCode,
    target::{DoubleSlashPathError, EmptyPathError, MissingAuthorityError},
};
use iku_uri::{Authority, PathAndQuery, Scheme};
use nitori_hetero::sum::Sum3;

use FieldIndexing::{Allow, Never, NoInsert};

type BytesRequest = RequestPseudoHeaders;

fn marked<T>(value: T, indexing: FieldIndexing) -> WithIndexing<T> {
    WithIndexing { value, indexing }
}

fn authority(bytes: &[u8], indexing: FieldIndexing) -> WithIndexing<Authority> {
    marked(Authority::new(bytes).unwrap(), indexing)
}

fn standard(authority: Option<WithIndexing<Authority>>) -> RequestPseudoHeaders {
    RequestPseudoHeaders::Standard {
        method: marked(Method::new(Bytes::from(b"Patch".to_vec())).unwrap(), Never),
        scheme: marked(Scheme::from_static("HtTpS").unwrap(), NoInsert),
        authority,
        path: marked(PathAndQuery::from_static("/orders?next=1").unwrap(), Allow),
    }
}

fn asterisk(authority: Option<WithIndexing<Authority>>) -> RequestPseudoHeaders {
    RequestPseudoHeaders::Asterisk {
        method_indexing: NoInsert,
        scheme: marked(Scheme::HTTPS, Allow),
        authority,
        path_indexing: Never,
    }
}

fn assert_round_trip(control: &IndexedHttpRequestControl) {
    let pseudo_headers = BytesRequest::from(control);
    assert_eq!(pseudo_headers.into_control(None).as_ref(), Ok(control));
}

#[test]
fn standard_keeps_each_value_and_policy_through_a_round_trip() {
    let request = standard(Some(authority(b"Example.org:443", Never)));
    let control = request.into_control(None).unwrap();
    let Sum3::V0(standard) = &control else {
        panic!()
    };
    let RequestPseudoHeaders::Standard {
        method,
        scheme,
        authority,
        path,
    } = BytesRequest::from(standard)
    else {
        panic!()
    };
    assert_eq!(method.value.as_bytes(), b"Patch");
    assert!(ptr::eq(
        method.value.as_bytes(),
        standard.method().as_bytes()
    ));
    assert_eq!(method.indexing, Never);
    assert_eq!(scheme.value.as_bytes(), b"HtTpS");
    assert_eq!(scheme.indexing, NoInsert);
    let authority = authority.unwrap();
    assert_eq!(authority.value.host_bytes(), b"Example.org");
    assert_eq!(authority.value.port(), Some(443));
    assert_eq!(authority.indexing, Never);
    assert_eq!(path.value.as_bytes(), b"/orders?next=1");
    assert_eq!(path.indexing, Allow);
    assert_round_trip(&control);

    let Sum3::V0(plain) = control.into_plain() else {
        panic!()
    };
    assert_eq!(plain.method(), &method.value);
    let target = plain.target();
    assert_eq!(target.scheme.as_bytes(), b"HtTpS");
    assert_eq!(target.authority, Some(&authority.value));
    assert_eq!(target.path_and_query, &path.value);
}

#[test]
fn asterisk_keeps_the_fixed_method_and_path_policies() {
    let request = asterisk(Some(authority(b"Example.org", NoInsert)));
    let control = request.into_control(None).unwrap();
    let Sum3::V2(asterisk) = &control else {
        panic!()
    };
    assert_eq!(asterisk.method(), &Method::OPTIONS);
    let RequestPseudoHeaders::Asterisk {
        method_indexing,
        scheme,
        authority,
        path_indexing,
    } = BytesRequest::from(asterisk)
    else {
        panic!()
    };
    assert_eq!(method_indexing, NoInsert);
    assert_eq!(scheme, marked(Scheme::HTTPS, Allow));
    assert_eq!(authority.unwrap().indexing, NoInsert);
    assert_eq!(path_indexing, Never);
    assert_round_trip(&control);
}

#[test]
fn connect_keeps_the_fixed_method_and_explicit_authority_policies() {
    let request: RequestPseudoHeaders = RequestPseudoHeaders::Connect {
        method_indexing: Never,
        authority: authority(b"Example.org:443", NoInsert),
    };
    let control = request
        .into_control(Some(authority(b"example.org:443", Never)))
        .unwrap();
    let Sum3::V1(connect) = &control else {
        panic!()
    };
    assert_eq!(connect.method(), &Method::CONNECT);
    let RequestPseudoHeaders::Connect {
        method_indexing,
        authority,
    } = BytesRequest::from(connect)
    else {
        panic!()
    };
    assert_eq!(method_indexing, Never);
    assert_eq!(authority.value.host_bytes(), b"Example.org");
    assert_eq!(authority.value.port(), Some(443));
    assert_eq!(authority.indexing, NoInsert);
    assert_round_trip(&control);
}

#[test]
fn only_the_selected_authority_supplies_its_indexing_policy() {
    for make_request in [standard, asterisk] {
        let host = authority(b"Host.Example:443", Never);
        let explicit = authority(b"host.example:443", Allow);

        let fallback = make_request(None).into_control(Some(host.clone())).unwrap();
        let preferred = make_request(Some(explicit.clone()))
            .into_control(Some(host.clone()))
            .unwrap();

        for (control, expected) in [(&fallback, &host), (&preferred, &explicit)] {
            let target = match control.target() {
                Sum3::V0(target) => target.authority,
                Sum3::V2(target) => target.authority,
                _ => panic!(),
            }
            .unwrap();
            assert_eq!(target.value.host_bytes(), expected.value.host_bytes());
            assert_eq!(target.indexing, expected.indexing);
            assert_round_trip(control);
        }
    }
}

#[test]
fn editing_host_keeps_the_authority_originally_taken_from_host() {
    enum Types {}
    impl HeadTypes for Types {
        type RequestControl = IndexedHttpRequestControl;
        type ResponseControl = StatusCode;
        type FieldLine = FieldLine;
    }

    for make_request in [standard, asterisk] {
        let control = make_request(None)
            .into_control(Some(authority(b"a.example", Never)))
            .unwrap();
        let mut head = RequestHead::<Types> {
            control: control.clone(),
            fields: [FieldLine {
                name: FieldName::HOST,
                value: FieldValue::from_static("a.example").unwrap(),
                indexing: Never,
            }]
            .into_iter()
            .collect(),
        };
        head.fields_mut().iter_mut().next().unwrap().indexing = NoInsert;
        let Ok(()) = head.set_field(
            HostKey,
            HostField::from_data(b"b.example".as_slice()).unwrap(),
        );

        let host = head.read_field(HostKey).unwrap().unwrap();
        assert_eq!(host.authority().unwrap().host_bytes(), b"b.example");
        assert_eq!(head.fields().iter().next().unwrap().indexing, NoInsert);
        assert_eq!(head.control, control);
    }
}

#[test]
fn a_custom_bytes_scheme_can_convert_a_target_with_no_authority() {
    struct BytesStorage;

    impl<F: PseudoHeader> StorageFor<F> for BytesStorage {
        type Data = Bytes;
    }

    let request: RequestPseudoHeaders<BytesStorage> = RequestPseudoHeaders::Asterisk {
        method_indexing: Never,
        scheme: marked(Scheme::from_static("other").unwrap(), NoInsert),
        authority: None,
        path_indexing: Allow,
    };
    let control = request.into_control(None).unwrap();
    let Sum3::V2(target) = control.target() else {
        panic!()
    };
    assert_eq!(target.authority, None);
    let RequestPseudoHeaders::Asterisk { authority, .. } = BytesRequest::from(&control) else {
        panic!()
    };
    assert_eq!(authority, None);
    assert_round_trip(&control);
}

#[test]
fn missing_authority_retains_the_target_error() {
    for request in [standard(None), asterisk(None)] {
        let error = request.into_control(None).unwrap_err();
        assert_eq!(
            error,
            IntoRequestControlError::MissingAuthority {
                source: MissingAuthorityError,
            }
        );
        assert!(error.source().unwrap().is::<MissingAuthorityError>());
    }
}

#[test]
fn an_empty_path_is_kept_or_retains_the_target_error() {
    let request = |scheme: &'static str| -> RequestPseudoHeaders {
        RequestPseudoHeaders::Standard {
            method: marked(Method::GET, Allow),
            scheme: marked(Scheme::from_static(scheme).unwrap(), Allow),
            authority: Some(authority(b"example.org", Allow)),
            path: marked(PathAndQuery::EMPTY, Never),
        }
    };
    assert_round_trip(&request("coap").into_control(None).unwrap());
    let error = request("https").into_control(None).unwrap_err();
    assert_eq!(
        error,
        IntoRequestControlError::EmptyPath {
            source: EmptyPathError,
        }
    );
    assert!(error.source().unwrap().is::<EmptyPathError>());
}

#[test]
fn double_slash_path_without_authority_retains_the_target_error() {
    let make = |authority| -> RequestPseudoHeaders {
        RequestPseudoHeaders::Standard {
            method: marked(Method::GET, Allow),
            scheme: marked(Scheme::from_static("foo").unwrap(), Allow),
            authority,
            path: marked(PathAndQuery::from_static("//a").unwrap(), Never),
        }
    };

    let error = make(None).into_control(None).unwrap_err();
    assert_eq!(
        error,
        IntoRequestControlError::DoubleSlashPath {
            source: DoubleSlashPathError,
        }
    );
    assert!(error.source().unwrap().is::<DoubleSlashPathError>());

    let host = authority(b"example.org", Allow);
    assert_round_trip(&make(None).into_control(Some(host.clone())).unwrap());
    assert_round_trip(&make(Some(host)).into_control(None).unwrap());
}

#[test]
fn invalid_request_forms_retain_the_control_error() {
    let standard: RequestPseudoHeaders = RequestPseudoHeaders::Standard {
        method: marked(Method::CONNECT, Never),
        scheme: marked(Scheme::HTTPS, Allow),
        authority: Some(authority(b"example.org:443", Allow)),
        path: marked(PathAndQuery::ROOT, Allow),
    };
    let connect: RequestPseudoHeaders = RequestPseudoHeaders::Connect {
        method_indexing: Allow,
        authority: authority(b"example.org", NoInsert),
    };
    let host = authority(b"example.org:443", Never);
    for (error, source) in [
        (
            standard.into_control(None).unwrap_err(),
            RequestControlError::ConnectWithoutAuthorityForm,
        ),
        (
            connect.into_control(Some(host)).unwrap_err(),
            RequestControlError::ConnectWithoutPort,
        ),
    ] {
        assert_eq!(
            error,
            IntoRequestControlError::InvalidRequestControl { source }
        );
        assert_eq!(
            error
                .source()
                .unwrap()
                .downcast_ref::<RequestControlError>(),
            Some(&source),
        );
    }
}
