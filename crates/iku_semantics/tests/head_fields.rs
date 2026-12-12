//! Ordinary heads forward each operation supported by their field section.

use iku_semantics::{
    content_length::{ContentLength, ContentLengthError, ContentLengthKey},
    field::{
        AppendMember, Field, FieldDefinition, FieldLine, FieldName, FieldSection, FieldValue,
        MemberField, ParseField, ReadField, SetField,
    },
    head::{Connect, ConnectRequests, HeadTypes, RequestHead, ResponseHead},
    host::{HostFieldError, HostKey},
    status::StatusCode,
};
use iku_uri::Authority;
use nitori_bytes::AsBuf;
use snafu::Snafu;

struct ExampleKey;

#[derive(Debug, PartialEq, Eq, Snafu)]
#[snafu(display("repeated example field"))]
struct RepeatedExampleError;

impl FieldDefinition for ExampleKey {
    fn name() -> FieldName {
        FieldName::from_static("example").unwrap()
    }

    type Value<D: AsBuf> = FieldValue<D>;
    type Error = RepeatedExampleError;
}

impl<D: AsBuf> ParseField<D> for ExampleKey {
    fn parse_field(
        mut values: impl Iterator<Item = FieldValue<D>>,
    ) -> Result<Option<FieldValue<D>>, RepeatedExampleError> {
        let value = values.next();
        if values.next().is_some() {
            return Err(RepeatedExampleError);
        }
        Ok(value)
    }
}

impl<L: Field> ReadField<ExampleKey> for FieldSection<L> {
    type Data<'a>
        = &'a L::ValueData
    where
        Self: 'a;
    type Output<'a>
        = FieldValue<&'a L::ValueData>
    where
        Self: 'a;

    fn read_field(&self, _: ExampleKey) -> Result<Option<Self::Output<'_>>, RepeatedExampleError> {
        let name = ExampleKey::name();
        ExampleKey::parse_field(self.get_all(&name).map(FieldValue::from))
    }
}

enum Types {}
impl HeadTypes for Types {
    type RequestControl = Connect;
    type ResponseControl = StatusCode;
    type FieldLine = FieldLine;
}

fn line(name: FieldName, value: &'static str) -> FieldLine {
    FieldLine::with_default_indexing(name, FieldValue::from_static(value).unwrap())
}

#[test]
fn request_lends_the_stored_value_and_observes_later_changes() {
    let mut request = RequestHead::<Types> {
        control: Connect::connect(Authority::new(b"example.org:443").unwrap()).unwrap(),
        fields: [line(ExampleKey::name(), "original")].into_iter().collect(),
    };
    let value = request.read_field(ExampleKey).unwrap().unwrap();
    let stored = &request.fields().iter().next().unwrap().value;
    assert!(core::ptr::eq(value.as_bytes(), stored.as_bytes()));
    request
        .fields_mut()
        .append(line(ExampleKey::name(), "later"));
    assert_eq!(request.read_field(ExampleKey), Err(RepeatedExampleError));
    assert_eq!(request.read_field(HostKey), Ok(None));
    request.fields_mut().append(line(HostKey::name(), "a@b"));
    assert!(matches!(
        request.read_field(HostKey),
        Err(HostFieldError::InvalidAuthority { .. })
    ));
}

#[test]
fn response_checks_all_current_lines_using_each_fields_own_rules() {
    let mut response = ResponseHead::<Types> {
        control: StatusCode::new(200).unwrap(),
        fields: [line(ContentLengthKey::name(), "12")].into_iter().collect(),
    };
    assert_eq!(response.read_field(ExampleKey), Ok(None));
    assert_eq!(
        response.read_field(ContentLengthKey),
        Ok(Some(ContentLength::new(12)))
    );
    response
        .fields_mut()
        .append(line(ContentLengthKey::name(), "13"));
    assert_eq!(
        response.read_field(ContentLengthKey),
        Err(ContentLengthError::DifferentValues {
            member: 1,
            first: 12,
            second: 13
        }),
    );
    let status = response.status();
    let Ok(()) = response.set_field(ContentLengthKey, ContentLength::new(18));
    assert_eq!(response.status(), status);
    assert_eq!(
        response.read_field(ContentLengthKey),
        Ok(Some(ContentLength::new(18)))
    );
}

struct Members;

impl FieldDefinition for Members {
    fn name() -> FieldName {
        FieldName::from_static("example-members").unwrap()
    }

    type Value<D: AsBuf> = Vec<FieldValue<D>>;
    type Error = !;
}

impl MemberField for Members {
    type Member<D: AsBuf> = FieldValue<D>;
}

#[derive(Debug, PartialEq, Eq, Snafu)]
#[snafu(display("the example field already has two members"))]
struct MemberLimitError;

impl AppendMember<Members> for FieldSection {
    type Error = MemberLimitError;

    fn append_member(&mut self, _: Members, member: FieldValue) -> Result<(), Self::Error> {
        if self.get_all(&Members::name()).nth(1).is_some() {
            return Err(MemberLimitError);
        }
        self.append(FieldLine::with_default_indexing(Members::name(), member));
        Ok(())
    }
}

#[test]
fn append_needs_neither_a_reader_nor_a_setter_and_preserves_the_sections_error() {
    let mut response = ResponseHead::<Types> {
        control: StatusCode::new(200).unwrap(),
        fields: [line(Members::name(), "first")].into_iter().collect(),
    };
    let mut expected = response.clone();
    expected.fields.append(line(Members::name(), "second"));
    response
        .append_member(Members, FieldValue::from_static("second").unwrap())
        .unwrap();
    assert_eq!(response, expected);
    assert_eq!(
        response.append_member(Members, FieldValue::from_static("third").unwrap()),
        Err(MemberLimitError)
    );
    assert_eq!(response, expected);
}
