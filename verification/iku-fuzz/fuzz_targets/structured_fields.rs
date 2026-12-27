//! Structured field values (RFC 9651), compared with a reference reading and
//! writing of the algorithms of §4.1 and §4.2 (`iku_fuzz::sf`).
//!
//! Input: `[mode, c0, c1, bytes...]`. `mode % 4` is an item field, a list
//! field, a dictionary field or values built from the input. The bytes of the
//! first three are the lines of the field, separated by LF, each without its
//! surrounding whitespace. `c0` and `c1` cut a line into the three chunks of
//! a segmented value.
//!
//! Checked: the same lines are accepted, with the same members, as the
//! reference accepts, line by line and up to the first failure, which is
//! reported on the right line; a segmented line reads as a contiguous one,
//! with the same error; lines that are accepted have the value of the lines
//! joined with commas (§4.2); a value that is read, or built through the
//! checked constructors, is written as §4.1 writes it and reads back as
//! itself, so its serialization is a fixed point; the constructors accept
//! exactly the ranges and characters of §3.3; and the empty list and
//! dictionary are not written (§4.1).
#![no_main]

use bytes::Bytes;
use iku_fuzz::{Segmented, segmented, sf};
use iku_semantics::field::{FieldLine, FieldName, FieldSection, FieldValue};
use iku_structured_fields::{
    BareItem, Date, Decimal, Dictionary, FieldLinesError, InnerList, Integer, Item, ItemFieldError,
    Key, KeyedMember, List, ListMember, Parameters, Token,
};
use libfuzzer_sys::fuzz_target;

const LIMIT: i64 = 999_999_999_999_999;

fn bare(value: &BareItem) -> sf::Bare {
    match value {
        BareItem::Integer(n) => {
            assert!(n.get().abs() <= LIMIT);
            sf::Bare::Integer(n.get())
        }
        BareItem::Decimal(n) => {
            assert!(n.thousandths().abs() <= LIMIT);
            sf::Bare::Decimal(n.thousandths())
        }
        BareItem::String(s) => {
            let bytes = s.as_str().as_bytes();
            assert!(bytes.iter().all(|b| (0x20..=0x7e).contains(b)));
            sf::Bare::String(bytes.to_vec())
        }
        BareItem::Token(t) => {
            let bytes = t.as_str().as_bytes();
            assert!(sf::is_token_start(bytes[0]));
            assert!(bytes.iter().all(|&b| sf::is_token_byte(b)));
            sf::Bare::Token(bytes.to_vec())
        }
        BareItem::ByteSequence(b) => sf::Bare::ByteSequence(b.to_vec()),
        BareItem::Boolean(b) => sf::Bare::Boolean(*b),
        BareItem::Date(d) => {
            assert!(d.seconds().get().abs() <= LIMIT);
            sf::Bare::Date(d.seconds().get())
        }
        BareItem::DisplayString(s) => sf::Bare::DisplayString(s.clone()),
    }
}

fn key(key: &Key) -> Vec<u8> {
    let bytes = key.as_str().as_bytes();
    assert!(sf::is_key_start(bytes[0]));
    assert!(bytes.iter().all(|&b| sf::is_key_byte(b)));
    bytes.to_vec()
}

fn parameters(value: &Parameters) -> sf::Parameters {
    let out: sf::Parameters = value
        .iter()
        .map(|entry| (key(&entry.key), bare(&entry.value)))
        .collect();
    for (index, (name, _)) in out.iter().enumerate() {
        assert!(
            out[index + 1..].iter().all(|(other, _)| other != name),
            "a repeated key"
        );
    }
    out
}

fn item(value: &Item) -> sf::Item {
    sf::Item {
        bare: bare(value.bare_item()),
        parameters: parameters(value.parameters()),
    }
}

fn member(value: &ListMember) -> sf::Member {
    match value {
        ListMember::Item(i) => sf::Member::Item(item(i)),
        ListMember::InnerList(l) => sf::Member::InnerList(
            l.items().iter().map(item).collect(),
            parameters(l.parameters()),
        ),
    }
}

fn check_item_writing(value: &Item) {
    let written = value.to_field_value();
    let mut expected = Vec::new();
    sf::write_item(&item(value), &mut expected);
    assert_eq!(written.as_bytes(), expected);
    let again = Item::from_field_value(&written).expect("a written item is read");
    assert_eq!(again, *value);
    assert_eq!(again.to_field_value(), written);
}

