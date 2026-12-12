//! The pseudo-header contributed by Extended CONNECT.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod control;
mod request;
pub use request::{ExtendedConnect, RequestError};

use iku_pseudo_headers::{PseudoHeader, PseudoHeaderKind, PseudoHeadersPart};
use iku_semantics::protocol::Protocol;
use nitori_bytes::AsBuf;
use nitori_hetero::list::List;

/// The pseudo-header declarations for Extended CONNECT.
pub struct Part;

impl PseudoHeadersPart for Part {
    type Fields = List![ProtocolField];
}

/// The `:protocol` request pseudo-header.
pub struct ProtocolField;

impl PseudoHeader for ProtocolField {
    const NAME: &'static [u8] = b":protocol";
    const KIND: PseudoHeaderKind = PseudoHeaderKind::Request;
    type Value<D: AsBuf> = Protocol<D>;
}
