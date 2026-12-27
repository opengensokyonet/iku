//! The path pseudo-header can carry an asterisk as well as a URI path.

use bytes::{Buf, Bytes};
use core::{
    fmt,
    hash::{Hash, Hasher},
};
use iku_uri::{PathAndQuery, PathAndQueryError};
use nitori_bytes::AsBuf;

/// A `:path` value. The request form determines whether `*` is allowed.
#[derive(Clone)]
pub enum Path<D: AsBuf = Bytes> {
    /// The literal asterisk in an OPTIONS request for the server.
    Asterisk,
    /// An absolute path and an optional query, or an empty path, which only a
    /// scheme other than `http` and `https` allows.
    PathAndQuery(PathAndQuery<D>),
}

impl<D: AsBuf> fmt::Debug for Path<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asterisk => f.write_str("Asterisk"),
            Self::PathAndQuery(value) => f.debug_tuple("PathAndQuery").field(value).finish(),
        }
    }
}

impl<D: AsBuf> PartialEq for Path<D> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Asterisk, Self::Asterisk) => true,
            (Self::PathAndQuery(a), Self::PathAndQuery(b)) => a == b,
            _ => false,
        }
    }
}

impl<D: AsBuf> Eq for Path<D> {}

impl<D: AsBuf> Hash for Path<D> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        core::mem::discriminant(self).hash(state);
        if let Self::PathAndQuery(value) = self {
            value.hash(state);
        }
    }
}

impl<D: AsBuf> Path<D> {
    /// Validates a complete `:path` without interpreting the method or the
    /// scheme.
    ///
    /// # Errors
    ///
    /// Returns [`PathAndQueryError`] for an invalid path other than `*`.
    pub fn new(value: D) -> Result<Self, PathAndQueryError> {
        let is_star = {
            let mut input = value.as_buf();
            input.remaining() == 1 && input.get_u8() == b'*'
        };
        if is_star {
            Ok(Self::Asterisk)
        } else {
            PathAndQuery::new(value).map(Self::PathAndQuery)
        }
    }

    /// A cursor over the asterisk or the original path and query.
    pub fn encoded(&self) -> impl Buf + '_ {
        match self {
            Self::Asterisk => PathCursor::Asterisk(b"*"),
            Self::PathAndQuery(path) => PathCursor::PathAndQuery(path.encoded()),
        }
    }

    /// The number of bytes in [`Self::encoded`].
    pub fn encoded_len(&self) -> usize {
        self.encoded().remaining()
    }

    /// The encoded value, sharing static or [`Bytes`] storage when available.
    pub fn to_bytes(&self) -> Bytes {
        match self {
            Self::Asterisk => Bytes::from_static(b"*"),
            Self::PathAndQuery(path) => path.to_bytes(),
        }
    }
}

enum PathCursor<B> {
    Asterisk(&'static [u8]),
    PathAndQuery(B),
}

impl<B: Buf> Buf for PathCursor<B> {
    fn remaining(&self) -> usize {
        match self {
            Self::Asterisk(star) => star.len(),
            Self::PathAndQuery(path) => path.remaining(),
        }
    }

    fn chunk(&self) -> &[u8] {
        match self {
            Self::Asterisk(star) => star,
            Self::PathAndQuery(path) => path.chunk(),
        }
    }

    fn advance(&mut self, count: usize) {
        match self {
            Self::Asterisk(star) => star.advance(count),
            Self::PathAndQuery(path) => path.advance(count),
        }
    }

    fn copy_to_bytes(&mut self, len: usize) -> Bytes {
        match self {
            Self::Asterisk(star) => {
                let (prefix, rest) = star.split_at(len);
                *star = rest;
                Bytes::from_static(prefix)
            }
            Self::PathAndQuery(path) => path.copy_to_bytes(len),
        }
    }
}
