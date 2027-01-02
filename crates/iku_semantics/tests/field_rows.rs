//! Borrowing field rows in order, with and without indexing policies.

use core::{marker::PhantomData, ptr, slice};

use bytes::{Buf, buf::Chain};
use iku_semantics::{
    field::{
        FieldIndexing, FieldLine, FieldLineWithoutIndexing, FieldName, FieldRows, FieldSection,
        FieldValue, FieldView, FieldsView, IndexedFieldRows, IndexedFieldView, IndexedFieldsView,
        Matching, PlainFieldLine,
    },
    head::{Connect, ConnectRequests, HeadTypes, RequestHead, ResponseHead},
    status::StatusCode,
};
use iku_uri::Authority;
use nitori_bytes::AsBuf;
use nitori_iter::{FromIter, LendNext};

use FieldIndexing::{Allow, Never, NoInsert};

type Segments<'a> = Chain<&'a [u8], &'a [u8]>;
type Stored<'a> = FieldLine<Segments<'a>, Segments<'a>>;

fn segments(text: &str) -> Segments<'_> {
    let (first, last) = text.as_bytes().split_at(text.len() / 2);
    first.chain(last)
}

fn stored_lines<'a>(cookie: &'a str, value: &'a str) -> [Stored<'a>; 3] {
    [
        (cookie, value, Never),
        ("x-other", "open", Allow),
        (cookie, value, NoInsert),
    ]
    .map(|(name, value, indexing)| FieldLine {
        name: FieldName::from_lowercase(segments(name)).unwrap(),
        value: FieldValue::new(segments(value)).unwrap(),
        indexing,
    })
}

fn assert_line(row: &impl FieldView, name: &str, value: &str) {
    assert_eq!(
        row.name(),
        FieldName::from_lowercase(name.as_bytes()).unwrap()
    );
    assert_eq!(row.value(), FieldValue::new(value.as_bytes()).unwrap());
}

fn assert_indexed_line(
    row: impl IndexedFieldView,
    name: &str,
    value: &str,
    indexing: FieldIndexing,
) {
    assert_line(&row, name, value);
    assert_eq!(row.indexing(), indexing);
}

fn assert_plain_rows(fields: &impl FieldsView) {
    let mut rows = fields.rows();
    for (name, value) in [("cookie", "a=1"), ("x-other", "open"), ("cookie", "a=1")] {
        assert_line(&rows.next().unwrap(), name, value);
    }
    assert!(rows.next().is_none());

    let name = *b"cookie";
    let key = FieldName::from_lowercase((&name[..2]).chain(&name[2..])).unwrap();
    let mut matches = fields.matching(&key);
    assert_line(&matches.next().unwrap(), "cookie", "a=1");
    assert_line(&matches.next().unwrap(), "cookie", "a=1");
    assert!(matches.next().is_none());
    let missing = FieldName::from_static("x-absent").unwrap();
    assert!(fields.matching(&missing).next().is_none());
}

fn assert_cookie_policies(fields: &impl IndexedFieldsView) {
    let mut rows = fields.indexed_rows();
    assert_indexed_line(rows.next_indexed().unwrap(), "cookie", "a=1", Never);
    assert_line(&rows.next().unwrap(), "x-other", "open");
    assert_indexed_line(rows.next_indexed().unwrap(), "cookie", "a=1", NoInsert);
    assert!(rows.next().is_none());

    let name = *b"cookie";
    let key = FieldName::from_lowercase((&name[..2]).chain(&name[2..])).unwrap();
    let mut matches = fields.matching_indexed(&key);
    assert_indexed_line(matches.next_indexed().unwrap(), "cookie", "a=1", Never);
    assert_indexed_line(matches.next_indexed().unwrap(), "cookie", "a=1", NoInsert);
    assert!(matches.next().is_none());
    let missing = FieldName::from_static("x-absent").unwrap();
    assert!(fields.matching_indexed(&missing).next_indexed().is_none());
}

