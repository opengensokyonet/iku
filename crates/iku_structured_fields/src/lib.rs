//! Structured field values for HTTP ([RFC 9651]), for iku.
//!
//! **Early preview (`0.1.0-alpha.1`):** Experimental API that may change
//! before stability. Also re-exported as `iku::structured_fields` from the
//! [`iku`](https://docs.rs/iku) umbrella crate.
//!
//! A structured field is a field whose value has one of three shapes: an
//! item, a list or a dictionary. This package parses field lines into those
//! shapes and serializes them back, with every value checked when it is
//! constructed. The specification of a field says which shape it has and
//! what its members mean; the types of particular fields are built on these.
//!
//! - Shapes: [`Item`], [`List`] (of [`ListMember`]s, each an [`Item`] or an
//!   [`InnerList`]) and [`Dictionary`]; items and inner lists carry
//!   [`Parameters`].
//! - Bare items ([`BareItem`]): [`Integer`], [`Decimal`], [`String`],
//!   [`Token`], byte sequences, booleans, [`Date`] and display strings;
//!   [`Key`]s name dictionary members and parameters.
//! - Reading: `from_fields` parses the lines of a field in a
//!   [`FieldSection`](iku_semantics::field::FieldSection) as if they were
//!   combined (§4.2); [`List::members`] and [`Dictionary::entries`] give the
//!   members one at a time without combining, and
//!   [`List::members_from_values`] does so for lines that a caller has by
//!   value, as a field parser does. Parsing is strict: on any error the
//!   recipient ignores the whole field (§2.2).
//!   Both plain and indexed lines can be read. The parser reads each value
//!   across chunk boundaries without first joining the whole line. Byte
//!   offsets in errors are relative to that line. When a result needs to
//!   retain a byte range, the cursor decides whether to share or copy it.
//! - Writing: `to_field_value` cannot fail, since the values were checked
//!   when they were constructed.
//!
//! # Examples
//!
//! Parsing and serializing a Structured Field item:
//!
//! ```
//! use iku_semantics::field::FieldValue;
//! use iku_structured_fields::{BareItem, Item};
//!
//! let raw = FieldValue::from_static("?1")?;
//! let item = Item::from_field_value(&raw)?;
//! assert_eq!(item.bare_item(), &BareItem::Boolean(true));
//! assert_eq!(item.to_field_value(), raw);
//! # Ok::<(), Box<dyn core::error::Error>>(())
//! ```
//!
//! Parsing, updating, and re-serializing a dictionary (such as RFC 9218
//! `Priority`):
//!
//! ```
//! use iku_semantics::field::FieldValue;
//! use iku_structured_fields::{BareItem, Dictionary, Integer, Item, Key, ListMember};
//!
//! let raw = FieldValue::from_static("u=3, i")?;
//! let mut priority = Dictionary::from_field_value(&raw)?;
//! assert!(matches!(
//!     priority.get("i"),
//!     Some(ListMember::Item(item)) if *item.bare_item() == BareItem::Boolean(true)
//! ));
//!
//! priority.insert(
//!     Key::from_static("u")?,
//!     Item::new(BareItem::Integer(Integer::new(1)?)).into(),
//! );
//! assert_eq!(
//!     priority.to_field_value().expect("non-empty").as_bytes(),
//!     b"u=1, i"
//! );
//! # Ok::<(), Box<dyn core::error::Error>>(())
//! ```
//!
//! The package does not use the standard library; it needs `alloc`.
//!
//! [RFC 9651]: https://www.rfc-editor.org/rfc/rfc9651.html
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;

mod bare_item;
mod base64;
mod byte_sequence;
mod date;
mod dictionary;
mod display_string;
mod inner_list;
mod item;
mod key;
mod keyed_members;
mod lines;
mod list;
mod number;
mod parameters;
mod string;
mod syntax;
mod token;

pub use bare_item::BareItem;
pub use date::Date;
pub use dictionary::Dictionary;
pub use inner_list::{InnerList, InnerListParts};
pub use item::{Item, ItemFieldError, ItemParts};
pub use key::{InvalidKeyCharacterError, InvalidKeyStartError, Key, KeyError};
pub use keyed_members::KeyedMember;
pub use lines::FieldLinesError;
pub use list::{List, ListMember};
pub use number::{Decimal, DecimalOutOfRangeError, Integer, IntegerOutOfRangeError};
pub use parameters::Parameters;
pub use string::{InvalidStringCharacterError, String};
pub use syntax::SyntaxError;
pub use token::{InvalidTokenCharacterError, InvalidTokenStartError, Token, TokenError};