fn check_list_writing(value: &List) {
    let members: Vec<_> = value.as_slice().iter().map(member).collect();
    let written = value.to_field_value();
    assert_eq!(
        written.as_ref().map(|v| v.as_bytes().to_vec()),
        sf::write_list(&members)
    );
    if let Some(written) = written {
        let again = List::from_field_value(&written).expect("a written list is read");
        assert_eq!(again, *value);
        assert_eq!(again.to_field_value(), Some(written));
    }
}

fn check_dictionary_writing(value: &Dictionary) {
    let entries: Vec<_> = value
        .iter()
        .map(|entry| (key(&entry.key), member(&entry.value)))
        .collect();
    let written = value.to_field_value();
    assert_eq!(
        written.as_ref().map(|v| v.as_bytes().to_vec()),
        sf::write_dictionary(&entries)
    );
    if let Some(written) = written {
        let again = Dictionary::from_field_value(&written).expect("written and read");
        assert_eq!(again, *value);
        assert_eq!(again.to_field_value(), Some(written));
    }
}

/// The lines of a field, or `None` if one holds a byte that no field value
/// holds.
fn lines(bytes: &[u8]) -> Option<Vec<&[u8]>> {
    let lines: Vec<&[u8]> = bytes
        .split(|&b| b == b'\n')
        .map(|mut line| {
            while let [b' ' | b'\t', rest @ ..] = line {
                line = rest;
            }
            while let [rest @ .., b' ' | b'\t'] = line {
                line = rest;
            }
            line
        })
        .collect();
    for line in &lines {
        let forbidden = line.iter().any(|&b| (b < 0x20 && b != b'\t') || b == 0x7f);
        assert_eq!(FieldValue::new(*line).is_err(), forbidden);
        if forbidden {
            assert!(sf::item(line).is_none());
            assert!(!sf::list(line).whole && !sf::dictionary(line).whole);
            return None;
        }
    }
    Some(lines)
}

fn value_of(line: &[u8]) -> FieldValue {
    FieldValue::new(Bytes::copy_from_slice(line)).unwrap()
}

fn chunked(line: &[u8], c0: u8, c1: u8) -> FieldValue<Segmented> {
    FieldValue::new(segmented(line, c0, c1)).unwrap()
}

/// The section of `lines` under one name, with a line of another name before
/// each.
fn section(name: &FieldName, lines: &[&[u8]]) -> FieldSection {
    let other = FieldName::from_static("x-other").unwrap();
    lines
        .iter()
        .flat_map(|line| {
            [
                FieldLine::with_default_indexing(other.clone(), value_of(b"(")),
                FieldLine::with_default_indexing(name.clone(), value_of(line)),
            ]
        })
        .collect()
}

/// What reading the members of the lines one at a time gives.
fn expected<T>(lines: &[&[u8]], read: fn(&[u8]) -> sf::Line<T>) -> (Vec<T>, Option<(bool, usize)>) {
    let mut members = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if line.is_empty() && lines.len() > 1 {
            return (members, Some((true, index)));
        }
        let parsed = read(line);
        members.extend(parsed.members);
        if !parsed.whole {
            return (members, Some((false, index)));
        }
    }
    (members, None)
}

fn split<T, U>(
    results: impl Iterator<Item = Result<T, FieldLinesError>>,
    convert: impl Fn(&T) -> U,
) -> (Vec<U>, Option<(bool, usize)>) {
    let mut members = Vec::new();
    let mut failure = None;
    for result in results {
        assert!(failure.is_none(), "a member after a failure");
        match result {
            Ok(value) => members.push(convert(&value)),
            Err(FieldLinesError::EmptyLine { line }) => failure = Some((true, line)),
            Err(FieldLinesError::Syntax { line, .. }) => failure = Some((false, line)),
        }
    }
    (members, failure)
}

fn check_item_field(lines: &[&[u8]], c0: u8, c1: u8) {
    let name = FieldName::from_static("x-field").unwrap();
    let line = lines[0];
    let parsed = Item::from_field_value(&value_of(line));
    assert_eq!(parsed, Item::from_field_value(&chunked(line, c0, c1)));
    match (&parsed, sf::item(line)) {
        (Ok(value), Some(reference)) => {
            assert_eq!(item(value), reference);
            assert!(line.iter().all(|b| (0x20..=0x7e).contains(b)));
            check_item_writing(value);
        }
        (Err(error), None) => assert!(error.index() <= line.len()),
        (ours, reference) => panic!("item: {ours:?}, reference {reference:?}"),
    }
    let read = Item::from_fields(&section(&name, lines), &name);
    match read {
        Err(ItemFieldError::SeveralLines) => assert!(lines.len() > 1),
        Err(ItemFieldError::Syntax { source }) => {
            assert_eq!((lines.len(), Err(source)), (1, parsed));
        }
        Ok(value) => assert_eq!((lines.len(), value), (1, parsed.ok())),
    }
}

