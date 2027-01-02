//! Validation, comparison and hashing of field data across buffer boundaries.

use bytes::{Buf, Bytes};
use iku_semantics::field::{FieldName, FieldValue, FieldValueError};
use iku_semantics::token::Token;
use nitori_bytes::AsBuf;

#[path = "../../../test_support/storage.rs"]
mod storage;

use storage::{AlternatingPrefix, writes};

#[test]
fn alternating_chunks_preserve_equality_and_order() {
    let bytes = b"content-length".as_slice();
    let name = FieldName::from_lowercase(AlternatingPrefix::new(bytes)).unwrap();
    let later = FieldName::from_lowercase(AlternatingPrefix::new(b"cookie")).unwrap();
    assert_eq!(name, FieldName::CONTENT_LENGTH);
    assert_eq!(
        name.cmp(&later),
        FieldName::CONTENT_LENGTH.cmp(&FieldName::COOKIE)
    );

    let value = FieldValue::new(AlternatingPrefix::new(bytes)).unwrap();
    assert_eq!(FieldValue::new(bytes).unwrap(), value);
    let token = Token::new(AlternatingPrefix::new(bytes)).unwrap();
    assert_eq!(token, Token::new(bytes).unwrap());
    assert_eq!(token.cmp(&token), std::cmp::Ordering::Equal);
}

#[test]
fn alternating_chunks_preserve_case_insensitive_token_comparison() {
    let token = Token::new(AlternatingPrefix::new(b"Keep-Alive")).unwrap();
    assert!(token.eq_ignore_ascii_case(b"keep-alive"));
    assert!(!token.eq_ignore_ascii_case(b"keep-alivX"));
}

#[test]
fn alternating_chunks_preserve_field_hash_input() {
    let bytes = b"abcdefgh".repeat(20);
    let name = FieldName::from_lowercase(AlternatingPrefix::new(&bytes)).unwrap();
    let value = FieldValue::new(AlternatingPrefix::new(&bytes)).unwrap();
    assert_eq!(
        writes(&name),
        writes(&FieldName::from_lowercase(&bytes).unwrap())
    );
    assert_eq!(writes(&value), writes(&FieldValue::new(&bytes).unwrap()));
}

#[test]
fn alternating_chunks_preserve_token_hash_input() {
    let bytes = b"AbCdEfGh".repeat(20);
    let token = Token::new(AlternatingPrefix::new(&bytes)).unwrap();
    assert_eq!(writes(&token), writes(&Token::new(&bytes).unwrap()));
}

#[test]
fn every_split_preserves_equality_order_and_hash_input() {
    let bytes = b"abcdefgh".repeat(20);
    let name = FieldName::from_lowercase(&bytes).unwrap();
    let value = FieldValue::new(bytes.as_slice()).unwrap();
    let shorter = FieldName::from_lowercase(&bytes[..bytes.len() - 1]).unwrap();
    let later = FieldValue::new(b"abcdefghi").unwrap();
    for split in 0..=bytes.len() {
        let (first, second) = bytes.split_at(split);
        let split_name = FieldName::from_lowercase(first.chain(second)).unwrap();
        let split_value = FieldValue::new(first.chain(second)).unwrap();
        assert_eq!(split_name, name);
        assert_eq!(split_value, value);
        assert!(split_name > shorter);
        assert!(split_value < later);
        assert_eq!(writes(&split_name), writes(&name));
        assert_eq!(writes(&split_value), writes(&value));
    }
}

#[test]
fn a_field_borrows_the_remaining_chunks_without_joining_them() {
    let a = Bytes::from_static(b"_con");
    let b = b"tent-length".as_slice();
    let mut input = a.clone().chain(b);
    input.advance(1);
    let name = FieldName::from_lowercase(input).unwrap();
    let mut view = name.as_buf();
    assert_eq!(view.chunk().as_ptr(), a[1..].as_ptr());
    view.advance(3);
    assert_eq!(view.chunk().as_ptr(), b.as_ptr());
    assert_eq!(name, FieldName::CONTENT_LENGTH);
    assert_eq!(name.to_string(), "content-length");
    assert_eq!(name.into_bytes().remaining(), 14);
}

#[test]
fn value_checks_use_the_whole_sequence() {
    let data = b"one \ttwo";
    for split in 0..=data.len() {
        let (a, b) = data.split_at(split);
        let value = FieldValue::new(a.chain(b)).unwrap();
        assert_eq!(value, FieldValue::new(data).unwrap());
        assert_eq!(format!("{value:?}"), r#"FieldValue("one \ttwo")"#);
    }
    let empty = b"".as_slice();
    assert!(FieldValue::new(empty.chain(empty)).unwrap().is_empty());
    assert_eq!(
        FieldValue::new(empty.chain(b" a".as_slice())).unwrap_err(),
        FieldValueError::LeadingWhitespace
    );
    assert_eq!(
        FieldValue::new(b"a ".as_slice().chain(empty)).unwrap_err(),
        FieldValueError::TrailingWhitespace
    );
    let invalid = b"ab".as_slice().chain(empty).chain(b"c\r".as_slice());
    assert!(matches!(
        FieldValue::new(invalid).unwrap_err(),
        FieldValueError::ControlCharacter { index: 3, character } if character.is_cr_lf_or_nul()
    ));
}

#[test]
fn one_shot_inputs_consume_the_remainder_and_normalize_only_names() {
    let mut input = b"_Ho".as_slice().chain(b"ST".as_slice());
    input.advance(1);
    assert_eq!(FieldName::from_buf(&mut input).unwrap(), FieldName::HOST);
    assert_eq!(input.remaining(), 0);
    let mut input = b"_Ho".as_slice().chain(b"ST".as_slice());
    input.advance(1);
    assert_eq!(
        FieldValue::from_buf(&mut input).unwrap().as_bytes(),
        b"HoST"
    );
    assert_eq!(input.remaining(), 0);
}

#[test]
fn contiguous_fields_borrow_the_visible_range_independently_of_other_cursors() {
    let data = Bytes::from(b"_host_".to_vec()).slice(1..5);
    let name = FieldName::from_lowercase(data.clone()).unwrap();
    let value = FieldValue::new(data.clone()).unwrap();
    let mut reader = name.as_buf();
    reader.advance(2);
    assert_eq!(reader.chunk(), b"st");
    assert!(std::ptr::eq(name.as_bytes(), &data[..]));
    assert!(std::ptr::eq(value.as_bytes(), &data[..]));
}
