//! Typed HTTP pseudo-header declarations and collection.
//!
//! **Early preview (`0.1.0-alpha.1`):** Experimental API that may change
//! before stability. Also re-exported as `iku::pseudo_headers` from the
//! [`iku`](https://docs.rs/iku) umbrella crate.
//!
//! These are the typed pseudo-header fields shared by HTTP/2 and HTTP/3, with
//! one slot for each field in the selection.
//!
//! # Collecting a section
//!
//! Select a flat list of pseudo-header markers for a
//! [`PseudoHeaderCollector`]. [`PseudoHeaderCollector::new`] returns the
//! collector directly. Duplicate declarations fail at compile time.
//! The base [`Part`] declares the HTTP fields; the
//! part for extended CONNECT, in the `iku_pseudo_headers_extended_connect`
//! package, contributes only `:protocol`. Each occupied slot holds a checked
//! value and its indexing policy, and the collector checks the name,
//! direction, repetition and syntax of each field. Once the section is
//! complete, pass the collector to `Part::request` in the selected package.
//! For a response, use [`Part::response`] of the base part with either
//! selection.
//!
//! [`RequestPseudoHeaders::into_control`] moves the selected storage into
//! indexed request control data. The HTTP version checks `Host` against
//! `:authority` before the conversion, and passes the checked host authority
//! with its policy as a fallback, in the storage selected for `:authority`;
//! [`HostField::from_indexed_fields`](iku_semantics::host::HostField::from_indexed_fields)
//! retains the policy of the actual line. An explicit `:authority` always
//! keeps its own policy. An ordinary CONNECT must supply `:authority` with a
//! port.
//!
//! Converting a control reference back to pseudo-headers clones the stored
//! components. Specify the destination storage, for example
//! `RequestPseudoHeaders::<Uniform<Bytes>>::from(&control)`, because several
//! storage selections can produce the same control type. Removing indexing
//! policies moves the components and preserves borrowed inputs.
//!
//! # Storage
//!
//! The default storage is [`Uniform`]`<Bytes>`. Implement [`StorageFor`]`<F>`
//! to choose the storage of each marker `F` separately. For each call to
//! [`PseudoHeaderCollector::read_field`], every slot must be able to construct
//! its storage from the same input type `V` via `From<V>`. Only the matching
//! slot performs the conversion, and the caller supplies one complete value.
//!
//! The collector passes the selected storage by value to
//! [`ParsePseudoHeaderValue::parse_value`]. Built-in parsers need only
//! [`AsBuf`], so a [`bytes::buf::Chain`] can keep both segments borrowed.
//! Declaring a [`PseudoHeader`] or inspecting its slot requires no parser.
//!
//! # Spelling and comparison
//!
//! Use `encoded()` for a synchronous [`bytes::Buf`] cursor, `encoded_len()`
//! for its byte count and `to_bytes()` for an owned encoding.
//! Raw access preserves the input spelling. When encoded, schemes and hosts
//! are lowercase and ports use decimal digits without leading zeros; the
//! spelling of the method, path, query and protocol is preserved. Comparisons
//! and hashing ignore ASCII case in the scheme and host. The `:protocol`
//! value is a single case-sensitive token. Use
//! [`Authority::eq_normalized`](iku_uri::Authority::eq_normalized) to account
//! for default ports, IP addresses and percent-encoded unreserved characters.
//!
//! ```
//! use bytes::{BufMut, Bytes};
//! use iku_pseudo_headers::ParsePseudoHeaderValue;
//! use iku_uri::Scheme;
//!
//! let scheme = Scheme::parse_value(Bytes::from_static(b"HtTpS"))?;
//! let mut output = Vec::with_capacity(scheme.encoded_len());
//! output.put(scheme.encoded());
//! assert_eq!(output, b"https");
//! assert_eq!(scheme.to_bytes(), output);
//! assert_eq!(scheme.as_bytes(), b"HtTpS");
//! # Ok::<(), iku_uri::SchemeError>(())
//! ```
//!
//! The package does not use the standard library; it needs `alloc`.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use iku_semantics::{method::Method, status::StatusCode};
use iku_uri::{Authority, Scheme};
use nitori_bytes::AsBuf;
use nitori_hetero::list::List;

mod collector;
mod control;
mod path;
mod request;
mod value;

pub use collector::{
    PseudoHeaderCollector, PseudoHeaderList, PseudoHeaderValueError, ReadPseudoHeaderError,
    ReadPseudoHeaderList, StorageFor, Uniform,
};
pub use control::IntoRequestControlError;
pub use path::Path;
pub use request::{MissingStatusError, RequestPseudoHeaders, RequestPseudoHeadersError};
pub use value::ParsePseudoHeaderValue;

/// The message direction in which a pseudo-header is allowed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PseudoHeaderKind {
    /// Request fields.
    Request,
    /// Response fields.
    Response,
}

/// A pseudo-header's name, direction, and value family.
pub trait PseudoHeader {
    /// The wire name, including the leading colon.
    const NAME: &'static [u8];

    /// The message direction in which the field is allowed.
    const KIND: PseudoHeaderKind;

    /// The value stored in the field's slot.
    type Value<D: AsBuf>;
}

/// The pseudo-header declarations contributed by one protocol part.
pub trait PseudoHeadersPart {
    /// The part's flat list of pseudo-header marker types.
    type Fields: List;
}

/// The pseudo-headers shared by HTTP/2 and HTTP/3.
pub struct Part;

impl PseudoHeadersPart for Part {
    type Fields = List![
        MethodField,
        SchemeField,
        AuthorityField,
        PathField,
        StatusField
    ];
}

/// The `:method` request pseudo-header.
pub struct MethodField;

/// The `:scheme` request pseudo-header.
pub struct SchemeField;

/// The `:authority` request pseudo-header.
pub struct AuthorityField;

/// The `:path` request pseudo-header.
pub struct PathField;

/// The `:status` response pseudo-header.
pub struct StatusField;

macro_rules! pseudo_header {
    ($field:ident, $name:literal, $kind:ident, $data:ident => $value:ty) => {
        impl PseudoHeader for $field {
            const NAME: &'static [u8] = $name;
            const KIND: PseudoHeaderKind = PseudoHeaderKind::$kind;
            type Value<$data: AsBuf> = $value;
        }
    };
}

pseudo_header!(MethodField, b":method", Request, D => Method<D>);
pseudo_header!(SchemeField, b":scheme", Request, D => Scheme<D>);
pseudo_header!(AuthorityField, b":authority", Request, D => Authority<D>);
pseudo_header!(PathField, b":path", Request, D => Path<D>);
pseudo_header!(StatusField, b":status", Response, D => StatusCode);
