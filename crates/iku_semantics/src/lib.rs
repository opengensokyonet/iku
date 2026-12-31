//! The value types of HTTP semantics ([RFC 9110]) that HTTP/1.1, HTTP/2 and
//! HTTP/3 share, for iku.
//!
//! **Early preview (`0.1.0-alpha.1`):** Experimental API that may change
//! before stability. Also re-exported as `iku::semantics` from the
//! [`iku`](https://docs.rs/iku) umbrella crate.
//!
//! The package models the head of a message: its control data and its header
//! or trailer section. Content is not here: each HTTP version carries content
//! as a byte stream of its own. Every value is checked when it is constructed,
//! so a value of these types always satisfies the rules of RFC 9110 that do not
//! depend on the HTTP version; the rules of one version (lowercase field names
//! and pseudo-header fields in HTTP/2 and HTTP/3, the request line of
//! HTTP/1.1) are checked by that version before it constructs these values.
//!
//! The `iku_semantics_extended_connect` package supplies the extended CONNECT
//! request form. Its `:protocol` value is one case-sensitive [`token::Token`]
//! ([RFC 8441] §4, [RFC 9220] §3).
//!
//! - [`token`]: tokens ([`token::Token`], RFC 9110 §5.6.2), which methods and
//!   field names are made of.
//! - [`field`]: field names ([`field::FieldName`]), field values
//!   ([`field::FieldValue`]), field lines with or without an indexing policy
//!   ([`field::FieldLine`], [`field::FieldLineWithoutIndexing`]), and field sections
//!   ([`field::FieldSection`]), with the members of list-based field values.
//! - [`method`]: request methods ([`method::Method`]).
//! - [`status`]: status codes ([`status::StatusCode`]).
//! - [`target`]: request targets ([`target::RequestTarget`]), made of the
//!   parts of a target URI that the `iku_uri` package checks ([RFC 3986]).
//! - [`protocol`]: protocol names with optional versions for HTTP Upgrade
//!   ([`protocol::Protocol`], RFC 9110 §7.8).
//! - [`head`]: request heads ([`head::RequestHead`]) and response heads
//!   ([`head::ResponseHead`]).
//! - The fields that each HTTP version checks or removes:
//!   [`content_length`] ([`content_length::ContentLength`], RFC 9110 §8.6),
//!   [`host`] ([`host::HostField`], §7.2), [`te`] (§10.1.4) and
//!   [`connection`] (connection options and connection-specific fields,
//!   §7.6.1).
//!
//! # Request and response heads
//!
//! [`head::HeadTypes`] selects the request control data, the response control
//! data and the ordinary field line for a pair of heads. The HTTP request
//! forms are alternatives in one flat sum: [`head::HttpRequestControl`] for
//! plain requests and [`head::IndexedHttpRequestControl`] for requests with
//! compression policies. The corresponding status values are
//! [`status::StatusCode`] and [`field::WithIndexing`]`<StatusCode>`.
//!
//! Import the constructor trait for the form you need, such as
//! [`head::StandardRequests`] for `standard`, or the corresponding indexed
//! trait, such as [`head::IndexedStandardRequests`] for
//! `standard_with_indexing_policy`, to supply the policies explicitly;
//! indexed control data made from plain values allows indexing.
//! [`head::HttpRequests::new`] accepts a method and a request target when
//! all the ordinary HTTP forms are available. Use the constructor traits for
//! requests with a fixed method, and name the result type when the method
//! storage cannot be inferred.
//!
//! [`head::IndexedHttpRequestControl`]`<M, S, A, P>` selects the storage of
//! the method, the scheme, the authority and the path with its query. Each
//! defaults to [`Bytes`](bytes::Bytes). The URI target uses just `S`, `A`
//! and `P`. The alternatives share `M`, so that a generic reader can borrow
//! a [`method::Method`]`<M>` from any of them. CONNECT and OPTIONS for the
//! asterisk target borrow fixed method tokens.
//!
//! On indexed control data, [`head::IndexedRequestControl`] borrows the
//! policies with `indexing_ref`, lets you change them one at a time with
//! `indexing_mut` and copies them with `indexing`; both borrowed views
//! support [`head::IntoOwnedIndexing::into_owned`]. Keep the indexed head when
//! forwarding with compression: `try_into_plain` on an indexed head drops
//! the policies and joins repeated Cookie lines.
//!
//! A reader can take a whole request or response through
//! [`head::RequestControl`] or [`head::ResponseControl`]; the indexed
//! traits give access to the policies independently of the ordinary field
//! lines.
//!
//! # Reading and setting fields
//!
//! [`field::FieldView`] reads a line that supplies checked names and values
//! on demand, and [`field::FieldsView`] gives the `rows` of a section or a
//! head, or those `matching` one name, in section order. Where indexing
//! policies are kept, [`field::IndexedFieldsView`] reads them along with the
//! lines. [`field::FieldRows`] says how long a line stays borrowed and how
//! to implement the iteration.
//!
//! [`field::ReadField`] reads a field by its key from a section or a whole
//! head. For example, reading [`content_length::ContentLengthKey`] checks
//! that all the lengths agree. With [`host::HostKey`], the built-in heads
//! give `Ok(None)` for a missing `Host`, `Ok(Some(HostField::Empty))` for an
//! empty one and an error for repeated lines. A custom head can lend a value
//! that it has already checked, and a generic reader can call
//! [`Borrow::borrow`](core::borrow::Borrow::borrow) on an owned or a borrowed
//! result alike.
//!
//! Use [`field::ParseField`] when you already have the values of one field in
//! section order: `HostKey::parse_field` consumes an iterator of
//! [`field::FieldValue`]`<D>` and keeps the original storage in
//! [`host::HostField`]`<D>`.
//!
//! A head can implement [`field::SetField`] to accept a complete typed value,
//! and, for a [`field::MemberField`], [`field::AppendMember`] to add one
//! member after the existing ones. Adding a member need not add a line;
//! [`field::FieldSection::append`] appends a complete line. A field
//! definition in another package replaces the lines of a field by the same
//! rules as the setters of `ContentLengthKey` and `HostKey`, with
//! [`field::FieldSection::replace_group`] on a section of lines without
//! indexing policies and [`field::FieldSection::replace_indexed_group`] on a
//! section of indexed lines.
//!
//! [`head::RequestHead`] and [`head::ResponseHead`] forward each of these
//! operations to the field section and return its result unchanged. The edits
//! leave the control data intact: setting `Host` leaves the request target
//! and its indexing policies unchanged even if the original `Host` supplied
//! the target authority. The HTTP version is responsible for consistency
//! between the target and the fields that it writes.
//!
//! On a [`field::FieldSection`] of [`field::FieldLine`] or
//! [`field::FieldLineWithoutIndexing`], setting `ContentLengthKey` or
//! `HostKey` replaces all occurrences with one line, in the field's serialized
//! spelling, at the position of the first occurrence, or appends it if the
//! field was absent. Other lines keep their relative order and policies. A
//! new indexed line takes the strictest policy of the old lines of that name
//! (`Never`, then `NoInsert`, then `Allow`); only a field with no previous
//! occurrence uses [`field::FieldIndexing::default_for`].
//!
//! If `set_field` or `append_member` returns an error, including one from
//! reading the original fields, the head must still expose the same control
//! data, the same field lines in the same order, the same indexing policies
//! and the same typed read results.
//!
//! # Example
//!
//! ```
//! use iku_semantics::{
//!     content_length::{ContentLength, ContentLengthKey},
//!     field::{
//!         FieldIndexing, FieldLine, FieldName, FieldSection, FieldValue, ReadField, SetField,
//!     },
//!     host::{HostField, HostKey},
//! };
//!
//! let mut fields: FieldSection = FieldSection::new();
//! fields.append(FieldLine::with_default_indexing(
//!     FieldName::HOST,
//!     FieldValue::from_static("example.org")?,
//! ));
//! fields.append(FieldLine::with_default_indexing(
//!     FieldName::CONTENT_LENGTH,
//!     FieldValue::from_static("42, 42")?,
//! ));
//! assert_eq!(
//!     fields.read_field(ContentLengthKey)?,
//!     Some(ContentLength::new(42))
//! );
//! assert!(matches!(
//!     fields.read_field(HostKey)?,
//!     Some(HostField::Authority(_))
//! ));
//! assert_eq!(
//!     FieldIndexing::default_for(&FieldName::AUTHORIZATION),
//!     FieldIndexing::Never
//! );
//! let Ok(()) = fields.set_field(ContentLengthKey, ContentLength::new(42));
//! # Ok::<(), Box<dyn core::error::Error>>(())
//! ```
//!
//! The package does not use the standard library; it needs `alloc`.
//!
//! [RFC 3986]: https://www.rfc-editor.org/rfc/rfc3986.html
//! [RFC 8441]: https://www.rfc-editor.org/rfc/rfc8441.html
//! [RFC 9110]: https://www.rfc-editor.org/rfc/rfc9110.html
//! [RFC 9220]: https://www.rfc-editor.org/rfc/rfc9220.html
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;

