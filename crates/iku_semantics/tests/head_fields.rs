//! A field defined outside the semantics package can lend its checked value
//! through the ordinary request and response heads.

use iku_semantics::{
    content_length::{ContentLength, ContentLengthError, ContentLengthKey},
    field::{
        Field, FieldDefinition, FieldLine, FieldName, FieldSection, FieldValue, ParseField,
        ReadField,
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
}
