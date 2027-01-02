//! Replacing typed fields and appending list members while preserving indexing policies.

use core::{error::Error, num::ParseIntError};

use bytes::{Buf, Bytes};
use iku_semantics::{
    content_length::{ContentLength, ContentLengthKey},
    field::{
        AppendMember, FieldDefinition, FieldIndexing, FieldLine, FieldLineWithoutIndexing,
        FieldName, FieldSection, FieldValue, MemberField, ReadField, SetField, WithIndexing,
    },
    host::{HostField, HostKey},
    status::StatusCode,
};
use nitori_bytes::AsBuf;
use snafu::{ResultExt, Snafu, ensure};

#[test]
fn plain_section_replaces_even_malformed_occurrences_at_the_first_position() {
    let mut fields: FieldSection<FieldLineWithoutIndexing> = [
        ("x-before", "a"),
        ("content-length", "bad"),
        ("x-between", "b"),
        ("content-length", "17"),
        ("x-after", "c"),
    ]
    .map(|(name, text)| FieldLineWithoutIndexing {
        name: FieldName::from_static(name).unwrap(),
        value: FieldValue::from_static(text).unwrap(),
    })
    .into_iter()
    .collect();
    assert!(fields.read_field(ContentLengthKey).is_err());
    let Ok(()) = fields.set_field(ContentLengthKey, ContentLength::new(42));
    assert_eq!(
        fields.read_field(ContentLengthKey),
        Ok(Some(ContentLength::new(42)))
    );

    let host = String::from("Example.org:0443");
    let (a, b) = host.as_bytes().split_at(4);
    let Ok(()) = fields.set_field(HostKey, HostField::from_data(a.chain(b)).unwrap());
    drop(host);
    let expected = [
        ("x-before", "a"),
        ("content-length", "42"),
        ("x-between", "b"),
        ("x-after", "c"),
        ("host", "example.org:443"),
    ];
    assert!(
        fields
            .iter()
            .map(|l| (l.name.as_bytes(), l.value.as_bytes()))
            .eq(expected.map(|(n, v)| (n.as_bytes(), v.as_bytes())))
    );
    let Ok(()) = fields.set_field(HostKey, HostField::<Bytes>::Empty);
    assert_eq!(fields.read_field(HostKey), Ok(Some(HostField::Empty)));
}

#[test]
fn indexed_length_uses_the_strictest_policy_across_all_old_occurrences() {
    use FieldIndexing::{Allow, Never, NoInsert};
    let length = |text, indexing| FieldLine {
        name: FieldName::CONTENT_LENGTH,
        value: FieldValue::from_static(text).unwrap(),
        indexing,
    };
    let other = FieldLine {
        name: FieldName::COOKIE,
        value: FieldValue::from_static("a=b").unwrap(),
        indexing: Never,
    };
    for (policies, expected) in [
        ([Never, Allow, NoInsert], Never),
        ([Allow, Never, NoInsert], Never),
        ([NoInsert, Allow, Never], Never),
        ([NoInsert, Allow, Allow], NoInsert),
        ([Allow, Allow, NoInsert], NoInsert),
        ([Allow, Allow, Allow], Allow),
    ] {
        let mut fields: FieldSection = [
            length("042", policies[0]),
            other.clone(),
            length("42", policies[1]),
            length("invalid", policies[2]),
        ]
        .into_iter()
        .collect();
        let Ok(()) = fields.set_field(ContentLengthKey, ContentLength::new(43));
        assert!(fields.iter().eq([&length("43", expected), &other]));
    }
}

#[test]
fn indexed_host_defaults_once_and_keeps_an_explicit_policy_on_replacement() {
    let mut fields: FieldSection = FieldSection::new();
    let Ok(()) = fields.set_field(HostKey, HostField::<Bytes>::Empty);
    assert_eq!(fields.iter().next().unwrap().indexing, FieldIndexing::Allow);
    fields.iter_mut().next().unwrap().indexing = FieldIndexing::Never;
    let host = HostField::from_data(b"Example.".as_slice().chain(b"org:0443".as_slice())).unwrap();
    let Ok(()) = fields.set_field(HostKey, host);
    let host = HostField::from_indexed_fields(&fields).unwrap().unwrap();
    assert_eq!(host.indexing, FieldIndexing::Never);
    assert_eq!(host.value.authority().unwrap().host_bytes(), b"example.org");
}

struct NumberList;

impl FieldDefinition for NumberList {
    fn name() -> FieldName {
        FieldName::from_static("x-numbers").unwrap()
    }

