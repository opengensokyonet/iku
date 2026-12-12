use iku_semantics::{
    field::{FieldLineWithoutIndexing, FieldSection},
    head::{HeadTypes, HttpRequestControl, HttpRequests, RequestHead},
    method::Method,
    protocol::Protocol,
    status::StatusCode,
    target::{HttpTargetRef, RequestTarget, TargetUri, TargetUriRef},
};
use iku_semantics_extended_connect::{ExtendedConnect, ExtendedConnectRequests};
use iku_uri::{Authority, PathAndQuery, Scheme};
use nitori_hetero::sum::{Sum, Sum2, get};

enum Selected {}
type Control = Sum![HttpRequestControl, ExtendedConnect];
impl HeadTypes for Selected {
    type RequestControl = Control;
    type ResponseControl = StatusCode;
    type FieldLine = FieldLineWithoutIndexing;
}

fn target() -> TargetUri {
    TargetUri::new(
        Scheme::HTTPS,
        Some(Authority::new(b"example.org").unwrap()),
        PathAndQuery::ROOT,
    )
    .unwrap()
}

#[test]
fn the_selected_request_form_determines_the_borrowed_view() {
    let protocol = Protocol::from_static("websocket").unwrap();
    let request = RequestHead::<Selected> {
        control: Control::extended_connect(protocol.clone(), target()),
        fields: FieldSection::new(),
    };
    assert_eq!(request.method(), &Method::CONNECT);
    let extended = get::<ExtendedConnect, _, _>(&request.control).unwrap();
    assert_eq!(extended.protocol, protocol);
    let Sum2::V1(view) = request.target() else {
        panic!()
    };
    assert!(core::ptr::eq(view.scheme, extended.target.scheme()));
    assert!(core::ptr::eq(
        view.authority.unwrap(),
        extended.target.authority().unwrap()
    ));
    assert!(core::ptr::eq(
        view.path_and_query,
        extended.target.path_and_query()
    ));
    assert_eq!(view, TargetUriRef::from(&target()));
    let ordinary = RequestHead::<Selected> {
        control: Control::standard(Method::GET, target()).unwrap(),
        fields: FieldSection::new(),
    };
    assert_eq!(ordinary.method(), &Method::GET);
    let Sum2::V0(view) = ordinary.target() else {
        panic!()
    };
    assert_eq!(view, HttpTargetRef::from(&RequestTarget::Uri(target())));
}

#[test]
fn ordinary_connect_still_requires_authority_form_with_a_port() {
    assert!(Control::standard(Method::CONNECT, target()).is_err());
    assert!(Control::connect(Authority::new(b"example.org").unwrap()).is_err());
    let connect = Control::connect(Authority::new(b"example.org:443").unwrap()).unwrap();
    assert!(matches!(connect, Sum2::V0(_)));
}

mod conversion {
    use super::*;
    use iku_semantics::{
        field::{FieldIndexing, FieldLine, FieldName, FieldValue, FieldValueError},
        head::{
            IndexedHeadTypes, IntoPlain, PlainHeadError, RequestControl, ResponseControl,
            ResponseHead,
        },
    };

    // Exercise a downstream control type that doesn't implement Clone.
    struct Marked<T> {
        data: T,
        policy: FieldIndexing,
    }

    impl<T> IntoPlain for Marked<T> {
        type Plain = T;
        fn into_plain(self) -> Self::Plain {
            let Self {
                data,
                policy: _policy,
            } = self;
            data
        }
    }

    impl<T: RequestControl> RequestControl for Marked<T> {
        type Target<'a>
            = T::Target<'a>
        where
            Self: 'a;

        fn method(&self) -> &Method {
            self.data.method()
        }

