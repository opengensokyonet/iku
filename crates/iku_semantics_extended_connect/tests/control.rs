//! Request control views and the rules for ordinary and extended CONNECT.

use iku_semantics::{
    field::{FieldLineWithoutIndexing, FieldSection},
    head::{
        Asterisk, Connect, ConnectRequests, HeadTypes, HttpRequestControl, RequestHead, Standard,
        StandardRequests,
    },
    method::Method,
    status::StatusCode,
    target::{TargetUri, TargetUriRef},
    token::Token,
};
use iku_semantics_extended_connect::{ExtendedConnect, ExtendedConnectRequests};
use iku_uri::{Authority, PathAndQuery, Scheme};
use nitori_hetero::sum::{Sum, Sum4, get};

enum Selected {}
type Control = Sum![Standard, Connect, Asterisk, ExtendedConnect];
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
    let protocol = Token::from_static("websocket").unwrap();
    let request = RequestHead::<Selected> {
        control: Control::extended_connect(protocol.clone(), target()),
        fields: FieldSection::new(),
    };
    assert_eq!(request.method(), &Method::CONNECT);
    let extended = get::<ExtendedConnect, _, _>(&request.control).unwrap();
    assert_eq!(extended.protocol, protocol);
    assert_eq!(
        extended.protocol.to_bytes().as_ptr(),
        protocol.as_bytes().as_ptr()
    );
    let Sum4::V3(view) = request.target() else {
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
    let Sum4::V0(view) = ordinary.target() else {
        panic!()
    };
    assert_eq!(view, TargetUriRef::from(&target()));
}

#[test]
fn extended_connect_compares_protocol_tokens_case_sensitively() {
    let request = |name| -> ExtendedConnect {
        ExtendedConnect::extended_connect(Token::from_static(name).unwrap(), target())
    };
    assert_ne!(request("WebSocket"), request("websocket"));
}

#[test]
fn ordinary_connect_still_requires_authority_form_with_a_port() {
    assert!(Control::standard(Method::CONNECT, target()).is_err());
    assert!(Control::connect(Authority::new(b"example.org").unwrap()).is_err());
    let connect = Control::connect(Authority::new(b"example.org:443").unwrap()).unwrap();
    assert!(matches!(connect, Sum4::V1(_)));
}

mod conversion {
    use super::*;
    use iku_semantics::{
        field::{FieldIndexing, FieldLine, FieldName, FieldValue, FieldValueError, WithIndexing},
        head::{
            IndexedAsterisk, IndexedConnect, IndexedHeadTypes, IndexedRequestControl,
            IndexedResponseControl, IndexedResponses, IndexedStandard, IntoOwnedIndexing,
            IntoPlain, PlainHeadError, RequestControl, ResponseControl, ResponseHead,
        },
    };

