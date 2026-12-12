//! Absolute paths with an optional query (RFC 3986 §3.3, §3.4).

use crate::chars::{
    InvalidPercentEncodingError, check_percent_digits, display_octets, hash_octets, is_sub_delim,
    is_unreserved, octets_eq,
};
use bytes::{Bytes, buf::IntoIter};
use core::{fmt, hash::Hash};
use nitori_bytes::AsBuf;
use snafu::{ResultExt, Snafu};

/// An absolute path and an optional query: `absolute-path [ "?" query ]`
/// (RFC 9110 §4.1, RFC 3986 §3.3, §3.4).
///
/// It always starts with `/`: an `http` or `https` URI without a path has
/// the path `/` (RFC 9110 §4.2.3), and HTTP/2 and HTTP/3 send `/` in `:path`
/// for it ([RFC 9114 §4.3.1]). It holds no fragment.
///
/// [RFC 9114 §4.3.1]: https://www.rfc-editor.org/rfc/rfc9114.html#section-4.3.1
#[derive(Clone)]
pub struct PathAndQuery<D: AsBuf = Bytes> {
    bytes: D,
    /// Where the `?` is, if there is a query.
    question: Option<usize>,
}

impl PathAndQuery {
    /// `/`.
    pub const ROOT: Self = Self {
        bytes: Bytes::from_static(b"/"),
        question: None,
    };

    /// As [`PathAndQuery::new`], without copying `text`.
    ///
    /// # Errors
    ///
    /// As [`PathAndQuery::new`].
    pub fn from_static(text: &'static str) -> Result<Self, PathAndQueryError> {
        Self::new(Bytes::from_static(text.as_bytes()))
    }
}

impl<D: AsBuf> PathAndQuery<D> {
    /// Checks that `bytes` is an absolute path with an optional query.
    ///
    /// A path holds `pchar` and `/`; a query also holds `?`. A `pchar` is an
    /// unreserved character, a sub-delimiter, `:`, `@`, or a percent-encoding.
    ///
    /// # Errors
    ///
    /// [`PathAndQueryError`] if `bytes` does not start with `/`, holds a byte
    /// that neither a path nor a query can hold (including `#`), or holds a
    /// `%` that two hexadecimal digits do not follow.
    pub fn new(bytes: D) -> Result<Self, PathAndQueryError> {
        let mut input = IntoIter::new(bytes.as_buf()).enumerate();
        if input.next() != Some((0, b'/')) {
            return NotAbsoluteSnafu.fail();
        }
        let mut question = None;
        while let Some((index, byte)) = input.next() {
            if byte == b'%' {
                check_percent_digits(&mut input.by_ref().map(|(_, byte)| byte), index)
                    .context(InvalidPercentEncodingSnafu)?;
            } else if byte == b'?' {
                question.get_or_insert(index);
            } else if !(is_unreserved(byte)
                || is_sub_delim(byte)
                || matches!(byte, b':' | b'@' | b'/'))
            {
                return Err(PathAndQueryError::InvalidCharacter {
                    source: InvalidPathCharacterError { index, byte },
                });
            }
        }
        drop(input);
        Ok(Self { bytes, question })
    }

    /// Borrows the path and query as written if the cursor can yield a slice.
    /// For segmented storage, use [`AsBuf::as_buf`].
    pub fn as_bytes<'a>(&'a self) -> &'a [u8]
    where
        D::Buf<'a>: Into<&'a [u8]>,
    {
        self.as_buf().into()
    }

    /// Recovers the original storage without copying.
    pub fn into_bytes(self) -> D {
        self.bytes
    }

    /// The path without the query, if the cursor can yield a slice.
    pub fn path<'a>(&'a self) -> &'a [u8]
    where
        D::Buf<'a>: Into<&'a [u8]>,
    {
        let bytes = self.as_bytes();
        &bytes[..self.question.unwrap_or(bytes.len())]
    }

    /// The query without the `?`, if present and the cursor can yield a slice.
    pub fn query<'a>(&'a self) -> Option<&'a [u8]>
    where
        D::Buf<'a>: Into<&'a [u8]>,
    {
        self.question
            .map(|question| &self.as_bytes()[question + 1..])
    }
}

impl<D: AsBuf> AsBuf for PathAndQuery<D> {
    type Buf<'a>
        = D::Buf<'a>
    where
        Self: 'a;

    fn as_buf(&self) -> Self::Buf<'_> {
        self.bytes.as_buf()
    }
}

impl<D: AsBuf, E: AsBuf> PartialEq<PathAndQuery<E>> for PathAndQuery<D> {
    fn eq(&self, other: &PathAndQuery<E>) -> bool {
        octets_eq::<false>(self.as_buf(), other.as_buf())
    }
}

impl<D: AsBuf> Eq for PathAndQuery<D> {}

impl<D: AsBuf> Hash for PathAndQuery<D> {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        hash_octets::<false>(self.as_buf(), state);
    }
}

impl<D: AsBuf> fmt::Display for PathAndQuery<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        display_octets::<false>(self.as_buf(), f)
    }
}

impl<D: AsBuf> fmt::Debug for PathAndQuery<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PathAndQuery({self})")
    }
}

/// The bytes are not an absolute path with an optional query.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum PathAndQueryError {
    /// The bytes do not start with `/`; an empty path is written `/`.
    #[snafu(display("a path does not start with a slash"))]
    NotAbsolute,
    /// A byte that neither a path nor a query can hold.
    #[snafu(display("a path or query holds a byte it cannot"))]
    InvalidCharacter {
        /// Which byte, and where.
        source: InvalidPathCharacterError,
    },
    /// A `%` is not followed by two hexadecimal digits.
    #[snafu(display("a path or query holds a malformed percent-encoding"))]
    InvalidPercentEncoding {
        /// Which `%`, and where.
        source: InvalidPercentEncodingError,
    },
}

/// A byte that neither a path nor a query can hold.
///
/// It is constructed only when the check fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("byte {byte:#04x} at {index} cannot be in a path or query"))]
pub struct InvalidPathCharacterError {
    index: usize,
    byte: u8,
}

impl InvalidPathCharacterError {
    /// Where the byte is.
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
