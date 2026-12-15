//! Typed HTTP pseudo-header declarations and collection.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![feature(impl_trait_in_assoc_type)]

use iku_semantics::{method::Method, status::StatusCode};
use iku_uri::{Authority, Scheme};
use nitori_bytes::AsBuf;
use nitori_hetero::list::List;

mod collector;
mod control;
mod path;
mod request;

pub use collector::{
    DuplicatePseudoHeaderNameError, PseudoHeaderCollector, PseudoHeaderList,
    PseudoHeaderValueError, ReadPseudoHeaderError, ReadPseudoHeaderList, StorageFor, Uniform,
};
pub use control::IntoRequestControlError;
pub use path::Path;
pub use request::{MissingStatusError, RequestPseudoHeaders, RequestPseudoHeadersError};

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
