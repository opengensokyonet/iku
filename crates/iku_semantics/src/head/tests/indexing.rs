use super::*;
use crate::field::{FieldIndexing, FieldLine, IndexedFieldLine, WithIndexing};
use crate::target::{IndexedAsteriskTarget, IndexedTargetUri};
use FieldIndexing::{Allow, Never, NoInsert};
use nitori_hetero::sum::{Sum1, Sum2, Sum3};

fn marked<T>(value: T, indexing: FieldIndexing) -> WithIndexing<T> {
    WithIndexing { value, indexing }
}

#[test]
fn request_forms_default_every_present_part_to_allow() {
    let standard = IndexedHttpRequestControl::new(Method::GET, uri()).unwrap();
    assert!(matches!(
        standard.indexing(),
        Sum3::V0(StandardIndexing {
            method: Allow,
            scheme: Allow,
            authority: Some(Allow),
            path_and_query: Allow,
        })
    ));
    let connect = IndexedHttpRequestControl::new(Method::CONNECT, authority_form()).unwrap();
    assert!(matches!(
        connect.indexing(),
        Sum3::V1(ConnectIndexing {
            method: Allow,
            authority: Allow,
        })
    ));
    let asterisk = IndexedHttpRequestControl::new(Method::OPTIONS, asterisk()).unwrap();
    assert!(matches!(
        asterisk.indexing(),
        Sum3::V2(AsteriskIndexing {
            method: Allow,
            scheme: Allow,
            authority: Some(Allow),
            path: Allow,
        })
    ));
}

#[test]
fn standard_with_indexing_edits_policies_without_changing_the_uri() {
    let scheme = Scheme::from_static("other").unwrap();
    let plain_target = TargetUri::new(scheme.clone(), None, PathAndQuery::ROOT).unwrap();
    let target = IndexedTargetUri::new(
        marked(scheme, Never),
        None,
        marked(PathAndQuery::ROOT, NoInsert),
    )
    .unwrap();

    type StandardOnly = Sum![IndexedStandard];
    let mut control =
        StandardOnly::standard_with_indexing_policy(marked(Method::GET, Allow), target).unwrap();
    let view = control.indexing_ref().extract();
    assert_eq!(*view.scheme, Never);
    assert_eq!(view.authority, None);
    let policies = control.indexing_mut().extract();
    *policies.method = NoInsert;
    *policies.path_and_query = Never;
    assert_eq!(policies.authority, None);
    assert_eq!(
        control.indexing_ref().into_owned(),
        Sum1::V0(StandardIndexing {
            method: NoInsert,
            scheme: Never,
            authority: None,
            path_and_query: Never,
        }),
    );
    assert_eq!(
        control.into_plain(),
        Sum1::V0(Standard::standard(Method::GET, plain_target).unwrap())
    );
}

#[test]
fn connect_and_asterisk_keep_their_fixed_method_and_target() {
    let authority = Authority::new(b"example.com:443").unwrap();
    let mut connect: IndexedHttpRequestControl =
        IndexedHttpRequestControl::connect_with_indexing_policy(
            Never,
            marked(authority.clone(), Allow),
        )
        .unwrap();
    let Sum3::V1(policies) = connect.indexing_mut() else {
        panic!()
    };
    *policies.authority = NoInsert;
    assert_eq!(connect.method(), &Method::CONNECT);
    assert!(matches!(
        connect.target(), Sum3::V1(target) if target == &marked(authority.clone(), NoInsert)
    ));
    assert_eq!(
        connect.into_plain(),
        Sum3::V1(Connect::connect(authority).unwrap())
    );

    let scheme = Scheme::from_static("other").unwrap();
    let target = IndexedAsteriskTarget::new(marked(scheme.clone(), Allow), None, Never).unwrap();
    let mut asterisk: IndexedHttpRequestControl =
        IndexedHttpRequestControl::asterisk_with_indexing_policy(NoInsert, target);
    let Sum3::V2(policies) = asterisk.indexing_mut() else {
        panic!()
    };
    *policies.scheme = NoInsert;
    *policies.path = Allow;
    assert_eq!(policies.authority, None);
    assert_eq!(asterisk.method(), &Method::OPTIONS);
    assert!(matches!(asterisk.target(), Sum3::V2(target) if *target.path_indexing == Allow));
    let target = AsteriskTarget::new(scheme, None).unwrap();
    assert_eq!(asterisk.into_plain(), Sum3::V2(Asterisk::asterisk(target)));
}