    use iku_semantics_extended_connect::{
        ExtendedConnectIndexing, IndexedExtendedConnect, IndexedExtendedConnectRequests,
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
        type MethodData = T::MethodData;
        type Target<'a>
            = T::Target<'a>
        where
            Self: 'a;

        fn method(&self) -> &Method<Self::MethodData> {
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
    type IndexedControl = Sum![
        IndexedStandard,
        IndexedConnect,
        IndexedAsterisk,
        IndexedExtendedConnect
    ];
    impl HeadTypes for Indexed {
        type RequestControl = IndexedControl;
        type ResponseControl = WithIndexing<StatusCode>;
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
            control: WithIndexing::response_with_indexing_policy(WithIndexing {
                value: StatusCode::new(200).unwrap(),
                indexing: FieldIndexing::NoInsert,
            }),
            fields: cookies(last),
        }
    }

    #[test]
    fn both_heads_infer_the_plain_types_and_keep_the_request_form() {
        let protocol = Token::from_static("websocket").unwrap();
        let mut request = RequestHead::<Indexed> {
            control: IndexedControl::extended_connect_with_indexing_policy(
                FieldIndexing::Never,
                WithIndexing {
                    value: protocol.clone(),
                    indexing: FieldIndexing::NoInsert,
                },
                target().into(),
            ),
            fields: cookies("b=2"),
        };
        let Sum4::V3(policies) = request.control.indexing_mut() else {
            panic!()
        };
        *policies.path_and_query = FieldIndexing::Never;
        *policies.authority.unwrap() = FieldIndexing::NoInsert;
        assert_eq!(
            request.control.indexing_ref().into_owned(),
            Sum4::V3(ExtendedConnectIndexing {
                method: FieldIndexing::Never,
                protocol: FieldIndexing::NoInsert,
                scheme: FieldIndexing::Allow,
                authority: Some(FieldIndexing::NoInsert),
                path_and_query: FieldIndexing::Never,
            }),
        );
        assert!(
            matches!(request.target(), Sum4::V3(t) if t.into_plain() == TargetUriRef::from(&target()))
        );
        let request = request.try_into_plain().unwrap();
        assert_eq!(request.method(), &Method::CONNECT);
        assert!(matches!(request.target(), Sum4::V3(t) if t == TargetUriRef::from(&target())));
        assert_eq!(
            get::<ExtendedConnect, _, _>(&request.control)
                .unwrap()
                .protocol,
            protocol
        );
        check_fields(&request.fields);
        let mut response = response("b=2");
        assert_eq!(response.control.indexing(), FieldIndexing::NoInsert);
        *response.control.indexing_mut() = FieldIndexing::Never;
        let response = response.try_into_plain().unwrap();
        assert_eq!(response.status().get(), 200);
        check_fields(&response.fields);
    }

    #[test]
    fn target_and_plain_control_keep_an_alternative_in_the_tail() {
        use nitori_hetero::{
            position::{In, Next},
            sum::inject,
        };
        type Http = Marked<Standard>;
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
        let protocol = Token::from_static("websocket").unwrap();
        let extended: ExtendedConnect =
            ExtendedConnect::extended_connect(protocol.clone(), target());
        let control: Long = inject(Marked {
            data: extended,
            policy: FieldIndexing::Never,
        });
        assert_eq!(control.method(), &Method::CONNECT);
        let views = control.target();
        let view = get::<TargetUriRef<'_>, Next<In<6>>, _>(&views).unwrap();
        assert_eq!(*view, TargetUriRef::from(&target()));
        let plain = control.into_plain();
        assert_eq!(
            get::<ExtendedConnect, _, _>(&plain).unwrap().protocol,
            protocol
        );
    }

    #[test]
    fn borrowed_and_owned_policies_keep_the_alternative_in_the_tail() {
        use nitori_hetero::{
            position::{In, Next},
            sum::{Sum1, Sum7},
        };
        type Long = Sum![
            IndexedStandard,
            IndexedStandard,
            IndexedStandard,
            IndexedStandard,
            IndexedStandard,
            IndexedStandard,
            IndexedStandard,
            IndexedExtendedConnect
        ];
        type Last = Next<In<6>>;

        let mut control =
            Long::extended_connect(Token::from_static("websocket").unwrap(), target());
        let before = control.indexing_ref().into_owned();
        assert_eq!(
            get::<ExtendedConnectIndexing, Last, _>(&before),
            Some(&ExtendedConnectIndexing {
                method: FieldIndexing::Allow,
                protocol: FieldIndexing::Allow,
                scheme: FieldIndexing::Allow,
                authority: Some(FieldIndexing::Allow),
                path_and_query: FieldIndexing::Allow,
            }),
        );
        let mut view = control.indexing_mut();
        let Sum1::Next(Sum7::V6(policies)) = &mut view else {
            panic!()
        };
        *policies.protocol = FieldIndexing::Never;
        let after = view.into_owned();
        assert_eq!(
            get::<ExtendedConnectIndexing, Last, _>(&after)
                .unwrap()
                .protocol,
            FieldIndexing::Never,
        );
        assert_eq!(after, control.indexing().into_owned());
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
            control: IndexedControl::standard(Method::GET, target()).unwrap(),
            fields: cookies(""),
        };
        assert_eq!(request.fields.len(), 4);
        check_error(request.try_into_plain().unwrap_err());
        check_error(response("").try_into_plain().unwrap_err());
    }
}