#[test]
fn built_in_sections_lend_rows_in_order_with_or_without_policies() {
    let cookie = String::from("cookie");
    let value = String::from("a=1");
    let plain: FieldSection<_> = stored_lines(&cookie, &value)
        .map(|row| FieldLineWithoutIndexing::new(row.name, row.value))
        .into_iter()
        .collect();
    assert_plain_rows(&plain);
    let key = FieldName::from_lowercase((&cookie.as_bytes()[..2]).chain(&cookie.as_bytes()[2..]))
        .unwrap();
    let mut matches = plain.matching(&key);
    let first_match = matches.next().unwrap();
    let name = first_match.name();
    let data = first_match.value();
    assert!(ptr::eq(name.as_buf().chunk(), &cookie.as_bytes()[..3]));
    assert!(ptr::eq(data.as_buf().chunk(), &value.as_bytes()[..1]));
    let marked: FieldSection<_> = stored_lines(&cookie, &value).into_iter().collect();
    assert_plain_rows(&marked);
    assert_cookie_policies(&marked);
}

enum Step<'a> {
    Stored(&'a Stored<'a>),
    Staged([u8; 2], FieldIndexing),
}

struct MixedRows<'a> {
    steps: slice::Iter<'a, Step<'a>>,
    scratch: [u8; 2],
}

enum MixedRow<'step, 'stored> {
    Stored(&'stored Stored<'stored>),
    Staged {
        name: FieldName<Segments<'static>>,
        value: FieldValue<Segments<'step>>,
        indexing: FieldIndexing,
    },
}

impl FieldView for MixedRow<'_, '_> {
    type NameData<'a>
        = &'a Segments<'a>
    where
        Self: 'a;
    type ValueData<'a>
        = &'a Segments<'a>
    where
        Self: 'a;

    fn name(&self) -> FieldName<Self::NameData<'_>> {
        match self {
            Self::Stored(row) => (&row.name).into(),
            Self::Staged { name, .. } => name.into(),
        }
    }

    fn value(&self) -> FieldValue<Self::ValueData<'_>> {
        match self {
            Self::Stored(row) => (&row.value).into(),
            Self::Staged { value, .. } => value.into(),
        }
    }
}

impl IndexedFieldView for MixedRow<'_, '_> {
    fn indexing(&self) -> FieldIndexing {
        match self {
            Self::Stored(row) => row.indexing,
            Self::Staged { indexing, .. } => *indexing,
        }
    }
}

impl<'step, 'stored> LendNext for &'step mut MixedRows<'stored> {
    type Item = MixedRow<'step, 'stored>;

    fn lend_next(self) -> Option<Self::Item> {
        match self.steps.next()? {
            Step::Stored(row) => Some(MixedRow::Stored(row)),
            Step::Staged(digits, indexing) => {
                self.scratch.copy_from_slice(digits);
                Some(MixedRow::Staged {
                    name: FieldName::from_lowercase(segments("content-length")).unwrap(),
                    value: FieldValue::new((&self.scratch[..1]).chain(&self.scratch[1..])).unwrap(),
                    indexing: *indexing,
                })
            }
        }
    }
}

#[test]
fn filtering_lent_rows_shares_progress_between_plain_and_indexed_reads() {
    let cookie = String::from("cookie");
    let value = String::from("a=1");
    let stored = stored_lines(&cookie, &value);
    let steps = [
        Step::Staged(*b"12", NoInsert),
        Step::Stored(&stored[0]),
        Step::Stored(&stored[1]),
        Step::Staged(*b"34", Never),
        Step::Stored(&stored[2]),
    ];
    let rows = || MixedRows {
        steps: steps.iter(),
        scratch: [0; 2],
    };
    let mut all = rows();
    assert_line(&all.next().unwrap(), "content-length", "12");
    assert_indexed_line(all.next_indexed().unwrap(), "cookie", "a=1", Never);
    assert_line(&all.next().unwrap(), "x-other", "open");
    assert_indexed_line(all.next_indexed().unwrap(), "content-length", "34", Never);
    assert_indexed_line(all.next_indexed().unwrap(), "cookie", "a=1", NoInsert);
    assert!(all.next().is_none());

    let query = *b"content-length";
    let key = FieldName::from_lowercase((&query[..8]).chain(&query[8..])).unwrap();
    let mut matches = Matching::new(rows(), &key);
    assert_line(&matches.next().unwrap(), "content-length", "12");
    assert_indexed_line(
        matches.next_indexed().unwrap(),
        "content-length",
        "34",
        Never,
    );
    assert!(matches.next().is_none());

    let mut matches = Matching::new(rows(), &key);
    assert_indexed_line(
        matches.next_indexed().unwrap(),
        "content-length",
        "12",
        NoInsert,
    );
    assert_line(&matches.next().unwrap(), "content-length", "34");
    assert!(matches.next_indexed().is_none());
}

