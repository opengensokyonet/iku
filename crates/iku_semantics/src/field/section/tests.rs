extern crate std;

use super::*;
use crate::field::FieldIndexing;
use alloc::format;
use alloc::vec;
use bytes::Bytes;

fn name(text: &'static str) -> FieldName {
    FieldName::from_static(text).unwrap()
}

fn value(text: &'static str) -> FieldValue {
    FieldValue::new(Bytes::from_static(text.as_bytes())).unwrap()
}

fn line(n: &'static str, v: &'static str) -> FieldLine {
    FieldLine::with_default_indexing(name(n), value(v))
}

fn section(lines: &[(&'static str, &'static str)]) -> FieldSection {
    lines.iter().map(|&(n, v)| line(n, v)).collect()
}

fn pairs(fields: &FieldSection) -> Vec<(Vec<u8>, Vec<u8>)> {
    fields
        .iter()
        .map(|l| (l.name.as_bytes().to_vec(), l.value.as_bytes().to_vec()))
        .collect()
}

fn pair(n: &str, v: &str) -> (Vec<u8>, Vec<u8>) {
    (n.as_bytes().to_vec(), v.as_bytes().to_vec())
}

#[test]
fn new_section_is_empty() {
    let fields = <FieldSection>::new();
    assert!(fields.is_empty());
    assert_eq!(fields.len(), 0);
    assert_eq!(fields.iter().len(), 0);
    assert_eq!(fields, FieldSection::default());
}

#[test]
fn new_works_in_const_context() {
    const FIELDS: FieldSection = FieldSection::new();
    assert!(FIELDS.is_empty());
}

#[test]
fn with_capacity_makes_an_empty_section() {
    let fields = <FieldSection>::with_capacity(16);
    assert!(fields.is_empty());
    assert_eq!(fields, FieldSection::new());
}

#[test]
fn append_keeps_order_and_repeated_names() {
    let mut fields = FieldSection::new();
    fields.append(line("b", "1"));
    fields.append(line("a", "2"));
    fields.append(line("b", "3"));
    assert_eq!(fields.len(), 3);
    assert!(!fields.is_empty());
    assert_eq!(
        pairs(&fields),
        vec![pair("b", "1"), pair("a", "2"), pair("b", "3")]
    );
}

#[test]
fn a_replacement_group_starts_at_the_first_match_and_keeps_unrelated_lines() {
    let mut fields = section(&[
        ("a", "before"),
        ("x", "old"),
        ("b", "between"),
        ("x", "later"),
        ("c", "after"),
    ]);
    fields.lines[2].indexing = FieldIndexing::NoInsert;
    let mut first = line("x", "one");
    first.indexing = FieldIndexing::Never;
    let mut expected = section(&[
        ("a", "before"),
        ("x", "one"),
        ("x", "two"),
        ("x", "three"),
        ("b", "between"),
        ("c", "after"),
    ]);
    expected.lines[1].indexing = FieldIndexing::Never;
    expected.lines[4].indexing = FieldIndexing::NoInsert;
    fields.replace_lines(first, vec![line("x", "two"), line("x", "three")]);
    assert_eq!(fields, expected);

    fields.replace_lines(line("z", "new"), vec![line("z", "last")]);
    expected.extend([line("z", "new"), line("z", "last")]);
    assert_eq!(fields, expected);
}

#[test]
fn all_replacement_lines_share_the_policy_and_only_absence_uses_the_default() {
    use FieldIndexing::{Allow, Never, NoInsert};
    let mut fields = section(&[("cookie", "a=1"), ("other", "x"), ("cookie", "b=2")]);
    fields.lines[0].indexing = Allow;
    fields.lines[1].indexing = Never;
    fields.lines[2].indexing = NoInsert;
    fields.replace_indexed_group(FieldName::COOKIE, value("c=3"), [value("d=4")]);
    assert_eq!(
        pairs(&fields),
        [
            pair("cookie", "c=3"),
            pair("cookie", "d=4"),
            pair("other", "x")
        ]
    );
    assert!(
        fields
            .iter()
            .map(|line| line.indexing)
            .eq([NoInsert, NoInsert, Never])
    );

    fields.remove_all(&FieldName::COOKIE);
    fields.replace_indexed_group(FieldName::COOKIE, value("e=5"), [value("f=6")]);
    assert!(
        fields
            .iter()
            .map(|line| line.indexing)
            .eq([Never, Never, Never])
    );
    assert_eq!(
        pairs(&fields),
        [
            pair("other", "x"),
            pair("cookie", "e=5"),
            pair("cookie", "f=6")
        ]
    );
}

