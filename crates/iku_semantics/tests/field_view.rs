//! Borrowed views of field names, values and indexing policies.

use core::{cell::Cell, ptr};

use bytes::{Buf, Bytes, buf::Chain};
use iku_semantics::field::{
    Field, FieldIndexing, FieldLine, FieldLineWithoutIndexing, FieldName, FieldValue, FieldView,
    IndexedFieldView, PlainFieldLine,
};
use nitori_bytes::AsBuf;

fn borrowed_fields<L: Field + ?Sized>(
    line: &L,
) -> (FieldName<&L::NameData>, FieldValue<&L::ValueData>) {
    (FieldView::name(&line), FieldView::value(&line))
}

#[test]
fn built_in_lines_borrow_their_checked_fields() {
    fn check<L: Field<NameData = Bytes, ValueData = Bytes>>(line: &L) {
        // With both traits in scope a stored line still lends its wrappers.
        let stored_name: &FieldName = line.name();
        let stored_value: &FieldValue = line.value();
        let (name, value) = borrowed_fields(line);
        assert_eq!(name, FieldName::HOST);
        assert_eq!(value.as_bytes(), b"example.org");
        assert!(ptr::eq(name.as_bytes(), stored_name.as_bytes()));
        assert!(ptr::eq(value.as_bytes(), stored_value.as_bytes()));
    }

    let name = FieldName::HOST;
    let value = FieldValue::from_static("example.org").unwrap();
    check(&FieldLine {
        name: name.clone(),
        value: value.clone(),
        indexing: FieldIndexing::Never,
    });
    check(&FieldLineWithoutIndexing::new(name, value));
}

struct CountedChunks<'a> {
    first: &'a [u8],
    last: &'a [u8],
    reads: &'a Cell<usize>,
}

impl AsBuf for CountedChunks<'_> {
    type Buf<'a>
        = Chain<&'a [u8], &'a [u8]>
    where
        Self: 'a;

    fn as_buf(&self) -> Self::Buf<'_> {
        self.reads.set(self.reads.get() + 1);
        self.first.chain(self.last)
    }
}

fn assert_borrowed_chunks(mut cursor: impl Buf, first: &[u8], last: &[u8]) {
    assert!(ptr::eq(cursor.chunk(), first));
    cursor.advance(first.len());
    assert!(ptr::eq(cursor.chunk(), last));
    cursor.advance(last.len());
    assert!(!cursor.has_remaining());
}

#[test]
fn borrowing_segmented_fields_neither_reads_nor_clones_the_storage() {
    let name_bytes = *b"content-length";
    let value_bytes = *b"1234";
    let (name_first, name_last) = name_bytes.split_at(8);
    let (value_first, value_last) = value_bytes.split_at(1);
    let name_reads = Cell::new(0);
    let value_reads = Cell::new(0);
    let line = FieldLineWithoutIndexing::new(
        FieldName::from_lowercase(CountedChunks {
            first: name_first,
            last: name_last,
            reads: &name_reads,
        })
        .unwrap(),
        FieldValue::new(CountedChunks {
            first: value_first,
            last: value_last,
            reads: &value_reads,
        })
        .unwrap(),
    );
    let initial_reads = (name_reads.get(), value_reads.get());

    let direct_name = FieldName::from(Field::name(&line));
    let direct_value = FieldValue::from(Field::value(&line));
    let (name, value) = borrowed_fields(&line);
    assert_eq!((name_reads.get(), value_reads.get()), initial_reads);

    assert_borrowed_chunks(name.as_buf(), name_first, name_last);
    assert_borrowed_chunks(value.as_buf(), value_first, value_last);
    assert_eq!(name_reads.get(), initial_reads.0 + 1);
    assert_eq!(value_reads.get(), initial_reads.1 + 1);
    assert!(ptr::eq(name.into_bytes(), direct_name.into_bytes()));
    assert!(ptr::eq(value.into_bytes(), direct_value.into_bytes()));
}

struct ScratchLine {
    name: [u8; 14],
    value: [u8; 2],
}

impl FieldView for ScratchLine {
    type NameData<'a> = &'a [u8];
    type ValueData<'a> = &'a [u8];

    fn name(&self) -> FieldName<Self::NameData<'_>> {
        FieldName::from_lowercase(self.name.as_slice()).unwrap()
    }

    fn value(&self) -> FieldValue<Self::ValueData<'_>> {
        FieldValue::new(self.value.as_slice()).unwrap()
    }
}

#[test]
fn an_external_view_can_construct_checked_fields_from_scratch_storage() {
    fn check(line: &impl FieldView, expected: &[u8]) {
        assert_eq!(line.name(), FieldName::CONTENT_LENGTH);
        assert_eq!(line.value(), FieldValue::new(expected).unwrap());
    }

    let mut line = ScratchLine {
        name: *b"content-length",
        value: *b"12",
    };
    check(&line, b"12");
    let name = line.name();
    let value = line.value();
    assert!(ptr::eq(name.as_bytes(), line.name.as_slice()));
    assert!(ptr::eq(value.as_bytes(), line.value.as_slice()));

    line.value = *b"42";
    check(&line, b"42");
}

fn cookie_policy(view: impl IndexedFieldView) -> FieldIndexing {
    assert_eq!(view.name(), FieldName::COOKIE);
    assert_eq!(view.value(), FieldValue::from_static("a=1").unwrap());
    view.indexing()
}

#[test]
fn identical_lines_keep_their_individual_policies() {
    use FieldIndexing::{Allow, Never, NoInsert};
    let lines = [Never, Allow, NoInsert].map(|indexing| FieldLine {
        name: FieldName::COOKIE,
        value: FieldValue::from_static("a=1").unwrap(),
        indexing,
    });
    assert_eq!(
        lines.each_ref().map(cookie_policy),
        [Never, Allow, NoInsert]
    );
}

struct Packed<'a> {
    line: &'a FieldLineWithoutIndexing,
    policies: &'a u8,
    position: u8,
}

impl FieldView for Packed<'_> {
    type NameData<'a>
        = &'a Bytes
    where
        Self: 'a;
    type ValueData<'a>
        = &'a Bytes
    where
        Self: 'a;

    fn name(&self) -> FieldName<Self::NameData<'_>> {
        (&self.line.name).into()
    }

    fn value(&self) -> FieldValue<Self::ValueData<'_>> {
        (&self.line.value).into()
    }
}

impl IndexedFieldView for Packed<'_> {
    fn indexing(&self) -> FieldIndexing {
        match (self.policies >> (self.position * 2)) & 0b11 {
            0 => FieldIndexing::Allow,
            1 => FieldIndexing::NoInsert,
            2 => FieldIndexing::Never,
            _ => unreachable!(),
        }
    }
}

#[test]
fn a_view_can_read_a_policy_from_packed_storage() {
    let line =
        FieldLineWithoutIndexing::new(FieldName::COOKIE, FieldValue::from_static("a=1").unwrap());
    let policies = 0b00_01_10;
    let actual = [0, 1, 2].map(|position| {
        cookie_policy(Packed {
            line: &line,
            policies: &policies,
            position,
        })
    });
    assert_eq!(
        actual,
        [
            FieldIndexing::Never,
            FieldIndexing::NoInsert,
            FieldIndexing::Allow
        ]
    );
}