struct ByName<'a> {
    original: &'a [Stored<'a>],
    cookies: [&'a Stored<'a>; 2],
}

enum Selected<'original, 'query, D> {
    Positions(slice::Iter<'query, &'original Stored<'original>>),
    Scan(Matching<'query, FromIter<slice::Iter<'original, Stored<'original>>>, D>),
}

impl<'original, D: AsBuf> LendNext for &mut Selected<'original, '_, D> {
    type Item = &'original Stored<'original>;

    fn lend_next(self) -> Option<Self::Item> {
        match self {
            Selected::Positions(positions) => positions.next().copied(),
            Selected::Scan(rows) => rows.next(),
        }
    }
}

impl<'original> FieldsView for ByName<'original> {
    type Rows<'a>
        = FromIter<slice::Iter<'original, Stored<'original>>>
    where
        Self: 'a;
    type Matches<'a, D: AsBuf + 'a>
        = Selected<'original, 'a, D>
    where
        Self: 'a;

    fn rows(&self) -> Self::Rows<'_> {
        FromIter(self.original.iter())
    }

    fn matching<'a, D: AsBuf + 'a>(&'a self, name: &'a FieldName<D>) -> Self::Matches<'a, D> {
        if *name == FieldName::COOKIE {
            Selected::Positions(self.cookies.iter())
        } else {
            Selected::Scan(Matching::new(self.rows(), name))
        }
    }
}

impl IndexedFieldsView for ByName<'_> {
    type IndexedRows<'a>
        = Self::Rows<'a>
    where
        Self: 'a;
    type IndexedMatches<'a, D: AsBuf + 'a>
        = Self::Matches<'a, D>
    where
        Self: 'a;

    fn indexed_rows(&self) -> Self::IndexedRows<'_> {
        self.rows()
    }

    fn matching_indexed<'a, D: AsBuf + 'a>(
        &'a self,
        name: &'a FieldName<D>,
    ) -> Self::IndexedMatches<'a, D> {
        self.matching(name)
    }
}

#[test]
fn an_external_name_index_lends_the_original_occurrences() {
    let cookie = String::from("cookie");
    let value = String::from("a=1");
    let stored = stored_lines(&cookie, &value);
    let fields = ByName {
        original: &stored,
        cookies: [&stored[0], &stored[2]],
    };
    assert_plain_rows(&fields);
    assert_cookie_policies(&fields);

    let key = FieldName::from_lowercase((&cookie.as_bytes()[..2]).chain(&cookie.as_bytes()[2..]))
        .unwrap();
    let mut matches = fields.matching_indexed(&key);
    assert!(matches!(matches, Selected::Positions(_)));
    assert!(ptr::eq(matches.next_indexed().unwrap(), &stored[0]));
    assert!(ptr::eq(matches.next_indexed().unwrap(), &stored[2]));
    assert!(matches.next_indexed().is_none());

    let key = FieldName::from_static("x-other").unwrap();
    let mut matches = fields.matching_indexed(&key);
    assert!(matches!(matches, Selected::Scan(_)));
    assert!(ptr::eq(matches.next_indexed().unwrap(), &stored[1]));
    assert!(matches.next_indexed().is_none());
}

struct HeadWithStoredFields<'a>(PhantomData<&'a ()>);

impl<'a> HeadTypes for HeadWithStoredFields<'a> {
    type RequestControl = Connect;
    type ResponseControl = StatusCode;
    type FieldLine = Stored<'a>;
}

#[test]
fn request_and_response_heads_forward_row_access() {
    let cookie = String::from("cookie");
    let value = String::from("a=1");
    let request = RequestHead::<HeadWithStoredFields<'_>> {
        control: Connect::connect(Authority::new(b"example.org:443").unwrap()).unwrap(),
        fields: stored_lines(&cookie, &value).into_iter().collect(),
    };
    assert_plain_rows(&request);
    assert_cookie_policies(&request);

    let response = ResponseHead::<HeadWithStoredFields<'_>> {
        control: StatusCode::new(200).unwrap(),
        fields: request.fields,
    };
    assert_plain_rows(&response);
    assert_cookie_policies(&response);
}