#[test]
fn a_plain_replacement_takes_the_first_place_and_drops_the_other_lines() {
    let plain = |n, v| FieldLineWithoutIndexing {
        name: name(n),
        value: value(v),
    };
    let mut fields: FieldSection<FieldLineWithoutIndexing> =
        [plain("x", "1"), plain("a", "keep"), plain("x", "2")]
            .into_iter()
            .collect();
    fields.replace_group(name("x"), value("new"), [value("next")]);
    assert!(fields.iter().map(|line| (&line.name, &line.value)).eq([
        (&name("x"), &value("new")),
        (&name("x"), &value("next")),
        (&name("a"), &value("keep")),
    ]));

    fields.replace_group(name("z"), value("last"), []);
    assert_eq!(fields.iter().last(), Some(&plain("z", "last")));
}

/// Values that panic when they are asked for an iterator, or in place of the
/// value after the first `Value` ones.
#[derive(Clone, Copy, Debug)]
enum PanicAt {
    Start,
    Value(usize),
}

struct ValuesUntilPanic {
    left: usize,
}

impl IntoIterator for PanicAt {
    type Item = FieldValue;
    type IntoIter = ValuesUntilPanic;

    fn into_iter(self) -> ValuesUntilPanic {
        match self {
            Self::Start => panic!("no iterator"),
            Self::Value(left) => ValuesUntilPanic { left },
        }
    }
}

impl Iterator for ValuesUntilPanic {
    type Item = FieldValue;

    fn next(&mut self) -> Option<FieldValue> {
        let Some(left) = self.left.checked_sub(1) else {
            panic!("no value");
        };
        self.left = left;
        Some(value("given"))
    }
}

#[test]
fn a_panic_of_the_new_values_leaves_the_section_unchanged() {
    use FieldIndexing::{Allow, Never};
    use std::panic::{AssertUnwindSafe, catch_unwind};

    let indexed = |n, v, indexing| FieldLine {
        name: name(n),
        value: value(v),
        indexing,
    };
    let fields: FieldSection = [
        indexed("x", "old1", Allow),
        indexed("y", "keep", Allow),
        indexed("x", "old2", Never),
    ]
    .into_iter()
    .collect();
    let plain: FieldSection<FieldLineWithoutIndexing> = fields
        .iter()
        .map(|line| FieldLineWithoutIndexing {
            name: line.name.clone(),
            value: line.value.clone(),
        })
        .collect();
    for replaced in ["x", "z"] {
        for rest in [PanicAt::Start, PanicAt::Value(0), PanicAt::Value(1)] {
            let mut changed = fields.clone();
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                changed.replace_indexed_group(name(replaced), value("new"), rest);
            }));
            assert!(outcome.is_err());
            assert_eq!(changed, fields, "{replaced} {rest:?}");

            let mut changed = plain.clone();
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                changed.replace_group(name(replaced), value("new"), rest);
            }));
            assert!(outcome.is_err());
            assert_eq!(changed, plain, "{replaced} {rest:?}");
        }
    }
}

#[test]
fn iter_mut_updates_indexing_policy() {
    let mut fields = section(&[("x-a", "1"), ("x-b", "2")]);
    for entry in fields.iter_mut() {
        if entry.name == name("x-b") {
            entry.indexing = FieldIndexing::NoInsert;
        }
    }
    let policies: Vec<FieldIndexing> = fields.iter().map(|l| l.indexing).collect();
    assert_eq!(
        policies,
        vec![FieldIndexing::Allow, FieldIndexing::NoInsert]
    );
}

#[test]
fn into_iter_for_refs_visits_lines_and_allows_mutation() {
    let mut fields = section(&[("x-a", "1"), ("x-b", "2")]);
    for entry in &mut fields {
        entry.indexing = FieldIndexing::Never;
    }
    let collected: Vec<FieldIndexing> = (&fields).into_iter().map(|l| l.indexing).collect();
    assert_eq!(collected, vec![FieldIndexing::Never, FieldIndexing::Never]);
}

#[test]
fn iter_is_exact_size() {
    let fields = section(&[("a", "1"), ("b", "2")]);
    let mut iter = fields.iter();
    assert_eq!(iter.len(), 2);
    iter.next();
    assert_eq!(iter.len(), 1);
}

