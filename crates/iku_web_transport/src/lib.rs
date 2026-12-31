//! The parts of WebTransport that do not depend on the HTTP version, for iku.
//!
//! **Early preview (`0.1.0-alpha.1`):** Experimental API that may change
//! before stability. Requires nightly Rust (`impl_trait_in_assoc_type`).
//! Also re-exported as `iku::web_transport`
//! from the [`iku`](https://docs.rs/iku) umbrella crate when the
//! `web-transport` feature is enabled.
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
//! [`iku_capsule::CapsuleHeader`]. Use `CapsuleHeader<WebTransportCapsuleType>`
//! to require a registered type. For an extensible stream, decode with
//! [`iku_capsule::CapsuleType`] first and use [`iku_capsule::Capsule::try_into_type`]
//! to retain the payload on rejection.
//!
//! HTTP/3 uses these values on the CONNECT stream:
//!
//! - [`CloseSession`] is WT_CLOSE_SESSION (HTTP/3 §6): a 32-bit application
//!   error code and a UTF-8 message of at most 1024 bytes, which takes up the
//!   rest of the capsule. [`CloseSessionHeader`] checks the header of the
//!   capsule before the value is read, [`read_close_session`] reads the
//!   value and [`write_close_session_value`] writes it.
//! - [`DrainSession`] is WT_DRAIN_SESSION (HTTP/3 §4.7): an empty value.
//! - [`MaxData`], [`MaxStreams`], [`DataBlocked`] and [`StreamsBlocked`] are
//!   the flow control capsules (HTTP/3 §5.6): one integer each. They are
//!   payloads of [`iku_capsule::Capsule`], which checks that the integer takes
//!   up the whole value.
//!
//! All six values implement [`nitori_io::KnownLen`] and [`nitori_codec::EncodeOn`]
//! for the payload alone. To write a complete capsule, use
//! [`iku_capsule::Capsule::new`] with the corresponding type.
//!
//! For other types, decode an [`iku_capsule::Capsule`] with a bounded
//! [`iku_capsule::CapsulePayload`]. The session can interpret the value or
//! call `payload.finish().await` to skip it and recover the source.
//!
//! ## Reading a close and retaining its header
//!
//! [`CloseSessionHeader::without_metadata`] gives the value reader the
//! checked lengths and widths without moving or cloning the original
//! header's metadata. The application error code and the UTF-8 message
//! receive metadata from their own bytes. To reproduce the received
//! encoding, keep the original header. [`CloseSession::header`] builds
//! a fresh one using the shortest widths. On output,
//! [`write_close_session_value`] borrows the close value, and the metadata of
//! each of its two fields supplies the write options for just that field.
//! `tests/capsule_metadata.rs` in this package traces the byte positions and
//! options through reading and writing.
//!
//! ```
//! use iku_capsule::CapsuleHeader;
//! use nitori_codec::prelude::*;
//! use iku_web_transport::{
//!     CloseSessionHeader, ReadCloseSessionHostExt, WriteCloseSessionValueHostExt,
//! };
//! use sakuya_var_int::VarIntWidth;
//!
//! // A two-byte encoding of length 6, a four-byte code and the message "ok".
//! let wire: &[u8] = &[0x68, 0x43, 0x40, 6, 0, 0, 0, 7, b'o', b'k'];
//! let mut input = wire;
//! let header = input.sync_decode_unpin::<CapsuleHeader>().unwrap();
//! let checked = CloseSessionHeader::new(header).unwrap();
//! let close = input.sync_read_close_session_unpin(checked.without_metadata()).unwrap();
//! assert_eq!(close.application_error_code(), 7);
//! assert_eq!(close.application_error_message().as_str(), "ok");
//! assert!(input.is_empty());
//!
//! let original = checked.capsule_header();
//! let fresh = close.header().capsule_header();
//! assert_eq!(original.length_field().width(), VarIntWidth::Two);
//! assert_eq!(fresh.length_field().width(), VarIntWidth::One);
//! let mut out = Vec::new();
//! out.sync_encode_unpin(original).unwrap();
//! out.sync_write_close_session_value_unpin(&close).unwrap();
//! assert_eq!(out, wire);
//! ```
//!
//! ## Flow control
//!
//! WT_MAX_STREAMS and WT_STREAMS_BLOCKED have a capsule type for each direction
//! type of streams, so the type is given along with the value:
//!
//! ```
//! use iku_capsule::{Capsule, CapsuleType};
//! use iku_web_transport::{MaxStreams, StreamCount, WebTransportCapsuleType};
//! use nitori_codec::prelude::*;
//! use sakuya_var_int::VarInt;
//!
//! let limit = StreamCount::try_from(VarInt::from_u32(100)).unwrap();
//! let kind = WebTransportCapsuleType::MaxStreamsUnidirectional.capsule_type();
//! let capsule = Capsule::new(kind, MaxStreams::new(limit)).unwrap();
//! let mut wire = Vec::new();
//! wire.sync_encode_unpin(capsule).unwrap();
//!
//! let mut input = wire.as_slice();
//! let read: Capsule<CapsuleType, MaxStreams> = input.sync_decode_unpin().unwrap();
//! // Decoding accepts any capsule type; the type tells the direction.
//! assert_eq!(read.header.capsule_type(), kind);
//! assert_eq!(read.payload.maximum_streams(), limit);
//! ```
//!
//! If the session chooses the decoder after reading the header, call
//! `payload.decode_to_end::<MaxStreams, _>().await` on the bounded payload.
//! This rejects trailing bytes after the integer (RFC 9297 §3.3).
//!
//! What the limits count, and whether a new one increases the last, is for
//! the session to track. While flow control is not enabled for a session, it
//! ignores these capsules (HTTP/3 §5.1).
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
#![feature(impl_trait_in_assoc_type)]

extern crate alloc;

mod available_protocols;
mod capsule_type;
mod close_session;
mod drain_session;
mod flow_control;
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
pub use flow_control::{
    DataBlocked, DecodeMaximumStreamsError, MaxData, MaxStreams, StreamCount, StreamCountError,
    StreamsBlocked,
};
pub use selected_protocol::{SelectedProtocol, SelectedProtocolError, SelectedProtocolKey};
