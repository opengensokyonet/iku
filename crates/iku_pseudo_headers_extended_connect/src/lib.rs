//! The `:protocol` pseudo-header field contributed by Extended CONNECT
//! ([RFC 8441], [RFC 9220]).
//!
//! **Early preview (`0.1.0-alpha.1`):** Experimental API that may change
//! before stability. Also re-exported as
//! `iku::pseudo_headers_extended_connect` from the
//! [`iku`](https://docs.rs/iku) umbrella crate when `extended-connect` or
//! `pseudo-headers-extended-connect` is enabled.
//!
//! Select this crate's [`Part`] alongside [`iku_pseudo_headers::Part`] when
//! collecting HTTP/2 or HTTP/3 request pseudo-headers. When `:protocol` is
//! present, request extraction produces [`ExtendedConnect`]; when absent,
//! extraction delegates to the base HTTP request forms. Extended CONNECT
//! defines no response pseudo-header—use [`iku_pseudo_headers::Part::response`]
//! for responses.
//!
//! Include [`ProtocolField`] only once. [`iku_pseudo_headers::PseudoHeaderCollector::new`]
//! returns the collector directly and rejects conflicting names at compile time.
//! For invalid `:protocol` values, [`nitori_hetero::ErrorSum::as_error`] on
//! [`iku_pseudo_headers::PseudoHeaderValueError::as_sum`] exposes the active
//! [`iku_semantics::token::TokenError`].
//!
//! # Key items
//!
//! - [`Part`]: [`iku_pseudo_headers::PseudoHeadersPart`] declaring
//!   [`ProtocolField`].
//! - [`ProtocolField`]: marker for the `:protocol` request pseudo-header,
//!   validated as a single case-sensitive [`iku_semantics::token::Token`].
//! - [`ExtendedConnect`] and [`RequestError`]: extracted extended CONNECT
//!   pseudo-headers and validation failures.
//!
//! This crate builds in `no_std` environments with `alloc` and forbids
//! `unsafe` code.
//!
//! [RFC 8441]: https://www.rfc-editor.org/rfc/rfc8441.html
//! [RFC 9220]: https://www.rfc-editor.org/rfc/rfc9220.html
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod control;
mod request;
pub use request::{ExtendedConnect, RequestError};

use iku_pseudo_headers::{PseudoHeader, PseudoHeaderKind, PseudoHeadersPart};
use iku_semantics::token::Token;
use nitori_bytes::AsBuf;
use nitori_hetero::list::List;

/// The pseudo-header declarations for Extended CONNECT.
pub struct Part;

impl PseudoHeadersPart for Part {
    type Fields = List![ProtocolField];
}

/// The `:protocol` request pseudo-header carries one case-sensitive [`Token`].
/// A `/version` suffix is invalid.
pub struct ProtocolField;

impl PseudoHeader for ProtocolField {
    const NAME: &'static [u8] = b":protocol";
    const KIND: PseudoHeaderKind = PseudoHeaderKind::Request;
    type Value<D: AsBuf> = Token<D>;
}