#[test]
fn contains_looks_for_a_name() {
    let fields = section(&[("a", "1")]);
    assert!(fields.contains(&name("a")));
    assert!(fields.contains(&name("A")));
    assert!(!fields.contains(&name("b")));
    assert!(!<FieldSection>::new().contains(&name("a")));
}

#[test]
fn get_all_gives_the_values_of_a_name_in_order() {
    let fields = section(&[("a", "1"), ("b", "x"), ("a", "2"), ("a", "")]);
    let a = name("a");
    let values: Vec<&[u8]> = fields.get_all(&a).map(FieldValue::as_bytes).collect();
    assert_eq!(values, vec![&b"1"[..], b"2", b""]);
    let missing = name("c");
    assert_eq!(fields.get_all(&missing).count(), 0);
}

#[test]
fn values_outlive_a_local_lookup_name_and_keep_their_original_rows() {
    let fields = section(&[("a", "one"), ("b", "x"), ("a", "two")]);
    let values: Vec<_> = {
        let local = *b"a";
        let key = FieldName::from_lowercase(local.as_slice()).unwrap();
        fields.get_all(&key).collect()
    };
    assert_eq!(values.len(), 2);
    assert!(core::ptr::eq(values[0], &fields.lines[0].value));
    assert!(core::ptr::eq(values[1], &fields.lines[2].value));
}

#[test]
fn lookup_only_requires_name_equality_and_preserves_whole_values() {
    fn lookup<D>(fields: &FieldSection, name: &FieldName<D>) -> Vec<FieldValue>
    where
        FieldName: PartialEq<FieldName<D>>,
    {
        assert!(fields.contains(name));
        fields.get_all(name).cloned().collect()
    }

    let fields = section(&[
        ("accept", "a, b"),
        ("x", "no"),
        ("Accept", ",c,"),
        ("accept", ""),
    ]);
    let query = FieldName::from_lowercase(b"accept").unwrap();
    assert_eq!(
        lookup(&fields, &query),
        vec![value("a, b"), value(",c,"), value("")]
    );
}

#[test]
fn combined_is_none_without_lines() {
    assert_eq!(<FieldSection>::new().combined(&name("a")), Ok(None));
    assert_eq!(section(&[("b", "1")]).combined(&name("a")), Ok(None));
}

#[test]
fn combined_of_a_single_line_is_the_value() {
    let fields = section(&[("a", "x, y")]);
    assert_eq!(fields.combined(&name("a")), Ok(Some(value("x, y"))));
}

#[test]
fn combined_of_a_single_line_is_not_copied() {
    let fields = section(&[("a", "x, y")]);
    let original = fields
        .get_all(&name("a"))
        .next()
        .unwrap()
        .as_bytes()
        .as_ptr();
    let combined = fields.combined(&name("a")).unwrap().unwrap();
    assert_eq!(combined.as_bytes().as_ptr(), original);
}

#[test]
fn combined_joins_lines_with_a_bare_comma() {
    // RFC 9110 §5.3.
    let fields = section(&[("a", "1"), ("b", "x"), ("a", "2"), ("a", "3")]);
    assert_eq!(fields.combined(&name("a")), Ok(Some(value("1,2,3"))));
}

#[test]
fn combined_keeps_inner_whitespace_of_each_value() {
    let fields = section(&[("a", "x y"), ("a", "z\tw")]);
    assert_eq!(fields.combined(&name("a")), Ok(Some(value("x y,z\tw"))));
}

#[test]
fn combined_with_an_empty_last_line_has_no_trailing_whitespace() {
    let fields = section(&[("a", "1"), ("a", "")]);
    assert_eq!(fields.combined(&name("a")), Ok(Some(value("1,"))));
}

#[test]
fn combined_with_an_empty_first_line() {
    let fields = section(&[("a", ""), ("a", "1")]);
    assert_eq!(fields.combined(&name("a")), Ok(Some(value(",1"))));
}

#[test]
fn combined_with_only_empty_lines() {
    let fields = section(&[("a", ""), ("a", "")]);
    assert_eq!(fields.combined(&name("a")), Ok(Some(value(","))));
}

