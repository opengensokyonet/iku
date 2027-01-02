//! Reading built-in and custom field lines across chunk boundaries.

use std::ptr;

use bytes::{Buf, Bytes, buf::Chain};
use iku_semantics::{
    content_length::ContentLength,
    field::{
        Field, FieldIndexing, FieldLine, FieldLineWithoutIndexing, FieldName, FieldSection,
        FieldValue, IndexedFieldLine, IndexedFields, PlainFieldLine, PlainFields,
    },
    host::HostField,
    te::has_member_other_than_trailers,
};
use nitori_bytes::AsBuf;

type NameData = Chain<&'static [u8], &'static [u8]>;
type ValueData = Chain<Bytes, &'static [u8]>;

struct ReadOnlyLine {
    name: FieldName<NameData>,
    value: FieldValue<ValueData>,
}

impl Field for ReadOnlyLine {
    type NameData = NameData;
    type ValueData = ValueData;

    fn name(&self) -> &FieldName<Self::NameData> {
        &self.name
    }

    fn value(&self) -> &FieldValue<Self::ValueData> {
        &self.value
    }
}

fn split_line(
    [name_start, name_end]: [&'static [u8]; 2],
    [value_start, value_end]: [&'static [u8]; 2],
) -> ReadOnlyLine {
    ReadOnlyLine {
        name: FieldName::from_lowercase(name_start.chain(name_end)).unwrap(),
        value: FieldValue::new(Bytes::from_static(value_start).chain(value_end)).unwrap(),
    }
}

struct Lines;

impl PlainFields for Lines {
    type Line<N: AsBuf, V: AsBuf> = FieldLineWithoutIndexing<N, V>;
}

impl IndexedFields for Lines {
    type Line<N: AsBuf, V: AsBuf> = FieldLine<N, V>;
}

fn make_plain<P: PlainFields, N: AsBuf, V: AsBuf>(
    name: FieldName<N>,
    value: FieldValue<V>,
) -> P::Line<N, V> {
    P::Line::<N, V>::new(name, value)
}

fn make_indexed<P: IndexedFields, N: AsBuf, V: AsBuf>(
    name: FieldName<N>,
    value: FieldValue<V>,
    policy: FieldIndexing,
) -> P::Line<N, V> {
    let line = P::Line::<N, V>::with_indexing_policy(name, value, policy);
    assert_eq!(line.indexing_policy(), &policy);
    line
}

#[test]
fn built_in_lines_keep_the_supplied_fields_and_policy() {
    let ReadOnlyLine { name, value } = split_line([b"ho", b"st"], [b"exam", b"ple.org"]);
    assert_eq!(FieldIndexing::default_for(&name), FieldIndexing::Allow);
    let plain = make_plain::<Lines, _, _>(name, value);
    assert!(ptr::eq(plain.name(), &plain.name));
    assert!(ptr::eq(plain.value(), &plain.value));
    assert_eq!(plain.name, FieldName::HOST);
    assert_eq!(plain.value, FieldValue::new(b"example.org").unwrap());

    let ReadOnlyLine { name, value } = split_line([b"set-", b"cookie"], [b"id=", b"123"]);
    assert_eq!(FieldIndexing::default_for(&name), FieldIndexing::Never);
    let indexed = make_indexed::<Lines, _, _>(name, value, FieldIndexing::NoInsert);
    assert!(ptr::eq(indexed.name(), &indexed.name));
    assert!(ptr::eq(indexed.value(), &indexed.value));
    assert_eq!(indexed.name, FieldName::SET_COOKIE);
    assert_eq!(indexed.value, FieldValue::new(b"id=123").unwrap());
    assert_eq!(indexed.indexing, FieldIndexing::NoInsert);
}

#[test]
fn section_queries_read_custom_lines_in_order() {
    let fields: FieldSection<_> = [
        split_line([b"cont", b"ent-length"], [b"1", b"2"]),
        split_line([b"ho", b"st"], [b"exam", b"ple.org"]),
        split_line([b"content-", b"length"], [b"3", b"4"]),
    ]
    .into_iter()
    .collect();
    let query =
        FieldName::from_lowercase(b"content".as_slice().chain(b"-length".as_slice())).unwrap();
    assert!(fields.contains(&query));
    assert!(!fields.contains(&FieldName::COOKIE));
    let mut values = fields.get_all(&query);
    assert_eq!(values.next().unwrap(), &FieldValue::new(b"12").unwrap());
    assert_eq!(values.next().unwrap(), &FieldValue::new(b"34").unwrap());
    assert!(values.next().is_none());
}

#[test]
fn semantic_readers_handle_chunk_boundaries_on_custom_lines() {
    let mut fields: FieldSection<_> = [
        split_line([b"h", b"ost"], [b"example.org:80", b"80"]),
        split_line([b"content-", b"length"], [b"12", b"34"]),
        split_line([b"t", b"e"], [b"TrAi", b"LeRs"]),
    ]
    .into_iter()
    .collect();
    let host = HostField::from_fields(&fields).unwrap().unwrap();
    assert_eq!(host.to_field_value().as_bytes(), b"example.org:8080");
    assert_eq!(
        ContentLength::from_fields(&fields),
        Ok(Some(ContentLength::new(1234)))
    );
    assert!(!has_member_other_than_trailers(&fields));

    fields.append(split_line([b"t", b"e"], [b"trai", b"lers;q=1"]));
    assert!(has_member_other_than_trailers(&fields));
}

#[test]
fn content_length_reports_the_same_member_and_byte_at_every_split() {
    use iku_semantics::content_length::ContentLengthError;

    let input = b", 042, 42, , 4\t2";
    for split in 0..=input.len() {
        let mut fields = FieldSection::new();
        fields.append(FieldLineWithoutIndexing::new(
            FieldName::CONTENT_LENGTH,
            FieldValue::new(input[..split].chain(&input[split..])).unwrap(),
        ));
        assert_eq!(
            ContentLength::from_fields(&fields),
            Err(ContentLengthError::NotDecimal {
                member: 2,
                index: 1,
                byte: b'\t',
            }),
            "split at {split}",
        );
    }
}

#[test]
fn connection_options_match_segmented_names_without_indexing() {
    use iku_semantics::connection::remove_connection_specific;

    let mut fields = FieldSection::new();
    for (start, end, value) in [
        ("con", "nection", "X-Foo"),
        ("x-", "foo", "omit"),
        ("ho", "st", "example.org"),
    ] {
        fields.append(FieldLineWithoutIndexing::new(
            FieldName::from_lowercase(start.as_bytes().chain(end.as_bytes())).unwrap(),
            FieldValue::from_static(value).unwrap(),
        ));
    }
    remove_connection_specific(&mut fields);
    assert_eq!(fields.len(), 1);
    assert!(fields.contains(&FieldName::HOST));
}
