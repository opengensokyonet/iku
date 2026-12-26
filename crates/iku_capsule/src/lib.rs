//! The Capsule Protocol ([RFC 9297] §3), for iku.
//!
//! A capsule is a type, a length and a value, carried on the data stream of
//! an HTTP request that upgrades or uses extended CONNECT: the content of the
//! DATA frames in HTTP/2 and HTTP/3, and the bytes after the upgrade in
//! HTTP/1.1. Capsules are read and written as `nitori_call` operations on a
//! `nitori_io` byte stream, so each HTTP version lends its own stream:
//!
//! - [`Capsule`] decodes a whole value of a chosen type, or keeps the source
//!   in a [`CapsulePayload`] for a caller that reads the value in steps.
//!   Encoding limits the payload to its declared length.
//! - [`read_capsule_header`] reads a [`CapsuleHeader`] ([`CapsuleType`] and
//!   length, with the widths of their encodings), or ends at the end of the
//!   stream;
//! - [`CapsuleHeader::value_limit`] wraps the stream with the value's length
//!   as its read quota. A parser can read at its own pace up to the end of
//!   the value;
//! - [`skip_capsule_value`] drops a value, or what is left of one;
//! - [`write_capsule_header`] writes a header; the caller writes the value.
//!
//! A capsule of an unknown type is read like any other; an endpoint drops it
//! and an intermediary forwards it unmodified (§3.2). The fields that say the
//! protocol is in use and the ones that it forbids are in
//! [`uses_capsule_protocol`], [`response_uses_capsule_protocol`] and
//! [`check_capsule_message_fields`].
//!
//! # Skipping unknown types with an owned source
//!
//! When passing the only source by value, first decode
//! `Capsule<CapsuleType, CapsulePayload<_>>` (with a third type argument
//! for non-unit metadata). Then call [`Capsule::try_into_type`] with the
//! protocol's type. Asking the decoder for that type directly can lose
//! the source on a mismatch because the error returns only the header.
//!
//! On [`CapsuleTypeError::Unrecognized`], take the bounded payload from
//! `error.original.payload`. At an endpoint, use [`skip_capsule_value`] to
//! discard its [remaining bytes](CapsulePayload::remaining), then call
//! [`CapsulePayload::into_source`] to read the next header. An empty payload
//! can return the source immediately. Report [`CapsuleTypeError::Changed`]
//! separately, since the local type conversion changed the code point.
//!
//! # Reading and forwarding a complete capsule
//!
//! The type and length below are both wider than necessary. A whole-value
//! decoder receives just the two payload bytes, leaving the next header
//! alone. A newly constructed capsule would use the shortest widths.
//!
//! ```
//! use iku_capsule::{Capsule, CapsuleType};
//! use nitori_codec::prelude::*;
//!
//! let wire: &[u8] = &[0x40, 5, 0x40, 2, 8, 9, 6, 0];
//! let mut input = wire;
//! let capsule = input.sync_decode_unpin::<Capsule<CapsuleType, [u8; 2]>>().unwrap();
//! assert_eq!(capsule.payload, [8, 9]);
//! assert_eq!(input, &[6, 0]);
//! let mut forwarded = Vec::new();
//! forwarded.sync_encode_unpin(capsule).unwrap();
//! assert_eq!(forwarded, &wire[..6]);
//! let mut shortest = Vec::new();
//! let fresh = Capsule::new(capsule.header.capsule_type(), capsule.payload).unwrap();
//! shortest.sync_encode_unpin(fresh).unwrap();
//! assert_eq!(shortest, [5, 2, 8, 9]);
//! ```
//!
//! # Keeping field metadata when forwarding a header
//!
//! [`read_capsule_header`] combines the metadata of the bytes of each
//! field separately. On output, [`write_capsule_header`] takes each field's
//! metadata as its write options. If the sink takes unit options, use
//! [`CapsuleHeader::without_metadata`] to keep both original widths while
//! leaving the read metadata with the caller.
//!
//! For example, suppose the source marked each field with its byte range.
//! Here the DATAGRAM type uses two bytes and the length uses one.
//!
//! ```
//! use iku_capsule::{CapsuleHeader, CapsuleType, WriteCapsuleHeaderHostExt};
//! use nitori_io::Value;
//! use sakuya_var_int::{VarInt, VarIntField, VarIntWidth};
//!
//! let header = CapsuleHeader {
//!     capsule_type: Value {
//!         value: VarIntField::new(CapsuleType::DATAGRAM, VarIntWidth::Two).unwrap(),
//!         metadata: 0usize..2,
//!     },
//!     length: Value {
//!         value: VarIntField::shortest(VarInt::from_u32(3)),
//!         metadata: 2..3,
//!     },
//! };
//! let mut out = Vec::new();
//! out.sync_write_capsule_header_unpin(header.without_metadata()).unwrap();
//! assert_eq!(out, [0x40, 0, 3]);
//! assert_eq!(header.capsule_type.metadata, 0..2);
//! assert_eq!(header.length.metadata, 2..3);
//! ```
//!
//! `tests/capsule.rs` in this package has more reading examples, including
//! forwarding the original bytes to another stream. `tests/encoding.rs` shows
//! how ordinary writes and buffer loans share the byte budget of a value.
//!
//! The package does not use the standard library; it needs `alloc`.
//!
//! [RFC 9297]: https://www.rfc-editor.org/rfc/rfc9297.html
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![feature(impl_trait_in_assoc_type)]

extern crate alloc;

mod capsule;
mod capsule_type;
mod fields;
// `#[call]` generates an operation struct, its fields and extension traits
// without documentation; the functions they come from are documented.
#[allow(missing_docs)]
mod read;
#[allow(missing_docs)]
mod write;

pub use capsule::{
    Capsule, CapsuleOutput, CapsulePayload, CapsulePayloadSink, CapsuleSink, CapsuleSinkView,
    CapsuleTypeError, ChangeCapsuleTypeError, DecodeCapsuleError, DecodeWholeCapsuleError,
    EncodeCapsuleError, NewCapsuleError, ShortCapsulePayloadError,
};
pub use capsule_type::{CapsuleHeader, CapsuleType};
pub use fields::{
    CapsuleMessageFieldError, CapsuleProtocolStatusError, capsule_protocol_field_name,
    capsule_protocol_field_value, check_capsule_message_fields, response_uses_capsule_protocol,
    uses_capsule_protocol,
};
pub use read::{
    InvalidSkipProgressError, ReadCapsuleHeader, ReadCapsuleHeaderError, ReadCapsuleHeaderExt,
    ReadCapsuleHeaderHostExt, SkipCapsuleValue, SkipCapsuleValueError, SkipCapsuleValueExt,
    SkipCapsuleValueHostExt, SkipProgress, read_capsule_header, skip_capsule_value,
};
pub use write::{
    WriteCapsuleHeader, WriteCapsuleHeaderError, WriteCapsuleHeaderExt, WriteCapsuleHeaderHostExt,
    write_capsule_header,
};
