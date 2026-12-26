use super::*;
use alloc::{string::ToString, vec};
use bytes::Buf;
use core::cell::Cell;
use iku_semantics::field::FieldIndexing;
use iku_structured_fields::SyntaxError;

fn name() -> FieldName {
    AvailableProtocolsKey::name()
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

fn protocol(text: &'static str) -> iku_structured_fields::String {
    iku_structured_fields::String::from_static(text).unwrap()
}

fn available(protocols: &[&'static str]) -> AvailableProtocols {
    protocols.iter().map(|&text| protocol(text)).collect()
}

fn read(lines: &[&'static str]) -> Result<Option<AvailableProtocols>, AvailableProtocolsError> {
    section(lines).read_field(AvailableProtocolsKey)
}

fn texts(protocols: &AvailableProtocols) -> Vec<&str> {
    protocols.protocols().iter().map(|p| p.as_str()).collect()
}

// reading

#[test]
fn name_is_wt_available_protocols() {
    assert_eq!(name().as_bytes(), b"wt-available-protocols");
}

#[test]
fn no_line_is_absent() {
    assert_eq!(read(&[]), Ok(None));
    assert_eq!(
        AvailableProtocolsKey::parse_field(core::iter::empty::<FieldValue>()),
        Ok(None)
    );
}

#[test]
fn a_list_of_strings_is_valid_in_order_of_preference() {
    let protocols = read(&["\"h3-proto\", \"h2-proto\", \"x\""])
        .unwrap()
        .unwrap();
    assert_eq!(texts(&protocols), ["h3-proto", "h2-proto", "x"]);
    assert_eq!(protocols, available(&["h3-proto", "h2-proto", "x"]));
}

#[test]
fn one_string_is_valid() {
    assert_eq!(read(&["\"only\""]), Ok(Some(available(&["only"]))));
}

#[test]
fn lines_are_one_list() {
    let lines = ["\"a\", \"b\"", "\"c\"", "\"d\", \"e\""];
    assert_eq!(
        read(&lines),
        Ok(Some(available(&["a", "b", "c", "d", "e"])))
    );
    assert_eq!(
        plain_section(&lines).read_field(AvailableProtocolsKey),
        Ok(Some(available(&["a", "b", "c", "d", "e"])))
    );
}

#[test]
fn duplicates_and_spelling_are_kept() {
    let protocols = read(&["\"a\", \"A\", \"a\"  ,\t\"a b\""]).unwrap().unwrap();
    assert_eq!(texts(&protocols), ["a", "A", "a", "a b"]);
}

#[test]
fn escapes_in_a_string_are_decoded() {
    let protocols = read(&["\"a\\\"b\", \"c\\\\d\""]).unwrap().unwrap();
    assert_eq!(texts(&protocols), ["a\"b", "c\\d"]);
}

// Each byte is a segment. Even a seek over a prefix must visit every
// segment in it, and all cursors over the line share the counter.
#[derive(Clone, Copy)]
struct Segments<'a> {
    bytes: &'a [u8],
    visits: &'a Cell<usize>,
}

impl AsBuf for Segments<'_> {
    type Buf<'a>
        = Self
    where
        Self: 'a;

    fn as_buf(&self) -> Self {
        *self
    }
}

impl Buf for Segments<'_> {
    fn remaining(&self) -> usize {
        self.bytes.len()
    }

    fn chunk(&self) -> &[u8] {
        &self.bytes[..self.bytes.len().min(1)]
    }

    fn advance(&mut self, count: usize) {
        for _ in 0..count {
            self.bytes = &self.bytes[1..];
            self.visits.set(self.visits.get() + 1);
        }
    }
}

fn read_segments(
    bytes: &[u8],
    visits: &Cell<usize>,
) -> Result<Option<AvailableProtocols>, AvailableProtocolsError> {
    let mut fields = FieldSection::new();
    let value = FieldValue::new(Segments { bytes, visits }).unwrap();
    fields.append(FieldLine::with_default_indexing(name(), value));
    visits.set(0); // Exclude field value validation.
    fields.read_field(AvailableProtocolsKey)
}

#[test]
fn segment_visits_grow_linearly_with_the_number_of_members() {
    fn visits(members: usize) -> usize {
        let mut line = b"\"p\",".repeat(members);
        line.pop();
        let count = Cell::new(0);
        let protocols = read_segments(&line, &count).unwrap().unwrap();
        assert_eq!(protocols.protocols().len(), members);
        assert!(count.get() >= line.len());
        count.get()
    }

    let short = visits(128);
    let long = visits(256);
    assert!(long <= short * 5 / 2, "{short} -> {long} visits");
}

