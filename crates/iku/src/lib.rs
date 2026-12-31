//! Version-independent HTTP building blocks for Open Gensokyo Network.
//!
//! This crate is a thin `no_std` (with `alloc`) umbrella over nine protocol
//! subcrates (`iku_*`), forbidding `unsafe` code. Depend on `iku` for a single
//! entry point controlled by Cargo features, or depend on the fine-grained
//! `iku_*` subcrates directly to minimize dependency edges.
//!
//! **Early preview (`0.1.0-alpha.1`):** APIs are experimental and may change
//! before stability. Enabling `capsule` or `web-transport` (or `full`)
//! requires nightly Rust (`impl_trait_in_assoc_type`, and
//! `const_precise_live_drops` for `web-transport`).
//!
//! # Feature flags
//!
//! - `uri` *(enabled by default)*: re-exports `iku_uri` as `iku::uri`
//!   (target URI components for HTTP, RFC 3986).
//! - `semantics` *(enabled by default; implies `uri`)*: re-exports
//!   `iku_semantics` as `iku::semantics` (checked HTTP message head types,
//!   RFC 9110).
//! - `pseudo-headers` *(enabled by default; implies `semantics`)*:
//!   re-exports `iku_pseudo_headers` as `iku::pseudo_headers` (typed HTTP/2
//!   and HTTP/3 pseudo-header collection).
//! - `field-coding` *(enabled by default)*: re-exports `iku_field_coding` as
//!   `iku::field_coding` (prefixed integers and static Huffman coding for
//!   HPACK and QPACK, RFC 7541 and RFC 9204).
//! - `structured-fields` *(enabled by default; implies `semantics`)*:
//!   re-exports `iku_structured_fields` as `iku::structured_fields`
//!   (Structured Field Values, RFC 9651).
//! - `semantics-extended-connect` *(opt-in; implies `semantics`)*:
//!   re-exports `iku_semantics_extended_connect` as
//!   `iku::semantics_extended_connect` (Extended CONNECT request control
//!   data, RFC 8441 / RFC 9220).
//! - `pseudo-headers-extended-connect` *(opt-in; implies `pseudo-headers`
//!   and `semantics-extended-connect`)*: re-exports
//!   `iku_pseudo_headers_extended_connect` as
//!   `iku::pseudo_headers_extended_connect` (the `:protocol` pseudo-header).
//! - `extended-connect` *(opt-in)*: enables both
//!   `semantics-extended-connect` and `pseudo-headers-extended-connect`.
//! - `capsule` *(opt-in; implies `structured-fields`)*: re-exports
//!   `iku_capsule` as `iku::capsule` (the Capsule Protocol, RFC 9297 §3).
//! - `web-transport` *(opt-in; implies `capsule`)*: re-exports
//!   `iku_web_transport` as `iku::web_transport` (version-independent
//!   WebTransport capsules and negotiation fields).
//! - `full` *(opt-in)*: enables all features above.
//!
//! # Module overview
//!
//! - `uri`: `Scheme`, `Authority`, `Host`, and `PathAndQuery`.
//! - `semantics`: `token`, `field`, `method`, `status`, `target`, `protocol`,
//!   `head`, `content_length`, `host`, `te`, and `connection`.
//! - `semantics_extended_connect`: `ExtendedConnect`,
//!   `IndexedExtendedConnect`, and constructor traits.
//! - `pseudo_headers`: `PseudoHeaderCollector`, `RequestPseudoHeaders`, and
//!   base HTTP/2 + HTTP/3 pseudo-header markers.
//! - `pseudo_headers_extended_connect`: `ProtocolField` (`:protocol`) and
//!   `ExtendedConnect` pseudo-header extraction.
//! - `field_coding`: `integer`, `huffman`, and `InsufficientCapacityError`.
//! - `structured_fields`: `Item`, `List`, `Dictionary`, `BareItem`,
//!   `Parameters`, and checked scalar types.
//! - `capsule`: `Capsule`, `CapsuleHeader`, `CapsulePayload`, `CapsuleType`,
//!   and `Capsule-Protocol` field checks.
//! - `web_transport`: `WebTransportCapsuleType`, `CloseSession`,
//!   `DrainSession`, flow-control capsules (`MaxData`, `MaxStreams`,
//!   `DataBlocked`, `StreamsBlocked`), and `AvailableProtocolsKey` /
//!   `SelectedProtocolKey`.
//!
//! # Examples
//!
//! Parsing and normalizing RFC 3986 target URI components:
//!
//! ```rust
//! # #[cfg(feature = "uri")]
//! # fn main() -> Result<(), Box<dyn core::error::Error>> {
//! use core::net::Ipv6Addr;
//! use iku::uri::{Authority, Host, PathAndQuery, Scheme};
//!
//! let scheme = Scheme::from_static("HtTpS")?;
//! let explicit = Authority::new(b"Example.ORG:443")?;
//! let implicit = Authority::new(b"example.org")?;
//! let ipv6 = Authority::new(b"[::1]:8443")?;
//! let target = PathAndQuery::from_static("/items?page=1")?;
//!
//! assert_eq!(scheme.to_bytes(), b"https".as_slice());
//! assert!(explicit.eq_normalized(&implicit, &scheme));
//! assert_eq!(ipv6.host(), Host::Ipv6(Ipv6Addr::LOCALHOST));
//! assert_eq!(target.path(), b"/items");
//! assert_eq!(target.query(), Some(b"page=1".as_slice()));
//! assert!(Authority::new(b"user@example.org").is_err());
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "uri"))]
//! # fn main() {}
//! ```
//!
//! Parsing, updating, and serializing an RFC 9651 Structured Field dictionary:
//!
//! ```rust
//! # #[cfg(feature = "structured-fields")]
//! # fn main() -> Result<(), Box<dyn core::error::Error>> {
//! use iku::semantics::field::FieldValue;
//! use iku::structured_fields::{BareItem, Dictionary, Integer, Item, Key, ListMember};
//!
//! let raw = FieldValue::from_static("u=3, i")?;
//! let mut priority = Dictionary::from_field_value(&raw)?;
//! assert!(matches!(
//!     priority.get("i"),
//!     Some(ListMember::Item(item)) if *item.bare_item() == BareItem::Boolean(true)
//! ));
//!
//! priority.insert(
//!     Key::from_static("u")?,
//!     Item::new(BareItem::Integer(Integer::new(1)?)).into(),
//! );
//! assert_eq!(
//!     priority.to_field_value().expect("non-empty").as_bytes(),
//!     b"u=1, i"
//! );
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "structured-fields"))]
//! # fn main() {}
//! ```
//!
//! Validating and normalizing a forwarded HTTP request by collecting HTTP/2
//! or HTTP/3 pseudo-headers, checking `Host` against `:authority`, and
//! collapsing repeated `Content-Length` lines:
//!
//! ```rust
//! # #[cfg(feature = "pseudo-headers")]
//! # fn main() -> Result<(), Box<dyn core::error::Error>> {
//! use iku::pseudo_headers::{
//!     Part, PseudoHeaderCollector, PseudoHeaderKind, PseudoHeadersPart, RequestPseudoHeaders,
//! };
//! use iku::semantics::{
//!     content_length::{ContentLength, ContentLengthKey},
//!     field::{
//!         FieldIndexing, FieldLine, FieldName, FieldSection, FieldValue, ReadField, SetField,
//!     },
//!     host::{HostField, HostKey},
//! };
//!
//! type Fields = <Part as PseudoHeadersPart>::Fields;
//! let mut collector = PseudoHeaderCollector::<Fields>::new(PseudoHeaderKind::Request)?;
//! for (line, (name, value, indexing)) in [
//!     (b":method".as_slice(), b"POST".as_slice(), FieldIndexing::Allow),
//!     (b":scheme", b"https", FieldIndexing::Allow),
//!     (b":authority", b"example.org:443", FieldIndexing::Never),
//!     (b":path", b"/api?item=1", FieldIndexing::NoInsert),
//! ]
//! .into_iter()
//! .enumerate()
//! {
//!     collector.read_field(line, name, value.to_vec(), indexing)?;
//! }
//!
//! let RequestPseudoHeaders::Standard {
//!     method,
//!     scheme,
//!     authority: Some(authority),
//!     path,
//! } = Part::request(collector)?
//! else {
//!     unreachable!("standard request");
//! };
//! assert_eq!(method.value.as_bytes(), b"POST");
//! assert_eq!(authority.indexing, FieldIndexing::Never);
//! assert_eq!(path.value.as_bytes(), b"/api?item=1");
//!
//! let mut fields: FieldSection = FieldSection::new();
//! fields.append(FieldLine::with_default_indexing(
//!     FieldName::HOST,
//!     FieldValue::from_static("Example.ORG")?,
//! ));
//! fields.append(FieldLine::with_default_indexing(
//!     FieldName::CONTENT_LENGTH,
//!     FieldValue::from_static("42, 42")?,
//! ));
//!
//! let Some(HostField::Authority(host)) = fields.read_field(HostKey)? else {
//!     unreachable!("present Host authority");
//! };
//! assert!(host.eq_normalized(&authority.value, &scheme.value));
//! assert_eq!(
//!     fields.read_field(ContentLengthKey)?,
//!     Some(ContentLength::new(42))
//! );
//! let Ok(()) = fields.set_field(ContentLengthKey, ContentLength::new(42));
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "pseudo-headers"))]
//! # fn main() {}
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

#[cfg(feature = "uri")]
pub use iku_uri as uri;

#[cfg(feature = "semantics")]
pub use iku_semantics as semantics;

#[cfg(feature = "semantics-extended-connect")]
pub use iku_semantics_extended_connect as semantics_extended_connect;

#[cfg(feature = "pseudo-headers")]
pub use iku_pseudo_headers as pseudo_headers;

#[cfg(feature = "pseudo-headers-extended-connect")]
pub use iku_pseudo_headers_extended_connect as pseudo_headers_extended_connect;

#[cfg(feature = "field-coding")]
pub use iku_field_coding as field_coding;

#[cfg(feature = "structured-fields")]
pub use iku_structured_fields as structured_fields;

#[cfg(feature = "capsule")]
pub use iku_capsule as capsule;

#[cfg(feature = "web-transport")]
pub use iku_web_transport as web_transport;
