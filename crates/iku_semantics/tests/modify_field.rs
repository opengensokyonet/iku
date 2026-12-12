use core::{error::Error, num::ParseIntError};

use iku_semantics::field::{AppendMember, FieldDefinition, FieldName, MemberField, SetField};
use nitori_bytes::AsBuf;
use snafu::{ResultExt, Snafu, ensure};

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

struct NumberHead(Vec<String>);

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
        self.0 = value.into_iter().map(|number| number.to_string()).collect();
        Ok(())
    }
}

impl AppendMember<NumberList> for NumberHead {
    type Error = AppendNumberError;

    fn append_member(&mut self, _: NumberList, member: u8) -> Result<(), Self::Error> {
        for row in &self.0 {
            row.parse::<u8>().context(AppendNumberSnafu)?;
        }
        self.0.push(member.to_string());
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
    let mut head = NumberHead(vec!["9".into(), "8".into()]);
    let _: ReplacementLimitError = replace(&mut head, vec![4, 5, 6, 7]).unwrap_err();
    assert_eq!(head.0, ["9", "8"]);

    replace(&mut head, vec![1, 2]).unwrap();
    assert_eq!(head.0, ["1", "2"]);

    append(&mut head, 2).unwrap();
    append(&mut head, 3).unwrap();
    assert_eq!(head.0, ["1", "2", "2", "3"]);
}

#[test]
fn appending_to_a_malformed_list_preserves_its_parse_error() {
    let mut head = NumberHead(vec!["7".into(), "bad".into()]);
    let error: AppendNumberError = append(&mut head, 8).unwrap_err();
    assert_eq!(
        error.source().unwrap().downcast_ref::<ParseIntError>(),
        Some(&"bad".parse::<u8>().unwrap_err()),
    );
    assert_eq!(head.0, ["7", "bad"]);
    replace(&mut head, vec![8]).unwrap();
    assert_eq!(head.0, ["8"]);
}