#[test]
fn combined_refuses_set_cookie() {
    // RFC 9110 §5.3 and RFC 6265.
    let fields = section(&[("set-cookie", "a=1"), ("set-cookie", "b=2")]);
    assert_eq!(
        fields.combined(&FieldName::SET_COOKIE),
        Err(SetCookieNotCombinableError)
    );
    // Even without lines or with a single one.
    assert_eq!(
        <FieldSection>::new().combined(&FieldName::SET_COOKIE),
        Err(SetCookieNotCombinableError)
    );
    assert_eq!(
        section(&[("set-cookie", "a=1")]).combined(&FieldName::SET_COOKIE),
        Err(SetCookieNotCombinableError)
    );
}

#[test]
fn remove_all_returns_how_many_lines_went() {
    let mut fields = section(&[("a", "1"), ("b", "2"), ("a", "3")]);
    assert_eq!(fields.remove_all(&name("a")), 2);
    assert_eq!(pairs(&fields), vec![pair("b", "2")]);
    assert_eq!(fields.remove_all(&name("a")), 0);
    assert_eq!(fields.remove_all(&name("b")), 1);
    assert!(fields.is_empty());
    assert_eq!(fields.remove_all(&name("b")), 0);
}

#[test]
fn retain_keeps_matching_lines_in_order() {
    let mut fields = section(&[("a", "1"), ("b", "2"), ("a", "3"), ("c", "4")]);
    fields.retain(|l| l.name != name("b") && l.value.as_bytes() != b"4");
    assert_eq!(pairs(&fields), vec![pair("a", "1"), pair("a", "3")]);
}

#[test]
fn retain_can_filter_by_indexing() {
    let mut fields: FieldSection = [
        FieldLine {
            name: name("a"),
            value: value("1"),
            indexing: FieldIndexing::Allow,
        },
        FieldLine {
            name: name("b"),
            value: value("2"),
            indexing: FieldIndexing::Never,
        },
        FieldLine {
            name: name("c"),
            value: value("3"),
            indexing: FieldIndexing::NoInsert,
        },
    ]
    .into_iter()
    .collect();
    fields.retain(|l| l.indexing != FieldIndexing::Never);
    assert_eq!(pairs(&fields), vec![pair("a", "1"), pair("c", "3")]);
}

#[test]
fn retain_calls_the_closure_once_per_line_in_order() {
    let mut fields = section(&[("a", "1"), ("b", "2"), ("c", "3")]);
    let mut seen = Vec::new();
    fields.retain(|l| {
        seen.push(l.name.as_bytes().to_vec());
        true
    });
    assert_eq!(seen, vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]);
    assert_eq!(fields.len(), 3);
}

#[test]
fn retain_can_drop_everything() {
    let mut fields = section(&[("a", "1")]);
    fields.retain(|_| false);
    assert!(fields.is_empty());
}

#[test]
fn from_iterator_into_iterator_round_trip() {
    let lines = vec![
        line("b", "1"),
        FieldLine {
            name: name("a"),
            value: value("2"),
            indexing: FieldIndexing::NoInsert,
        },
        line("b", "3"),
    ];
    let fields: FieldSection = lines.clone().into_iter().collect();
    assert_eq!(fields.into_iter().collect::<Vec<_>>(), lines);
}

#[test]
fn extend_appends_after_existing_lines() {
    let mut fields = section(&[("a", "1")]);
    fields.extend(vec![
        FieldLine {
            name: name("b"),
            value: value("2"),
            indexing: FieldIndexing::Never,
        },
        line("a", "3"),
    ]);
    assert_eq!(
        fields.into_iter().collect::<Vec<_>>(),
        vec![
            line("a", "1"),
            FieldLine {
                name: name("b"),
                value: value("2"),
                indexing: FieldIndexing::Never,
            },
            line("a", "3"),
        ]
    );
}

#[test]
fn section_equality_depends_on_order_and_indexing() {
    assert_ne!(
        section(&[("a", "1"), ("b", "2")]),
        section(&[("b", "2"), ("a", "1")])
    );
    assert_eq!(section(&[("a", "1")]), section(&[("A", "1")]));
    let allow: FieldSection = [FieldLine {
        name: name("a"),
        value: value("1"),
        indexing: FieldIndexing::Allow,
    }]
    .into_iter()
    .collect();
    let no_insert: FieldSection = [FieldLine {
        name: name("a"),
        value: value("1"),
        indexing: FieldIndexing::NoInsert,
    }]
    .into_iter()
    .collect();
    assert_ne!(allow, no_insert);
}

#[test]
fn set_cookie_error_displays() {
    assert_eq!(
        format!("{SetCookieNotCombinableError}"),
        "the lines of set-cookie cannot be combined"
    );
}
