//! Prefixed integers and Huffman coding for HPACK and QPACK
//! (RFC 7541 §5 and Appendix B, RFC 9204 §4.1).
//!
//! [`integer`] preserves the padding of a prefixed integer. Write it with
//! the same prefix width and leading flags to reproduce its original bytes.
//! [`huffman`] encodes and decodes just the string payload. The enclosing
//! format supplies the Huffman flag, the length prefix and the decoding limit.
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
