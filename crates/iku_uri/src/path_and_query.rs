//! Empty paths, and absolute paths with an optional query (RFC 3986 §3.3,
//! §3.4).

use crate::chars::{
    InvalidPercentEncodingError, display_octets, hash_octets, is_sub_delim, is_unreserved,
    octets_eq, percent_digits,
};
use bytes::{Buf, Bytes, buf::IntoIter};
use core::{fmt, hash::Hash};
use nitori_bytes::AsBuf;
use snafu::{ResultExt, Snafu};

/// The path and the query of a target URI: an absolute path and an optional
/// query, `absolute-path [ "?" query ]` (RFC 9110 §4.1, RFC 3986 §3.3, §3.4),
/// or nothing at all. It holds no fragment.
///
/// **It does not always start with `/`.** Every URI has a path, but the path
/// can be empty (RFC 3986 §3), as in `coap://example.com`, and HTTP/2 and
/// HTTP/3 forbid an empty `:path` only for `http` and `https`
/// ([RFC 9113 §8.3.1], [RFC 9114 §4.3.1]). Check
/// [`is_empty`](Self::is_empty) before relying on the first byte, unless the
/// value comes from a target whose scheme is known to be `http` or `https`:
/// the request targets of `iku_semantics` refuse an empty path for them. An
/// empty path has no query here, because a `:path` that is not empty starts
/// with `/`.
///
/// [RFC 9113 §8.3.1]: https://www.rfc-editor.org/rfc/rfc9113.html#section-8.3.1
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

    /// The empty path, without a query.
    pub const EMPTY: Self = Self {
        bytes: Bytes::new(),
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
    /// Checks that `bytes` is empty, or an absolute path with an optional
    /// query.
    ///
    /// A path holds `pchar` and `/`; a query also holds `?`. A `pchar` is an
    /// unreserved character, a sub-delimiter, `:`, `@`, or a percent-encoding.
    ///
    /// # Errors
    ///
    /// [`PathAndQueryError`] if `bytes` starts with something other than `/`,
    /// holds a byte that neither a path nor a query can hold (including `#`),
    /// or holds a `%` that two hexadecimal digits do not follow.
    pub fn new(bytes: D) -> Result<Self, PathAndQueryError> {
        let mut input = IntoIter::new(bytes.as_buf()).enumerate();
        // An empty path is a path (RFC 3986 §3.3), with nothing more to check.
        if input.next().is_some_and(|(_, first)| first != b'/') {
            return NotAbsoluteSnafu.fail();
        }
        let mut question = None;
        while let Some((index, byte)) = input.next() {
            if byte == b'%' {
                percent_digits(&mut input.by_ref().map(|(_, byte)| byte), index)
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

    /// Whether there is neither a path nor a query. Otherwise the first byte
    /// is `/`.
    pub fn is_empty(&self) -> bool {
        !self.as_buf().has_remaining()
    }

    /// A cursor over the path and query in its original spelling.
    pub fn encoded(&self) -> impl Buf + '_ {
        self.as_buf()
    }

    /// The number of bytes in [`Self::encoded`].
    pub fn encoded_len(&self) -> usize {
        self.encoded().remaining()
    }

    /// The original spelling as owned bytes, sharing [`Bytes`] storage.
    pub fn to_bytes(&self) -> Bytes {
        let mut input = self.encoded();
        input.copy_to_bytes(input.remaining())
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

    /// The path without the query, if the cursor can yield a slice. It is
    /// empty when [`is_empty`](Self::is_empty) is true.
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

/// The bytes are neither empty nor an absolute path with an optional query.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum PathAndQueryError {
    /// The bytes start with something other than `/`.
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
