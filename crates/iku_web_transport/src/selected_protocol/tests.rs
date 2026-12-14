use super::*;
use alloc::string::ToString;
use iku_semantics::field::FieldIndexing;
use iku_structured_fields::SyntaxError;

fn name() -> FieldName {
    SelectedProtocolKey::name()
}

fn value(text: &'static str) -> FieldValue {
    FieldValue::from_static(text).unwrap()
}

fn section(lines: &[&'static str]) -> FieldSection<FieldLine> {
    let mut fields = FieldSection::new();
    for line in lines {
        fields.append(FieldLine::with_default_indexing(name(), value(line)));
    }
    fields
}

fn plain_section(lines: &[&'static str]) -> FieldSection<FieldLineWithoutIndexing> {
    let mut fields = FieldSection::new();
    for line in lines {
        fields.append(FieldLineWithoutIndexing {
            name: name(),
            value: value(line),
        });
    }
    fields
}

fn selected(text: &'static str) -> SelectedProtocol {
    SelectedProtocol::new(iku_structured_fields::String::from_static(text).unwrap())
}

fn read(lines: &[&'static str]) -> Result<Option<SelectedProtocol>, SelectedProtocolError> {
    section(lines).read_field(SelectedProtocolKey)
}

// reading

#[test]
fn name_is_wt_protocol() {
    assert_eq!(name().as_bytes(), b"wt-protocol");
}

#[test]
fn no_line_is_absent() {
    assert_eq!(read(&[]), Ok(None));
    assert_eq!(
        SelectedProtocolKey::parse_field(core::iter::empty::<FieldValue>()),
        Ok(None)
    );
}

#[test]
fn a_string_is_valid() {
    assert_eq!(read(&["\"h3-proto\""]), Ok(Some(selected("h3-proto"))));
    assert_eq!(
        plain_section(&["\"h3-proto\""]).read_field(SelectedProtocolKey),
        Ok(Some(selected("h3-proto")))
    );
    assert_eq!(read(&["\"\""]), Ok(Some(selected(""))));
    assert_eq!(read(&["\"a b\""]), Ok(Some(selected("a b"))));
}

#[test]
fn escapes_in_the_string_are_decoded() {
    let protocol = read(&["\"a\\\"b\\\\c\""]).unwrap().unwrap();
    assert_eq!(protocol.protocol().as_str(), "a\"b\\c");
}

#[test]
fn parameters_are_ignored() {
    assert_eq!(read(&["\"a\";q=1;x"]), Ok(Some(selected("a"))));
    assert_eq!(read(&["\"a\"; flag=?0; s=\"t\""]), Ok(Some(selected("a"))));
}

#[test]
fn an_item_that_is_not_a_string_is_invalid() {
    for text in [
        "token",
        "1",
        "-5",
        "1.5",
        "?1",
        ":AQID:",
        "@1659578233",
        "%\"d\"",
    ] {
        assert_eq!(
            read(&[text]),
            Err(SelectedProtocolError::NotString),
            "{text}"
        );
    }
}

#[test]
fn several_lines_are_not_one_item() {
    let error = SelectedProtocolError::NotItem {
        source: ItemFieldError::SeveralLines,
    };
    assert_eq!(read(&["\"a\"", "\"b\""]), Err(error));
    assert_eq!(read(&["\"a\"", "\"a\""]), Err(error));
    assert_eq!(read(&["1", "\"b\""]), Err(error));
    assert_eq!(read(&["", "\"b\""]), Err(error));
}

#[test]
fn a_list_is_not_an_item() {
    let error = read(&["\"a\", \"b\""]).unwrap_err();
    assert_eq!(
        error,
        SelectedProtocolError::NotItem {
            source: ItemFieldError::Syntax {
                source: SyntaxError::TrailingCharacters { index: 3 }
            }
        }
    );
}

#[test]
fn a_line_that_is_not_an_item_is_invalid() {
    for text in ["", "\"a", "(\"a\")", "\"a\" \"b\"", "\"a\","] {
        assert!(
            matches!(read(&[text]), Err(SelectedProtocolError::NotItem { .. })),
            "{text:?}"
        );
    }
}

#[test]
fn only_the_field_lines_of_the_name_are_read() {
    let mut fields = section(&["\"a\""]);
    fields.append(FieldLine::with_default_indexing(
        FieldName::from_static("x-other").unwrap(),
        value("\"b\""),
    ));
    assert_eq!(
        fields.read_field(SelectedProtocolKey),
        Ok(Some(selected("a")))
    );
}

#[test]
fn parse_field_keeps_the_storage_of_the_input() {
    let text = alloc::string::String::from("\"a\";p=1");
    let line = FieldValue::new(text.as_bytes()).unwrap();
    assert_eq!(
        SelectedProtocolKey::parse_field(core::iter::once(line)),
        Ok(Some(selected("a")))
    );
}

#[test]
fn error_display() {
    assert_eq!(
        read(&["1"]).unwrap_err().to_string(),
        "the item is not a string"
    );
    assert_eq!(
        read(&["\"a\"", "\"b\""]).unwrap_err().to_string(),
        "the lines are not one structured field item"
    );
}

// the value

#[test]
fn field_value_is_a_string_without_parameters() {
    assert_eq!(selected("a b").to_field_value().as_bytes(), b"\"a b\"");
    assert_eq!(selected("").to_field_value().as_bytes(), b"\"\"");
}

#[test]
fn field_value_escapes_quotes_and_backslashes() {
    let protocol = selected("a\"b\\c");
    let written = protocol.to_field_value();
    assert_eq!(written.as_bytes(), b"\"a\\\"b\\\\c\"");
    assert_eq!(
        SelectedProtocolKey::parse_field(core::iter::once(written)),
        Ok(Some(protocol))
    );
}

#[test]
fn the_value_holds_its_protocol() {
    let protocol = iku_structured_fields::String::from_static("p").unwrap();
    let selected = SelectedProtocol::from(protocol.clone());
    assert_eq!(selected.protocol(), &protocol);
    assert_eq!(selected.into_protocol(), protocol);
}

// setting

#[test]
fn set_writes_one_line_that_reads_back() {
    let mut fields = FieldSection::<FieldLine>::new();
    let Ok(()) = fields.set_field(SelectedProtocolKey, selected("h3"));
    assert_eq!(fields.len(), 1);
    let line = fields.iter().next().unwrap();
    assert_eq!(line.name, name());
    assert_eq!(line.value.as_bytes(), b"\"h3\"");
    assert_eq!(line.indexing, FieldIndexing::Allow);
    assert_eq!(
        fields.read_field(SelectedProtocolKey),
        Ok(Some(selected("h3")))
    );
}

#[test]
fn set_on_a_plain_section_writes_one_line() {
    let mut fields = FieldSection::<FieldLineWithoutIndexing>::new();
    let Ok(()) = fields.set_field(SelectedProtocolKey, selected("h3"));
    assert_eq!(fields.len(), 1);
    assert_eq!(
        fields.read_field(SelectedProtocolKey),
        Ok(Some(selected("h3")))
    );
}

#[test]
fn set_replaces_even_invalid_lines_at_the_first_one() {
    let mut fields = FieldSection::<FieldLine>::new();
    for (n, v) in [
        ("x-before", "1"),
        ("wt-protocol", "1"),
        ("x-between", "2"),
        ("wt-protocol", "\"b\""),
    ] {
        fields.append(FieldLine::with_default_indexing(
            FieldName::from_static(n).unwrap(),
            value(v),
        ));
    }
    assert!(fields.read_field(SelectedProtocolKey).is_err());
    let Ok(()) = fields.set_field(SelectedProtocolKey, selected("new"));
    let rows: alloc::vec::Vec<_> = fields
        .iter()
        .map(|line| {
            (
                line.name.as_bytes().to_vec(),
                line.value.as_bytes().to_vec(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (b"x-before".to_vec(), b"1".to_vec()),
            (b"wt-protocol".to_vec(), b"\"new\"".to_vec()),
            (b"x-between".to_vec(), b"2".to_vec()),
        ]
    );
}

#[test]
fn set_keeps_the_strictest_indexing_policy_of_the_old_lines() {
    let mut fields = FieldSection::<FieldLine>::new();
    for indexing in [FieldIndexing::NoInsert, FieldIndexing::Never] {
        fields.append(FieldLine {
            name: name(),
            value: value("\"old\""),
            indexing,
        });
    }
    let Ok(()) = fields.set_field(SelectedProtocolKey, selected("new"));
    assert_eq!(fields.len(), 1);
    assert_eq!(fields.iter().next().unwrap().indexing, FieldIndexing::Never);
}