// Compare, hash and format requests and targets through their checked fields.
// Deriving these traits would also require them on the storage parameters.
macro_rules! request_component_traits {
    ($target:ident<$($lifetime:lifetime,)? $($data:ident),+> { $first:ident $(, $field:ident)* }) => {
        impl<$($lifetime,)? $($data: nitori_bytes::AsBuf),+> core::fmt::Debug
            for $target<$($lifetime,)? $($data),+>
        {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.debug_struct(stringify!($target))
                    .field(stringify!($first), &self.$first)
                    $(.field(stringify!($field), &self.$field))*
                    .finish()
            }
        }

        impl<$($lifetime,)? $($data: nitori_bytes::AsBuf),+> PartialEq
            for $target<$($lifetime,)? $($data),+>
        {
            fn eq(&self, other: &Self) -> bool {
                self.$first == other.$first $(&& self.$field == other.$field)*
            }
        }

        impl<$($lifetime,)? $($data: nitori_bytes::AsBuf),+> Eq
            for $target<$($lifetime,)? $($data),+>
        {}

        impl<$($lifetime,)? $($data: nitori_bytes::AsBuf),+> core::hash::Hash
            for $target<$($lifetime,)? $($data),+>
        {
            fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
                core::hash::Hash::hash(&self.$first, state);
                $(core::hash::Hash::hash(&self.$field, state);)*
            }
        }
    };
}

mod chars;

pub mod connection;
pub mod content_length;
pub mod field;
pub mod head;
pub mod host;
pub mod method;
pub mod protocol;
pub mod status;
pub mod target;
pub mod te;
pub mod token;