    type Value<D: AsBuf> = Vec<u8>;
    type Error = ParseIntError;
}

impl MemberField for NumberList {
    type Member<D: AsBuf> = u8;
}

#[derive(Clone)]
struct NumberHead {
    status: WithIndexing<StatusCode>,
    fields: FieldSection,
}

fn head(first: &'static str, last: &'static str) -> NumberHead {
    use FieldIndexing::{Allow, Never, NoInsert};
    let fields = [
        (NumberList::name(), first, Never),
        (
            FieldName::from_static("x-other").unwrap(),
            "unchanged",
            Allow,
        ),
        (NumberList::name(), last, NoInsert),
    ]
    .map(|(name, text, indexing)| FieldLine {
        name,
        value: FieldValue::from_static(text).unwrap(),
        indexing,
    })
    .into_iter()
    .collect();
    NumberHead {
        status: WithIndexing {
            value: StatusCode::new(200).unwrap(),
            indexing: NoInsert,
        },
        fields,
    }
}

fn number_line(number: u8) -> FieldLine {
    let value = FieldValue::new(Bytes::from(number.to_string())).unwrap();
    FieldLine::with_default_indexing(NumberList::name(), value)
}

impl ReadField<NumberList> for NumberHead {
    type Data<'a> = Bytes;
    type Output<'a> = Vec<u8>;

    fn read_field(&self, _: NumberList) -> Result<Option<Vec<u8>>, ParseIntError> {
        let name = NumberList::name();
        let numbers = self
            .fields
            .get_all(&name)
            .map(|value| {
                core::str::from_utf8(value.as_bytes())
                    .expect("test lines are constructed from strings")
                    .parse::<u8>()
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok((!numbers.is_empty()).then_some(numbers))
    }
}

fn assert_unchanged(head: &NumberHead, before: &NumberHead) {
    assert_eq!(head.status, before.status);
    assert_eq!(head.fields, before.fields);
    assert_eq!(head.read_field(NumberList), before.read_field(NumberList));
}

#[derive(Debug, Snafu)]
#[snafu(display("a replacement may contain at most three numbers"))]
struct ReplacementLimitError;

#[derive(Debug, Snafu)]
#[snafu(display("cannot append to the existing number list"))]
struct AppendNumberError {
    source: ParseIntError,
}

impl SetField<NumberList> for NumberHead {
    type Error = ReplacementLimitError;

    fn set_field(&mut self, _: NumberList, value: Vec<u8>) -> Result<(), Self::Error> {
        ensure!(value.len() <= 3, ReplacementLimitSnafu);
        self.fields.remove_all(&NumberList::name());
        self.fields.extend(value.into_iter().map(number_line));
        Ok(())
    }
}

impl AppendMember<NumberList> for NumberHead {
    type Error = AppendNumberError;

    fn append_member(&mut self, _: NumberList, member: u8) -> Result<(), Self::Error> {
        self.read_field(NumberList).context(AppendNumberSnafu)?;
        self.fields.append(number_line(member));
        Ok(())
    }
}

fn replace<H: SetField<NumberList>>(head: &mut H, numbers: Vec<u8>) -> Result<(), H::Error> {
    head.set_field(NumberList, numbers)
}

fn append<H: AppendMember<NumberList>>(head: &mut H, number: u8) -> Result<(), H::Error> {
    head.append_member(NumberList, number)
}

#[test]
fn typed_edits_replace_the_list_and_append_members_in_order() {
    let mut head = head("09", "8");
    let before = head.clone();
    let _: ReplacementLimitError = replace(&mut head, vec![4, 5, 6, 7]).unwrap_err();
    assert_unchanged(&head, &before);

    replace(&mut head, vec![1, 2]).unwrap();
    assert_eq!(head.read_field(NumberList), Ok(Some(vec![1, 2])));

    append(&mut head, 2).unwrap();
    append(&mut head, 3).unwrap();
    assert_eq!(head.read_field(NumberList), Ok(Some(vec![1, 2, 2, 3])));
}

#[test]
fn appending_to_a_malformed_list_preserves_its_parse_error() {
    let mut head = head("7", "bad");
    let before = head.clone();
    let error: AppendNumberError = append(&mut head, 8).unwrap_err();
    assert_eq!(
        error.source().unwrap().downcast_ref::<ParseIntError>(),
        Some(&"bad".parse::<u8>().unwrap_err()),
    );
    assert_unchanged(&head, &before);
    replace(&mut head, vec![8]).unwrap();
    assert_eq!(head.read_field(NumberList), Ok(Some(vec![8])));
}
