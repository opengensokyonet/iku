use super::*;
use crate::field::{FieldIndexing, FieldLineWithoutIndexing};
use core::cell::Cell;

struct Storage<'a> {
    data: Vec<u8>,
    joins: &'a Cell<usize>,
}

impl AsBuf for Storage<'_> {
    type Buf<'a>
        = &'a [u8]
    where
        Self: 'a;
    fn as_buf(&self) -> Self::Buf<'_> {
        &self.data
    }
}

impl Join<'static> for Storage<'_> {
    fn join(self, sep: &'static [u8], others: impl IntoIterator<Item = Self>) -> Self {
        self.joins.set(self.joins.get() + 1);
        Self {
            data: self.data.join(sep, others.into_iter().map(|v| v.data)),
            joins: self.joins,
        }
    }
}

struct Source<'a>(FieldLine<&'a [u8], Storage<'a>>);
impl<'a> Field for Source<'a> {
    type NameData = &'a [u8];
    type ValueData = Storage<'a>;
    fn name(&self) -> &FieldName<Self::NameData> {
        &self.0.name
    }
    fn value(&self) -> &FieldValue<Self::ValueData> {
        &self.0.value
    }
}
impl<'a> IndexedFieldLine for Source<'a> {
    fn with_indexing_policy(
        name: FieldName<Self::NameData>,
        value: FieldValue<Self::ValueData>,
        indexing: FieldIndexing,
    ) -> Self {
        Self(FieldLine {
            name,
            value,
            indexing,
        })
    }
    fn indexing_policy(&self) -> &FieldIndexing {
        &self.0.indexing
    }
}
impl<'a> From<Source<'a>> for FieldLine<&'a [u8], Storage<'a>> {
    fn from(s: Source<'a>) -> Self {
        s.0
    }
}

#[test]
fn moves_non_clone_storage_and_joins_only_repeated_cookies() {
    let calls = Cell::new(0);
    let line = |name: &'static [u8], data: &[u8]| {
        Source::with_indexing_policy(
            FieldName::from_lowercase(name).unwrap(),
            FieldValue::new(Storage {
                data: data.to_vec(),
                joins: &calls,
            })
            .unwrap(),
            FieldIndexing::Never,
        )
    };
    let other = line(b"other", b"keep");
    let old_address = other.value().as_buf().as_ptr();
    let lines = [
        line(b"x", b"0"),
        line(b"cookie", b"a=1"),
        other,
        line(b"cookie", b""),
        line(b"cookie", b"b=2"),
        line(b"set-cookie", b"c=3"),
    ];
    let out: FieldSection<FieldLineWithoutIndexing<_, _>> =
        fields(lines.into_iter().collect()).unwrap();
    let values: Vec<_> = out.iter().map(|line| line.value.as_buf()).collect();
    assert_eq!(values, [&b"0"[..], b"a=1; ; b=2", b"keep", b"c=3"]);
    assert_eq!(values[2].as_ptr(), old_address);
    assert_eq!(calls.get(), 1);
    let single = [line(b"cookie", b""), line(b"other", b"keep")];
    let out: FieldSection<FieldLineWithoutIndexing<_, _>> =
        fields(single.into_iter().collect()).unwrap();
    assert_eq!(out.len(), 2);
    assert_eq!(calls.get(), 1);
}

#[test]
fn trailing_empty_cookie_preserves_the_field_value_error() {
    let lines = ["a=1", ""].map(|value| {
        FieldLine::with_default_indexing(FieldName::COOKIE, FieldValue::from_static(value).unwrap())
    });
    let result: Result<FieldSection<FieldLineWithoutIndexing>, _> =
        fields(lines.into_iter().collect());
    assert_eq!(
        result.unwrap_err().source,
        FieldValueError::TrailingWhitespace
    );
}

#[test]
fn only_cookie_lines_are_joined_in_their_first_position() {
    let input = [
        (FieldName::SET_COOKIE, "x=1"),
        (FieldName::COOKIE, ""),
        (FieldName::SET_COOKIE, "y=2"),
        (FieldName::COOKIE, "b=2"),
        (FieldName::HOST, "example.org"),
    ]
    .map(|(name, value)| {
        FieldLine::with_default_indexing(name, FieldValue::from_static(value).unwrap())
    });
    let plain: FieldSection<FieldLineWithoutIndexing> =
        fields(input.into_iter().collect()).unwrap();
    let actual: Vec<_> = plain
        .iter()
        .map(|line| (line.name.as_bytes(), line.value.as_bytes()))
        .collect();
    assert_eq!(
        actual,
        [
            (b"set-cookie".as_slice(), b"x=1".as_slice()),
            (b"cookie", b"; b=2"),
            (b"set-cookie", b"y=2"),
            (b"host", b"example.org"),
        ]
    );
}
