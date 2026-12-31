//! Prefixed integers and static Huffman coding shared by HPACK
//! ([RFC 7541] §5 and Appendix B) and QPACK ([RFC 9204] §4.1).
//!
//! **Early preview (`0.1.0-alpha.1`):** Experimental API that may change
//! before stability. Also re-exported as `iku::field_coding` from the
//! [`iku`](https://docs.rs/iku) umbrella crate.
//!
//! This crate builds in `no_std` environments (linking `alloc` via `bytes`)
//! and forbids `unsafe` code.
//!
//! # Modules and types
//!
//! - [`integer`]: prefixed integers (`1..=8`-bit prefixes) that retain
//!   original continuation padding so re-encoding with the same prefix width
//!   and leading flags reproduces the original wire bytes.
//! - [`huffman`]: static Huffman payload encoding and decoding. The
//!   enclosing format (HPACK or QPACK) supplies the Huffman flag bit, the
//!   length prefix, and the maximum decoded byte limit.
//! - [`InsufficientCapacityError`]: returned before writing any bytes when a
//!   destination buffer cannot hold the complete encoding.
//!
//! # Example
//!
//! ```
//! use iku_field_coding::{
//!     huffman,
//!     integer::{self, PrefixedField, PrefixedInt},
//! };
//!
//! // Prefixed integer with a 5-bit prefix and leading flag bits 0b1010_0000.
//! let mut buf = Vec::new();
//! let field = PrefixedField::shortest(PrefixedInt::from(1337u64));
//! integer::write::<5, _>(&mut buf, 0b1010_0000, field)?;
//! let mut slice = buf.as_slice();
//! let first = slice[0];
//! slice = &slice[1..];
//! let decoded = integer::read::<5>(first, &mut slice)?;
//! assert_eq!(u64::from(decoded.value()), 1337);
//!
//! // Static Huffman payload round-trip.
//! let mut encoded = Vec::new();
//! huffman::encode(&mut encoded, b"www.example.com".as_slice())?;
//! let plain: Vec<u8> = huffman::decode(encoded.as_slice(), 64)?;
//! assert_eq!(plain, b"www.example.com");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! [RFC 7541]: https://www.rfc-editor.org/rfc/rfc7541.html
//! [RFC 9204]: https://www.rfc-editor.org/rfc/rfc9204.html
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

#[cfg(test)]
extern crate alloc;

pub mod huffman;
pub mod integer;

/// An encoded value cannot fit in the supplied destination.
#[derive(Debug, PartialEq, Eq, snafu::Snafu)]
#[snafu(display("encoding requires {required} bytes but only {available} are available"))]
pub struct InsufficientCapacityError {
    required: u128,
    available: usize,
}

impl InsufficientCapacityError {
    /// Check that the complete encoding fits before writing any bytes.
    /// Returns both sizes unchanged if `required` exceeds `available`.
    pub const fn check(required: u128, available: usize) -> Result<(), Self> {
        if required > available as u128 {
            Err(Self {
                required,
                available,
            })
        } else {
            Ok(())
        }
    }

    /// The size of the complete encoding in octets.
    pub const fn required(&self) -> u128 {
        self.required
    }

    /// Space available before writing.
    pub const fn available(&self) -> usize {
        self.available
    }
}