#[test]
fn explicit_request_constructors_enforce_the_same_rules() {
    let RequestTarget::Uri(target) = uri() else {
        unreachable!()
    };
    assert_eq!(
        IndexedHttpRequestControl::standard_with_indexing_policy(
            marked(Method::CONNECT, Never),
            target.into(),
        ),
        Err(RequestControlError::ConnectWithoutAuthorityForm),
    );
    assert_eq!(
        IndexedHttpRequestControl::<Bytes>::connect_with_indexing_policy(
            Never,
            marked(Authority::new(b"example.com").unwrap(), Allow),
        ),
        Err(RequestControlError::ConnectWithoutPort),
    );
}

#[test]
fn indexed_responses_keep_the_status_and_the_selected_alternative() {
    type Indexed = WithIndexing<StatusCode>;
    type Combined = Sum![Indexed, Indexed];

    let status = StatusCode::new(204).unwrap();
    assert_eq!(StatusCode::response(status), status);
    assert_eq!(Indexed::response(status).indexing(), Allow);

    let mut control: Combined = <Combined as IndexedResponses<(
        Indexed,
        nitori_hetero::position::In<1>,
    )>>::response_with_indexing_policy(marked(status, Never));
    assert_eq!(control.indexing_ref().into_owned(), Sum2::V1(Never));
    let Sum2::V1(policy) = control.indexing_mut() else {
        panic!()
    };
    *policy = NoInsert;
    assert_eq!(control.indexing(), Sum2::V1(NoInsert));
    assert_eq!(control.status(), status);
    assert_eq!(control.into_plain(), Sum2::V1(status));

    assert_eq!(<Sum![StatusCode]>::response(status), Sum1::V0(status));
    assert_eq!(
        <Sum![Indexed]>::response(status).indexing(),
        Sum1::V0(Allow)
    );
}

fn marked_fields() -> FieldSection {
    [FieldLine::with_indexing_policy(
        FieldName::TE,
        FieldValue::from_static("trailers").unwrap(),
        Never,
    )]
    .into_iter()
    .collect()
}

#[test]
fn request_head_edits_only_the_control_policy() {
    struct RequestTypes<'a>(PhantomData<&'a [u8]>);

    impl<'a> HeadTypes for RequestTypes<'a> {
        type RequestControl = BorrowedMethod<'a>;
        type ResponseControl = StatusCode;
        type FieldLine = FieldLine;
    }

    fn update<'a>(
        control: &'a mut impl IndexedRequestControl<IndexingMut<'a> = &'a mut FieldIndexing>,
    ) {
        *control.indexing_mut() = NoInsert;
    }

    let input = *b"PATCH";
    let RequestTarget::Uri(target) = uri() else {
        unreachable!()
    };
    let original_fields = marked_fields();
    let mut head = RequestHead::<RequestTypes<'_>> {
        control: BorrowedMethod {
            policy: Allow,
            method: Method::new(input.as_slice()).unwrap(),
            target,
        },
        fields: original_fields.clone(),
    };

    assert!(ptr::eq(head.indexing_ref(), &head.control.policy));
    update(&mut head);
    assert_eq!(head.indexing(), NoInsert);
    assert_eq!(head.control.policy, NoInsert);
    assert!(ptr::eq(head.method().as_bytes(), input.as_slice()));
    assert_eq!(head.fields(), &original_fields);
}

#[test]
fn response_head_edits_only_the_status_policy() {
    enum ResponseTypes {}

    impl HeadTypes for ResponseTypes {
        type RequestControl = HttpRequestControl;
        type ResponseControl = WithIndexing<StatusCode>;
        type FieldLine = FieldLine;
    }

    fn update<'a>(
        control: &'a mut impl IndexedResponseControl<IndexingMut<'a> = &'a mut FieldIndexing>,
    ) -> StatusCode {
        let status = control.status();
        *control.indexing_mut() = NoInsert;
        status
    }

    let status = StatusCode::new(204).unwrap();
    let original_fields = marked_fields();
    let mut head = ResponseHead::<ResponseTypes> {
        control: marked(status, Allow),
        fields: original_fields.clone(),
    };

    assert!(ptr::eq(head.indexing_ref(), &head.control.indexing));
    assert_eq!(update(&mut head), status);
    assert_eq!(head.indexing(), NoInsert);
    assert_eq!(head.control.indexing, NoInsert);
    assert_eq!(head.status(), status);
    assert_eq!(head.fields(), &original_fields);
}
