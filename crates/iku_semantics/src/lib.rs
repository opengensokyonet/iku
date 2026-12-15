//! The value types of HTTP semantics ([RFC 9110]) that HTTP/1.1, HTTP/2 and
//! HTTP/3 share, for iku.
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
//! request form. Its protocol token is also used for HTTP Upgrade (§7.8).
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
//! - [`protocol`]: the protocol of an extended CONNECT request
//!   ([`protocol::Protocol`], [RFC 8441] §4, [RFC 9220]).
//! - [`head`]: request heads ([`head::RequestHead`]) and response heads
//!   ([`head::ResponseHead`]).
//! - The fields that each HTTP version checks or removes:
//!   [`content_length`] ([`content_length::ContentLength`], RFC 9110 §8.6),
//!   [`host`] ([`host::HostField`], §7.2), [`te`] (§10.1.4) and
//!   [`connection`] (connection options and connection-specific fields,
//!   §7.6.1).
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
#![feature(impl_trait_in_assoc_type)]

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
mod codec;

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