#[test]
fn quoted_strings_and_late_errors_cross_segments() {
    let visits = Cell::new(0);
    assert_eq!(
        read_segments(br#""a\"b", "c""#, &visits),
        Ok(Some(available(&["a\"b", "c"])))
    );
    assert_eq!(
        read_segments(br#""a\"b", "c"#, &visits),
        Err(AvailableProtocolsError::NotList {
            source: FieldLinesError::Syntax {
                line: 0,
                source: SyntaxError::UnclosedString { index: 8 },
            },
        })
    );
}

#[test]
fn parameters_are_ignored() {
    let protocols = read(&["\"a\";q=1, \"b\";x;y=\"z\", \"c\";flag=?0"])
        .unwrap()
        .unwrap();
    assert_eq!(texts(&protocols), ["a", "b", "c"]);
    assert_eq!(protocols, available(&["a", "b", "c"]));
}

#[test]
fn an_empty_line_is_the_empty_list() {
    let protocols = read(&[""]).unwrap().unwrap();
    assert!(protocols.protocols().is_empty());
    assert_eq!(protocols, AvailableProtocols::default());
}

#[test]
fn a_member_that_is_not_a_string_is_invalid() {
    let cases = [
        "token",
        "1",
        "-5",
        "1.5",
        "?1",
        "?0",
        ":AQID:",
        "@1659578233",
        "%\"display\"",
        "(\"a\" \"b\")",
        "()",
    ];
    for text in cases {
        let line: &'static str = text;
        assert_eq!(
            read(&[line]),
            Err(AvailableProtocolsError::MemberNotString { member: 0 }),
            "{text}"
        );
    }
}

#[test]
fn the_invalid_member_is_counted_over_all_lines() {
    assert_eq!(
        read(&["\"a\", \"b\"", "\"c\", 3, \"d\""]),
        Err(AvailableProtocolsError::MemberNotString { member: 3 })
    );
    assert_eq!(
        read(&["\"a\"", "(\"b\")"]),
        Err(AvailableProtocolsError::MemberNotString { member: 1 })
    );
}

#[test]
fn one_invalid_member_makes_the_whole_field_invalid() {
    assert!(read(&["\"a\", \"b\", c, \"d\""]).is_err());
}

#[test]
fn a_field_that_is_not_a_list_is_invalid() {
    let cases = [
        (
            vec!["\"a\","],
            FieldLinesError::Syntax {
                line: 0,
                source: SyntaxError::TrailingComma { index: 4 },
            },
        ),
        (
            vec!["\"a\" \"b\""],
            FieldLinesError::Syntax {
                line: 0,
                source: SyntaxError::ExpectedComma { index: 4 },
            },
        ),
        (
            vec!["\"a"],
            FieldLinesError::Syntax {
                line: 0,
                source: SyntaxError::UnclosedString { index: 0 },
            },
        ),
        (vec!["\"a\"", ""], FieldLinesError::EmptyLine { line: 1 }),
        (vec!["", "\"a\""], FieldLinesError::EmptyLine { line: 0 }),
    ];
    for (lines, source) in cases {
        assert_eq!(
            read(&lines),
            Err(AvailableProtocolsError::NotList { source }),
            "{lines:?}"
        );
    }
}

#[test]
fn a_member_split_over_two_lines_is_invalid() {
    assert!(matches!(
        read(&["\"a", "b\""]),
        Err(AvailableProtocolsError::NotList { .. })
    ));
}

#[test]
fn a_syntax_error_after_a_non_string_member_is_not_reported_first() {
    // The first failure in order is the one reported.
    assert_eq!(
        read(&["1, \"a\" \"b\""]),
        Err(AvailableProtocolsError::MemberNotString { member: 0 })
    );
}

#[test]
fn only_the_field_lines_of_the_name_are_read() {
    let mut fields = section(&["\"a\""]);
    fields.append(FieldLine::with_default_indexing(
        FieldName::from_static("x-other").unwrap(),
        value("not a list"),
    ));
    fields.append(FieldLine::with_default_indexing(name(), value("\"b\"")));
    assert_eq!(
        fields.read_field(AvailableProtocolsKey),
        Ok(Some(available(&["a", "b"])))
    );
}

#[test]
fn parse_field_keeps_the_storage_of_the_input() {
    let text = alloc::string::String::from("\"a\", \"b\"");
    let line = FieldValue::new(text.as_bytes()).unwrap();
    assert_eq!(
        AvailableProtocolsKey::parse_field(core::iter::once(line)),
        Ok(Some(available(&["a", "b"])))
    );
}

#[test]
fn error_display() {
    assert_eq!(
        read(&["\"a\","]).unwrap_err().to_string(),
        "the lines are not a structured field list"
    );
    assert_eq!(
        read(&["\"a\", 1"]).unwrap_err().to_string(),
        "member 1 of the list is not a string"
    );
}

// the value

#[test]
fn field_value_is_a_list_of_strings_without_parameters() {
    assert_eq!(
        available(&["a", "b c"])
            .to_field_value()
            .unwrap()
            .as_bytes(),
        b"\"a\", \"b c\""
    );
    assert_eq!(
        available(&["only"]).to_field_value().unwrap().as_bytes(),
        b"\"only\""
    );
}

#[test]
fn field_value_escapes_quotes_and_backslashes() {
    let protocols = available(&["a\"b", "c\\d"]);
    let written = protocols.to_field_value().unwrap();
    assert_eq!(written.as_bytes(), b"\"a\\\"b\", \"c\\\\d\"");
    assert_eq!(
        AvailableProtocolsKey::parse_field(core::iter::once(written)),
        Ok(Some(protocols))
    );
}

#[test]
fn empty_list_has_no_field_value() {
    assert_eq!(AvailableProtocols::default().to_field_value(), None);
    assert_eq!(available(&[]).to_field_value(), None);
}

#[test]
fn the_value_holds_its_protocols() {
    let protocols = AvailableProtocols::from(vec![protocol("a"), protocol("b")]);
    assert_eq!(protocols.protocols(), [protocol("a"), protocol("b")]);
    assert_eq!(protocols.into_protocols(), [protocol("a"), protocol("b")]);
}

// setting

#[test]
fn set_writes_one_line_that_reads_back() {
    let mut fields = FieldSection::<FieldLine>::new();
    let Ok(()) = fields.set_field(AvailableProtocolsKey, available(&["h3", "h2"]));
    assert_eq!(fields.len(), 1);
    let line = fields.iter().next().unwrap();
    assert_eq!(line.name, name());
    assert_eq!(line.value.as_bytes(), b"\"h3\", \"h2\"");
    assert_eq!(line.indexing, FieldIndexing::Allow);
    assert_eq!(
        fields.read_field(AvailableProtocolsKey),
        Ok(Some(available(&["h3", "h2"])))
    );
}

#[test]
fn set_on_a_plain_section_writes_one_line() {
    let mut fields = FieldSection::<FieldLineWithoutIndexing>::new();
    let Ok(()) = fields.set_field(AvailableProtocolsKey, available(&["h3"]));
    assert_eq!(fields.len(), 1);
    assert_eq!(
        fields.read_field(AvailableProtocolsKey),
        Ok(Some(available(&["h3"])))
    );
}

#[test]
fn set_replaces_all_the_lines_at_the_first_one() {
    let mut fields = FieldSection::<FieldLine>::new();
    for (n, v) in [
        ("x-before", "1"),
        ("wt-available-protocols", "\"old\""),
        ("x-between", "2"),
        ("wt-available-protocols", "\"older\", bad"),
    ] {
        fields.append(FieldLine::with_default_indexing(
            FieldName::from_static(n).unwrap(),
            value(v),
        ));
    }
    assert!(fields.read_field(AvailableProtocolsKey).is_err());
    let Ok(()) = fields.set_field(AvailableProtocolsKey, available(&["new"]));
    let rows: Vec<_> = fields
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
            (b"wt-available-protocols".to_vec(), b"\"new\"".to_vec()),
            (b"x-between".to_vec(), b"2".to_vec()),
        ]
    );
}

#[test]
fn set_keeps_the_strictest_indexing_policy_of_the_old_lines() {
    let mut fields = FieldSection::<FieldLine>::new();
    for indexing in [FieldIndexing::Allow, FieldIndexing::NoInsert] {
        fields.append(FieldLine {
            name: name(),
            value: value("\"old\""),
            indexing,
        });
    }
    let Ok(()) = fields.set_field(AvailableProtocolsKey, available(&["new"]));
    assert_eq!(fields.len(), 1);
    assert_eq!(
        fields.iter().next().unwrap().indexing,
        FieldIndexing::NoInsert
    );
}

#[test]
fn set_an_empty_list_removes_the_field() {
    let mut fields = section(&["\"a\"", "\"b\""]);
    fields.append(FieldLine::with_default_indexing(
        FieldName::from_static("x-other").unwrap(),
        value("1"),
    ));
    let Ok(()) = fields.set_field(AvailableProtocolsKey, AvailableProtocols::default());
    assert_eq!(fields.len(), 1);
    assert_eq!(fields.read_field(AvailableProtocolsKey), Ok(None));
}