        fn target(&self) -> Self::Target<'_> {
            self.data.target()
        }
    }

    impl ResponseControl for Marked<StatusCode> {
        fn status(&self) -> StatusCode {
            self.data
        }
    }

    enum Indexed {}
    impl HeadTypes for Indexed {
        type RequestControl = Sum![Marked<HttpRequestControl>, Marked<ExtendedConnect>];
        type ResponseControl = Marked<StatusCode>;
        type FieldLine = FieldLine;
    }
    impl IndexedHeadTypes for Indexed {
        type Plain = Selected;
    }

    fn cookies(last: &'static str) -> FieldSection {
        [
            (FieldName::COOKIE, "a=1"),
            (FieldName::SET_COOKIE, "x=1"),
            (FieldName::COOKIE, last),
            (FieldName::SET_COOKIE, "y=2"),
        ]
        .map(|(name, value)| {
            FieldLine::with_default_indexing(name, FieldValue::from_static(value).unwrap())
        })
        .into_iter()
        .collect()
    }

    fn check_fields(fields: &FieldSection<FieldLineWithoutIndexing>) {
        let values: Vec<_> = fields.iter().map(|line| line.value.as_bytes()).collect();
        assert_eq!(values, [b"a=1; b=2".as_slice(), b"x=1", b"y=2"]);
        assert_eq!(fields.get_all(&FieldName::SET_COOKIE).count(), 2);
    }

    fn response(last: &'static str) -> ResponseHead<Indexed> {
        ResponseHead {
            control: Marked {
                data: StatusCode::new(200).unwrap(),
                policy: FieldIndexing::NoInsert,
            },
            fields: cookies(last),
        }
    }

    #[test]
    fn both_heads_infer_the_plain_types_and_keep_the_request_form() {
        let protocol = Protocol::from_static("websocket").unwrap();
        let request = RequestHead::<Indexed> {
            control: Sum2::V1(Marked {
                data: ExtendedConnect::extended_connect(protocol.clone(), target()),
                policy: FieldIndexing::Never,
            }),
            fields: cookies("b=2"),
        };
        let request = request.try_into_plain().unwrap();
        assert_eq!(request.method(), &Method::CONNECT);
        assert!(matches!(request.target(), Sum2::V1(t) if t == TargetUriRef::from(&target())));
        assert_eq!(
            get::<ExtendedConnect, _, _>(&request.control)
                .unwrap()
                .protocol,
            protocol
        );
        check_fields(&request.fields);
        let response = response("b=2").try_into_plain().unwrap();
        assert_eq!(response.status().get(), 200);
        check_fields(&response.fields);
    }

    #[test]
    fn target_and_plain_control_keep_an_alternative_in_the_tail() {
        use nitori_hetero::sum::inject;
        type Http = Marked<HttpRequestControl>;
        type Long = Sum![
            Http,
            Http,
            Http,
            Http,
            Http,
            Http,
            Http,
            Marked<ExtendedConnect>
        ];
        let protocol = Protocol::from_static("websocket").unwrap();
        let control: Long = inject(Marked {
            data: ExtendedConnect::extended_connect(protocol.clone(), target()),
            policy: FieldIndexing::Never,
        });
        assert_eq!(control.method(), &Method::CONNECT);
        let views = control.target();
        let view = get::<TargetUriRef<'_>, _, _>(&views).unwrap();
        assert_eq!(*view, TargetUriRef::from(&target()));
        let plain = control.into_plain();
        assert_eq!(
            get::<ExtendedConnect, _, _>(&plain).unwrap().protocol,
            protocol
        );
    }

    #[test]
    fn a_response_needs_no_request_control_conversion() {
        enum Responses {}
        impl HeadTypes for Responses {
            // This type has no IntoPlain implementation.
            type RequestControl = HttpRequestControl;
            type ResponseControl = Marked<StatusCode>;
            type FieldLine = FieldLine;
        }
        impl IndexedHeadTypes for Responses {
            type Plain = Selected;
        }
        let response = ResponseHead::<Responses> {
            control: Marked {
                data: StatusCode::new(204).unwrap(),
                policy: FieldIndexing::Never,
            },
            fields: FieldSection::new(),
        };
        assert_eq!(response.try_into_plain().unwrap().status().get(), 204);
    }

    fn check_error(error: PlainHeadError) {
        use core::error::Error;
        let source = error.source().unwrap().downcast_ref::<FieldValueError>();
        assert_eq!(source, Some(&FieldValueError::TrailingWhitespace));
    }

    #[test]
    fn both_heads_report_a_trailing_empty_cookie_when_converted() {
        let request = RequestHead::<Indexed> {
            control: Sum2::V0(Marked {
                data: HttpRequestControl::standard(Method::GET, target()).unwrap(),
                policy: FieldIndexing::Allow,
            }),
            fields: cookies(""),
        };
        assert_eq!(request.fields.len(), 4);
        check_error(request.try_into_plain().unwrap_err());
        check_error(response("").try_into_plain().unwrap_err());
    }
}
