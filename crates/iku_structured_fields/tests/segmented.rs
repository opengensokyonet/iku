//! Chunk boundaries do not change structured values or their error positions.

use bytes::{Buf, buf::Chain};
use iku_semantics::field::{Field, FieldName, FieldSection, FieldValue};
use iku_structured_fields::{Dictionary, Item, List};

#[test]
fn every_split_matches_the_contiguous_result() {
    for text in [
        "?1;a;b=\"hi\"",
        "(1.5 @21 token);flag, :aGVsbG8=:",
        "abc;flag",
        "%\"%c3%bc\"",
        "\"abc\\\"x\"",
        "foo, (a b);c",
        "-99999999",
        "",
        ":Zg=:",
        ":Zg=a:",
        ":x!:",
        ":x!",
        "1.0001",
        "(abc",
        "a;x=%\"%1G\"",
        "1,",
        "\"invalid\\x\"",
        "%\"%c0\"",
        "a=1,",
    ] {
        let contiguous = FieldValue::from_static(text).unwrap();
        for split in 0..=text.len() {
            let (a, b) = text.as_bytes().split_at(split);
            let value = FieldValue::new(a.chain(b)).unwrap();
            macro_rules! compare {
                ($kind:ident) => {
                    assert_eq!(
                        $kind::from_field_value(&value),
                        $kind::from_field_value(&contiguous),
                        "{text:?} split at {split}",
                    );
                };
            }
            compare!(Item);
            compare!(List);
            compare!(Dictionary);
        }
    }
}

type Chunks<'a> = Chain<&'a [u8], &'a [u8]>;

struct ReadOnly<'a> {
    name: FieldName<Chunks<'a>>,
    value: FieldValue<Chunks<'a>>,
}

impl<'a> Field for ReadOnly<'a> {
    type NameData = Chunks<'a>;
    type ValueData = Chunks<'a>;

    fn name(&self) -> &FieldName<Self::NameData> {
        &self.name
    }

    fn value(&self) -> &FieldValue<Self::ValueData> {
        &self.value
    }
}

fn line(value: &[u8], at: usize) -> ReadOnly<'_> {
    let (first, last) = value.split_at(at);
    ReadOnly {
        name: FieldName::from_lowercase(b"x-".as_slice().chain(b"test".as_slice())).unwrap(),
        value: FieldValue::new(first.chain(last)).unwrap(),
    }
}

#[test]
fn readers_only_need_field_access_and_keep_line_and_byte_offsets() {
    use iku_structured_fields::{FieldLinesError, ItemFieldError, SyntaxError};
    let name = FieldName::from_static("x-test").unwrap();
    let second = b"other, %\"%1G\"";
    for split in 0..=second.len() {
        let fields: FieldSection<_> = [line(b"key", 1), line(second, split)].into_iter().collect();
        assert_eq!(
            Item::from_fields(&fields, &name),
            Err(ItemFieldError::SeveralLines)
        );
        let expected = FieldLinesError::Syntax {
            line: 1,
            source: SyntaxError::InvalidPercentEncoding { index: 9 },
        };
        assert_eq!(List::from_fields(&fields, &name), Err(expected));
        let mut members = List::members(&fields, &name);
        assert!(members.next().unwrap().is_ok());
        assert!(members.next().unwrap().is_ok());
        assert_eq!(members.next(), Some(Err(expected)));
        assert_eq!(members.next(), None);
    }
    let fields: FieldSection<_> = [line(b"key=1", 3), line(b"other=2", 6)]
        .into_iter()
        .collect();
    let parsed = Dictionary::from_fields(&fields, &name).unwrap().unwrap();
    let entries = Dictionary::entries(&fields, &name)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(entries.len(), 2);
    assert!(
        parsed
            .iter()
            .eq(entries.iter().map(|(key, value)| (key, value)))
    );
}
