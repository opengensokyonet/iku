//! The parts of WebTransport that do not depend on the HTTP version, for iku.
//!
//! WebTransport over HTTP/3 ([draft-ietf-webtrans-http3-17]) and over HTTP/2
//! ([draft-ietf-webtrans-http2-16]) share two things that live on the
//! request that opens the session: capsules on its data stream, and the
//! application protocol negotiation of HTTP/3 §3.3, which the HTTP/2
//! draft takes over by reference. This package has both, so that each HTTP
//! version builds on one definition.
//!
//! # Capsules
//!
//! [`WebTransportCapsuleType`] lists the capsule types that the two drafts
//! register, as the union of their code points; the capsule header itself is
//! [`iku_capsule::CapsuleHeader`]. The values of two of them are read and
//! written here, the two that HTTP/3 uses on the CONNECT stream and that
//! the other types do not need:
//!
//! - [`CloseSession`] is WT_CLOSE_SESSION (HTTP/3 §6): a 32-bit application
//!   error code and a UTF-8 message of at most 1024 bytes, which takes up the
//!   rest of the capsule. [`CloseSessionHeader`] checks the header of the
//!   capsule before the value is read, [`read_close_session`] reads the
//!   value and [`write_close_session_value`] writes it.
//! - [`DrainSession`] is WT_DRAIN_SESSION (HTTP/3 §4.7): an empty value.
//!
//! The values of the other types, including the flow control capsules and the
//! capsules of WebTransport over HTTP/2, are not read here. A capsule whose
//! type is not one of those two is read as any capsule is, with
//! [`iku_capsule::read_capsule_header`], and its value is read by the one that
//! knows it or dropped with [`iku_capsule::skip_capsule_value`].
//!
//! # Fields
//!
//! [`AvailableProtocolsKey`] (WT-Available-Protocols, a list that the client
//! sends in its CONNECT request) and [`SelectedProtocolKey`] (WT-Protocol, an
//! item that the server may send in a successful response) name the two
//! fields of HTTP/3 §3.3. They are field definitions of `iku_semantics`:
//! `read_field` reads them from a request or a response head and from a field
//! section, and `set_field` sets them, in the same way as `Content-Length`.
//! Reading tells apart a field that is absent, one that is valid and one that
//! is invalid.
//!
//! §3.3 treats a field that is malformed, or has a member that is not a
//! String, as ignored, so that the negotiation stays optional. Reading
//! reports such a field as invalid, with the reason, and the caller that
//! follows §3.3 treats it as absent. Parameters have no semantics and are
//! ignored. The package does not choose a protocol: which protocol is
//! preferred, and whether the protocol of a response is among the ones that
//! the client offered, is for the application to decide.
//!
//! The package does not use the standard library; it needs `alloc`.
//!
//! [draft-ietf-webtrans-http3-17]: https://datatracker.ietf.org/doc/html/draft-ietf-webtrans-http3-17
//! [draft-ietf-webtrans-http2-16]: https://datatracker.ietf.org/doc/html/draft-ietf-webtrans-http2-16
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]
// CloseSessionHeader::capsule_header moves the complete header, including
// non-Copy metadata, out of a checked header in const contexts.
#![feature(const_precise_live_drops)]
#![feature(impl_trait_in_assoc_type)]

extern crate alloc;

mod available_protocols;
mod capsule_type;
mod close_session;
mod drain_session;
mod selected_protocol;

pub use available_protocols::{AvailableProtocols, AvailableProtocolsError, AvailableProtocolsKey};
pub use capsule_type::WebTransportCapsuleType;
pub use close_session::{
    ApplicationErrorMessage, ApplicationErrorMessageTooLongError, CloseSession, CloseSessionHeader,
    CloseSessionHeaderError, CloseSessionTooShortError, ReadCloseSession, ReadCloseSessionError,
    ReadCloseSessionExt, ReadCloseSessionHostExt, WriteCloseSessionValue,
    WriteCloseSessionValueError, WriteCloseSessionValueExt, WriteCloseSessionValueHostExt,
    read_close_session, write_close_session_value,
};
pub use drain_session::{DrainSession, DrainSessionHeaderError, DrainSessionNotEmptyError};
pub use selected_protocol::{SelectedProtocol, SelectedProtocolError, SelectedProtocolKey};
