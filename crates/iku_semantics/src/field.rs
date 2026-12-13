//! Fields: names, values, lines and sections (RFC 9110 §5).
//!
//! - [`FieldName`]: a token, lowercased when it is constructed.
//! - [`FieldValue`]: bytes without control characters other than HTAB and
//!   without leading or trailing whitespace.
//! - [`Field`]: read the name and value of either kind of line.
//! - [`FieldLine`]: a line with a compression policy ([`FieldIndexing`]).
//! - [`FieldLineWithoutIndexing`]: a line without compression metadata.
//! - [`FieldSection`]: the field lines of a header or trailer section, in
//!   their order, with repeated names kept.
//! - [`list`]: the members of a list-based field value (§5.6.1).
//!
//! Use [`Field`] when a line stores its checked name and value directly.
//! [`FieldView`] also supports lines that produce checked wrappers on demand.
//! [`IndexedFieldView`] adds the indexing policy of the current line.
//! Use [`ReadField`] for the meaning of all occurrences of a particular field.
//! [`ParseField`] interprets an iterator of its checked values.
//! [`SetField`] replaces a field's complete value. [`AppendMember`] adds one
//! member to a field whose definition implements [`MemberField`].
//!
//! [`FieldName::from_lowercase`] and [`FieldValue::new`] validate the bytes
//! in place. The storage can lend a new cursor for each read through
//! [`nitori_bytes::AsBuf`], even when the field spans several chunks.
//! Use [`FieldName::from_buf`] or [`FieldValue::from_buf`] to consume a
//! one-shot buffer into an owned value.
//!
//! ```
//! use bytes::Buf;
//! use iku_semantics::field::{FieldName, FieldValue};
//! use nitori_bytes::AsBuf;
//!
//! let name = FieldName::from_lowercase(b"content-".as_slice().chain(b"length".as_slice()))?;
//! assert_eq!(name, FieldName::CONTENT_LENGTH);
//! let value = FieldValue::new(b"12".as_slice().chain(b"34".as_slice()))?;
//! let mut cursor = value.as_buf();
//! cursor.advance(2);
//! assert_eq!(cursor.chunk(), b"34");
//! assert_eq!(value.len(), 4);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod definition;
mod line;
pub mod list;
mod name;
pub(crate) mod octets;
mod rows;
mod section;
mod value;
mod view;

pub use definition::{AppendMember, FieldDefinition, MemberField, ParseField, ReadField, SetField};
pub use line::{
    Field, FieldIndexing, FieldLine, FieldLineWithoutIndexing, IndexedFieldLine, IndexedFields,
    PlainFieldLine, PlainFields, WithIndexing,
};
pub use name::{FieldName, FieldNameError, LowercaseFieldNameError};
pub use rows::{FieldRows, FieldsView, IndexedFieldRows, IndexedFieldsView, Matching};
pub use section::{FieldSection, SetCookieNotCombinableError};
pub use value::{ControlCharacter, FieldValue, FieldValueError};
pub use view::{FieldView, IndexedFieldView};
