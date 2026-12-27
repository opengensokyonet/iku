//! Schemes (RFC 3986 §3.1).

use crate::chars::{display_octets, hash_octets, octets_eq};
use crate::codec::Lowercase;
use bytes::{Buf, Bytes, buf::IntoIter};
use core::{fmt, hash::Hash};
use nitori_bytes::AsBuf;
use snafu::Snafu;

/// A URI scheme (RFC 3986 §3.1).
///
/// A scheme retains its original spelling. Comparison is case-insensitive
/// and its written form is lowercase.
#[derive(Clone)]
pub struct Scheme<D: AsBuf = Bytes>(D);

impl Scheme {
    /// `http` (RFC 9110 §4.2.1).
    pub const HTTP: Self = Self(Bytes::from_static(b"http"));
    /// `https` (RFC 9110 §4.2.2).
    pub const HTTPS: Self = Self(Bytes::from_static(b"https"));

    /// As [`Scheme::new`], without copying `text`.
    ///
    /// # Errors
    ///
    /// As [`Scheme::new`].
    pub fn from_static(text: &'static str) -> Result<Self, SchemeError> {
        Self::new(Bytes::from_static(text.as_bytes()))
    }
}

impl<D: AsBuf> Scheme<D> {
    /// Checks that `bytes` is a scheme, `ALPHA *( ALPHA / DIGIT / "+" / "-" /
    /// "." )`, and retains the original storage and spelling.
    ///
    /// # Errors
    ///
    /// [`SchemeError`] if `bytes` is empty, starts with something other than a
    /// letter, or holds a byte that a scheme cannot.
    pub fn new(bytes: D) -> Result<Self, SchemeError> {
        let mut input = IntoIter::new(bytes.as_buf()).enumerate();
        let Some((_, first)) = input.next() else {
            return EmptySnafu.fail();
        };
        if !first.is_ascii_alphabetic() {
            return Err(SchemeError::InvalidCharacter {
                source: InvalidSchemeCharacterError {
                    index: 0,
                    byte: first,
                },
            });
        }
        if let Some((index, byte)) = input.find(|&(_, byte)| {
            !(byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
        }) {
            return Err(SchemeError::InvalidCharacter {
                source: InvalidSchemeCharacterError { index, byte },
            });
        }
        drop(input);
        Ok(Self(bytes))
    }

    /// A cursor over the lowercase scheme, borrowing lowercase chunks.
    pub fn encoded(&self) -> impl Buf + '_ {
        Lowercase::new(self.as_buf())
    }

    /// The number of bytes in [`Self::encoded`].
    pub fn encoded_len(&self) -> usize {
        self.as_buf().remaining()
    }

    /// The lowercase scheme, sharing [`Bytes`] storage if already lowercase.
    pub fn to_bytes(&self) -> Bytes {
        let mut input = self.as_buf();
        let chunk = input.chunk();
        if chunk.len() == input.remaining() && !chunk.iter().any(u8::is_ascii_uppercase) {
            return input.copy_to_bytes(input.remaining());
        }
        let mut encoded = Lowercase::new(input);
        encoded.copy_to_bytes(encoded.remaining())
    }

    /// Borrows the original spelling if the cursor can yield a slice.
    /// For segmented storage, use [`AsBuf::as_buf`].
    pub fn as_bytes<'a>(&'a self) -> &'a [u8]
    where
        D::Buf<'a>: Into<&'a [u8]>,
    {
        self.as_buf().into()
    }

    /// Recovers the original storage without copying.
    pub fn into_bytes(self) -> D {
        self.0
    }

    /// Whether the scheme is `http` or `https`, whose URIs need a non-empty
    /// host (RFC 9110 §4.2.1, §4.2.2) and whose `:path` is not empty (RFC 9113
    /// §8.3.1, RFC 9114 §4.3.1).
    pub fn is_http_or_https(&self) -> bool {
        self.default_port().is_some()
    }

    /// The port that an authority of this scheme means when it has none:
    /// 80 for `http` and 443 for `https` (RFC 9110 §4.2.1, §4.2.2), and
    /// `None` for a scheme that this package does not know one for.
    pub fn default_port(&self) -> Option<u16> {
        if *self == Scheme::HTTP {
            Some(80)
        } else if *self == Scheme::HTTPS {
            Some(443)
        } else {
            None
        }
    }
}

impl<D: AsBuf> AsBuf for Scheme<D> {
    type Buf<'a>
        = D::Buf<'a>
    where
        Self: 'a;

    fn as_buf(&self) -> Self::Buf<'_> {
        self.0.as_buf()
    }
}

impl<D: AsBuf, E: AsBuf> PartialEq<Scheme<E>> for Scheme<D> {
    fn eq(&self, other: &Scheme<E>) -> bool {
        octets_eq::<true>(self.as_buf(), other.as_buf())
    }
}

impl<D: AsBuf> Eq for Scheme<D> {}

impl<D: AsBuf> Hash for Scheme<D> {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        hash_octets::<true>(self.as_buf(), state);
    }
}

impl<D: AsBuf> fmt::Display for Scheme<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        display_octets::<true>(self.as_buf(), f)
    }
}

impl<D: AsBuf> fmt::Debug for Scheme<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Scheme({self})")
    }
}

/// The bytes are not a scheme (RFC 3986 §3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum SchemeError {
    /// A scheme has at least one character.
    #[snafu(display("a scheme is empty"))]
    Empty,
    /// A byte is not allowed where it is.
    #[snafu(display("a scheme holds a byte it cannot"))]
    InvalidCharacter {
        /// Which byte, and where.
        source: InvalidSchemeCharacterError,
    },
}

/// A byte that a scheme cannot hold where it is: the first is a letter, the
/// others are letters, digits, `+`, `-` or `.`.
///
/// It is constructed only when the check fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("byte {byte:#04x} at {index} cannot be in a scheme there"))]
pub struct InvalidSchemeCharacterError {
    index: usize,
    byte: u8,
}

impl InvalidSchemeCharacterError {
    /// Where the byte is; 0 when the first byte is not a letter.
    pub const fn index(self) -> usize {
        self.index
    }

    /// The byte.
    pub const fn byte(self) -> u8 {
        self.byte
    }
}

#[cfg(test)]
mod tests;
