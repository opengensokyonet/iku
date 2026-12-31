//! Target URI components used by HTTP ([RFC 3986]), checked at construction.
//!
//! **Early preview (`0.1.0-alpha.1`):** Experimental API that may change
//! before stability. Also re-exported as `iku::uri` from the
//! [`iku`](https://docs.rs/iku) umbrella crate.
//!
//! HTTP identifies a request target with a URI (RFC 9110 §4, §7.1), and
//! HTTP/1.1, HTTP/2, and HTTP/3 carry its components: the scheme, the
//! authority, and the path with its optional query. This crate models those
//! parts only; fragments, relative references, and reference resolution are
//! outside its scope.
//!
//! - [`Scheme`]: preserves original spelling and encodes as lowercase ASCII.
//! - [`Authority`]: a [`Host`] and optional port, rejecting userinfo
//!   (RFC 9110 §4.2.4).
//! - [`PathAndQuery`]: an absolute path with an optional query (as carried
//!   in `:path` and HTTP/1.1 origin-form), or an empty path for schemes
//!   other than `http` and `https`.
//!
//! # Example
//!
//! ```
//! use core::net::Ipv6Addr;
//! use iku_uri::{Authority, Host, PathAndQuery, Scheme};
//!
//! let scheme = Scheme::from_static("HtTpS")?;
//! let explicit = Authority::new(b"Example.ORG:443")?;
//! let implicit = Authority::new(b"example.org")?;
//! let ipv6 = Authority::new(b"[::1]:8443")?;
//! let target = PathAndQuery::from_static("/search?q=rust")?;
//!
//! assert_eq!(scheme.to_bytes(), b"https".as_slice());
//! assert!(explicit.eq_normalized(&implicit, &scheme));
//! assert_eq!(ipv6.host(), Host::Ipv6(Ipv6Addr::LOCALHOST));
//! assert_eq!(ipv6.port(), Some(8443));
//! assert_eq!(target.path(), b"/search");
//! assert_eq!(target.query(), Some(b"q=rust".as_slice()));
//! assert!(Authority::new(b"user@example.org").is_err());
//! # Ok::<(), Box<dyn core::error::Error>>(())
//! ```
//!
//! This crate builds in `no_std` environments with `alloc` and forbids
//! `unsafe` code.
//!
//! [RFC 3986]: https://www.rfc-editor.org/rfc/rfc3986.html
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;

mod authority;
mod chars;
mod codec;
mod path_and_query;
mod scheme;

pub use authority::{
    Authority, AuthorityError, Host, HostNotUtf8Error, InvalidIpFutureError,
    InvalidPortCharacterError, InvalidRegNameCharacterError, PortOutOfRangeError,
    TextAfterIpLiteralError, UserinfoNotAllowedError,
};
pub use chars::InvalidPercentEncodingError;
pub use path_and_query::{InvalidPathCharacterError, PathAndQuery, PathAndQueryError};
pub use scheme::{InvalidSchemeCharacterError, Scheme, SchemeError};