fn check_list_field(lines: &[&[u8]], c0: u8, c1: u8) {
    let name = FieldName::from_static("x-field").unwrap();
    for line in lines {
        let parsed = List::from_field_value(&value_of(line));
        assert_eq!(parsed, List::from_field_value(&chunked(line, c0, c1)));
        let reference = sf::list(line);
        assert_eq!(parsed.is_ok(), reference.whole, "{parsed:?} {reference:?}");
        if let Ok(list) = parsed {
            let members: Vec<_> = list.as_slice().iter().map(member).collect();
            assert_eq!(members, reference.members);
        }
    }
    let fields = section(&name, lines);
    let reference = expected(lines, sf::list);
    assert_eq!(split(List::members(&fields, &name), member), reference);
    let owned = lines.iter().map(|line| chunked(line, c0, c1));
    assert_eq!(split(List::members_from_values(owned), member), reference);
    let (members, failure) = reference;
    match List::from_fields(&fields, &name) {
        Ok(list) => {
            let list = list.expect("the section has lines");
            assert!(failure.is_none());
            assert_eq!(
                list.as_slice().iter().map(member).collect::<Vec<_>>(),
                members
            );
            let combined = lines.join(&b", "[..]);
            assert_eq!(
                List::from_field_value(&value_of(&combined)),
                Ok(list.clone())
            );
            check_list_writing(&list);
        }
        Err(_) => assert!(failure.is_some()),
    }
}

fn check_dictionary_field(lines: &[&[u8]], c0: u8, c1: u8) {
    let name = FieldName::from_static("x-field").unwrap();
    let deduplicated = |entries: Vec<(Vec<u8>, sf::Member)>| {
        let mut map = Vec::new();
        for (k, v) in entries {
            sf::put(&mut map, k, v);
        }
        map
    };
    let entries = |value: &Dictionary| -> Vec<_> {
        value
            .iter()
            .map(|entry| (key(&entry.key), member(&entry.value)))
            .collect()
    };
    for line in lines {
        let parsed = Dictionary::from_field_value(&value_of(line));
        assert_eq!(parsed, Dictionary::from_field_value(&chunked(line, c0, c1)));
        let reference = sf::dictionary(line);
        assert_eq!(parsed.is_ok(), reference.whole, "{parsed:?} {reference:?}");
        if let Ok(value) = parsed {
            assert_eq!(entries(&value), deduplicated(reference.members));
        }
    }
    let fields = section(&name, lines);
    let reference = expected(lines, sf::dictionary);
    let ours = split(Dictionary::entries(&fields, &name), |entry| {
        (key(&entry.key), member(&entry.value))
    });
    assert_eq!(ours, reference);
    let (members, failure) = reference;
    match Dictionary::from_fields(&fields, &name) {
        Ok(value) => {
            let value = value.expect("the section has lines");
            assert!(failure.is_none());
            assert_eq!(entries(&value), deduplicated(members));
            for entry in value.iter() {
                assert_eq!(value.get(entry.key.as_str()), Some(&entry.value));
            }
            let combined = lines.join(&b", "[..]);
            assert_eq!(
                Dictionary::from_field_value(&value_of(&combined)),
                Ok(value.clone())
            );
            check_dictionary_writing(&value);
        }
        Err(_) => assert!(failure.is_some()),
    }
}

/// Values built from the input through the checked constructors.
struct Builder<'a>(&'a [u8]);

impl<'a> Builder<'a> {
    fn byte(&mut self) -> u8 {
        let Some((&byte, rest)) = self.0.split_first() else {
            return 0;
        };
        self.0 = rest;
        byte
    }

