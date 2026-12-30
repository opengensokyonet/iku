//! The pseudo-header contributed by Extended CONNECT.
//!
//! This is the `:protocol` pseudo-header field of extended CONNECT
//! ([RFC 8441], [RFC 9220]). Select its [`Part`] together with the base part
//! of [`iku_pseudo_headers`]. With extended CONNECT enabled, the result of
//! reading a request is a sum of the base request forms and
//! [`ExtendedConnect`]. An absent `:protocol` delegates to the base rules.
//! The extension contributes no response form: use
//! [`iku_pseudo_headers::Part::response`].
//!
//! The package does not use the standard library; it needs `alloc`.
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