    fn bytes(&mut self) -> &'a [u8] {
        let length = usize::from(self.byte() % 12).min(self.0.len());
        let (bytes, rest) = self.0.split_at(length);
        self.0 = rest;
        bytes
    }

    fn number(&mut self) -> i64 {
        let base = [
            0,
            LIMIT,
            -LIMIT,
            1_000,
            -500,
            i64::MAX,
            i64::MIN,
            1_000_000_000_000,
        ];
        match self.byte() {
            choice @ 0..=127 => {
                base[usize::from(choice) % base.len()].saturating_add(i64::from(self.byte() as i8))
            }
            _ => {
                let mut raw = [0; 8];
                raw.iter_mut().for_each(|b| *b = self.byte());
                i64::from_be_bytes(raw)
            }
        }
    }

    fn key(&mut self) -> Option<Key> {
        let bytes = self.bytes();
        let valid = bytes.first().is_some_and(|&b| sf::is_key_start(b))
            && bytes.iter().all(|&b| sf::is_key_byte(b));
        let key = Key::new(Bytes::copy_from_slice(bytes));
        assert_eq!(key.is_ok(), valid);
        key.ok()
    }

    fn bare(&mut self) -> Option<BareItem> {
        Some(match self.byte() % 8 {
            0 => {
                let n = self.number();
                let value = Integer::new(n);
                assert_eq!(value.is_ok(), (-LIMIT..=LIMIT).contains(&n));
                BareItem::Integer(value.ok()?)
            }
            1 => {
                let n = self.number();
                let value = Decimal::from_thousandths(n);
                assert_eq!(value.is_ok(), (-LIMIT..=LIMIT).contains(&n));
                BareItem::Decimal(value.ok()?)
            }
            2 => {
                let bytes = self.bytes();
                let value = iku_structured_fields::String::new(Bytes::copy_from_slice(bytes));
                assert_eq!(
                    value.is_ok(),
                    bytes.iter().all(|b| (0x20..=0x7e).contains(b))
                );
                BareItem::String(value.ok()?)
            }
            3 => {
                let bytes = self.bytes();
                let valid = bytes.first().is_some_and(|&b| sf::is_token_start(b))
                    && bytes.iter().all(|&b| sf::is_token_byte(b));
                let value = Token::new(Bytes::copy_from_slice(bytes));
                assert_eq!(value.is_ok(), valid);
                BareItem::Token(value.ok()?)
            }
            4 => BareItem::ByteSequence(Bytes::copy_from_slice(self.bytes())),
            5 => BareItem::Boolean(self.byte() % 2 == 0),
            6 => BareItem::Date(Date::from_seconds(Integer::new(self.number()).ok()?)),
            _ => BareItem::DisplayString(String::from_utf8_lossy(self.bytes()).into_owned()),
        })
    }

    fn parameters(&mut self) -> Parameters {
        (0..self.byte() % 4)
            .filter_map(|_| {
                Some(KeyedMember {
                    key: self.key()?,
                    value: self.bare()?,
                })
            })
            .collect()
    }

    fn item(&mut self) -> Option<Item> {
        let bare = self.bare()?;
        Some(Item::with_parameters(bare, self.parameters()))
    }

    fn member(&mut self) -> Option<ListMember> {
        if self.byte() % 3 != 0 {
            return self.item().map(ListMember::Item);
        }
        let items = (0..self.byte() % 4).filter_map(|_| self.item()).collect();
        Some(ListMember::InnerList(InnerList::with_parameters(
            items,
            self.parameters(),
        )))
    }
}

fn check_built(data: &[u8]) {
    let mut builder = Builder(data);
    if let Some(value) = builder.item() {
        check_item_writing(&value);
    }
    let list: List = (0..builder.byte() % 4)
        .filter_map(|_| builder.member())
        .collect();
    check_list_writing(&list);
    let entries: Vec<_> = (0..builder.byte() % 5)
        .filter_map(|_| {
            Some(KeyedMember {
                key: builder.key()?,
                value: builder.member()?,
            })
        })
        .collect();
    let dictionary: Dictionary = entries.iter().cloned().collect();
    let mut inserted = Dictionary::new();
    for KeyedMember { key, value } in entries {
        inserted.insert(key, value);
    }
    assert_eq!(dictionary, inserted);
    check_dictionary_writing(&dictionary);
}

fuzz_target!(|data: &[u8]| {
    let [mode, c0, c1, bytes @ ..] = data else {
        return;
    };
    if mode % 4 == 3 {
        return check_built(bytes);
    }
    // The dictionary and list readers go over every line several times.
    if bytes.len() > 2048 {
        return;
    }
    let Some(lines) = lines(bytes) else {
        return;
    };
    match mode % 4 {
        0 => check_item_field(&lines, *c0, *c1),
        1 => check_list_field(&lines, *c0, *c1),
        _ => check_dictionary_field(&lines, *c0, *c1),
    }
});
