//! Request methods (RFC 9110 §9).

use crate::field::octets::compare;
use crate::token::{self, Token, TokenError};
use bytes::{Buf, Bytes};
use core::{
    fmt,
    hash::{Hash, Hasher},
};
use nitori_bytes::{AsBuf, BytesCursor};
use snafu::{ResultExt, Snafu};

/// A request method: a token, case-sensitive (RFC 9110 §9.1).
///
/// The methods are an open set with a registry (§16.1); the eight that RFC
/// 9110 defines are constants. Whether a method is safe or idempotent is
/// given by its definition (§9.2.1, §9.2.2); a method that this type does not
/// know is neither.
#[derive(Clone)]
pub struct Method<D: AsBuf = Bytes>(MethodStorage<D>);

#[derive(Clone)]
enum MethodStorage<D: AsBuf> {
    Data(Token<D>),
    Static(&'static Token),
}

static CONNECT_TOKEN: Token = Token::from_checked_static("CONNECT");
static OPTIONS_TOKEN: Token = Token::from_checked_static("OPTIONS");

impl Method {
    /// `GET` (§9.3.1).
    pub const GET: Self = Self::from_checked_static("GET");
    /// `HEAD` (§9.3.2).
    pub const HEAD: Self = Self::from_checked_static("HEAD");
    /// `POST` (§9.3.3).
    pub const POST: Self = Self::from_checked_static("POST");
    /// `PUT` (§9.3.4).
    pub const PUT: Self = Self::from_checked_static("PUT");
    /// `DELETE` (§9.3.5).
    pub const DELETE: Self = Self::from_checked_static("DELETE");
    /// `CONNECT` (§9.3.6).
    pub const CONNECT: Self = Self::FIXED_CONNECT;
    /// `OPTIONS` (§9.3.7).
    pub const OPTIONS: Self = Self::FIXED_OPTIONS;
    /// `TRACE` (§9.3.8).
    pub const TRACE: Self = Self::from_checked_static("TRACE");

    const fn from_checked_static(text: &'static str) -> Self {
        Self(MethodStorage::Data(Token::from_checked_static(text)))
    }

    /// As [`Method::new`], without copying `text`.
    ///
    /// # Errors
    ///
    /// As [`Method::new`].
    pub fn from_static(text: &'static str) -> Result<Self, MethodError> {
        Self::new(Bytes::from_static(text.as_bytes()))
    }

    /// The method as a token.
    pub fn as_token(&self) -> &Token {
        match &self.0 {
            MethodStorage::Data(token) => token,
            MethodStorage::Static(token) => token,
        }
    }
}

impl<D: AsBuf> Method<D> {
    const FIXED_CONNECT: Self = Self(MethodStorage::Static(&CONNECT_TOKEN));
    const FIXED_OPTIONS: Self = Self(MethodStorage::Static(&OPTIONS_TOKEN));

    /// Borrows the fixed `CONNECT` method for this storage type.
    pub fn connect<'a>() -> &'a Self
    where
        Self: 'a,
    {
        &Self::FIXED_CONNECT
    }

    /// Borrows the fixed `OPTIONS` method for this storage type.
    pub fn options<'a>() -> &'a Self
    where
        Self: 'a,
    {
        &Self::FIXED_OPTIONS
    }

    /// Checks that the remaining bytes in `data` form a token and keeps its storage.
    ///
    /// # Errors
    ///
    /// [`MethodError`] if the sequence is not a token.
    pub fn new(data: D) -> Result<Self, MethodError> {
        let token = Token::new(data).context(MethodSnafu)?;
        Ok(Self(MethodStorage::Data(token)))
    }

    /// A cursor over the method in its original spelling.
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

    /// Borrows the method when the cursor can yield a slice.
    /// For segmented storage, use [`AsBuf::as_buf`].
    pub fn as_bytes<'a>(&'a self) -> &'a [u8]
    where
        D::Buf<'a>: Into<&'a [u8]>,
    {
        self.as_buf().into()
    }

    /// Whether the method is safe: `GET`, `HEAD`, `OPTIONS` or `TRACE`
    /// (§9.2.1).
    pub fn is_safe(&self) -> bool {
        [Method::GET, Method::HEAD, Method::OPTIONS, Method::TRACE]
            .iter()
            .any(|method| self == method)
    }

    /// Whether the method is idempotent: a safe method, `PUT` or `DELETE`
    /// (§9.2.2).
    pub fn is_idempotent(&self) -> bool {
        self.is_safe() || *self == Method::PUT || *self == Method::DELETE
    }
}

impl<D: AsBuf> AsBuf for Method<D> {
    type Buf<'a>
        = MethodCursor<'a, D::Buf<'a>>
    where
        Self: 'a;

    fn as_buf(&self) -> Self::Buf<'_> {
        let cursor = match &self.0 {
            MethodStorage::Data(token) => MethodCursorInner::Data(token.as_buf()),
            MethodStorage::Static(token) => MethodCursorInner::Static(token.as_buf()),
        };
        MethodCursor(cursor)
    }
}

/// A cursor over the bytes of a [`Method`].
pub struct MethodCursor<'a, B>(MethodCursorInner<'a, B>);

enum MethodCursorInner<'a, B> {
    Data(B),
    Static(BytesCursor<'a>),
}

impl<B: Buf> Buf for MethodCursor<'_, B> {
    fn remaining(&self) -> usize {
        match &self.0 {
            MethodCursorInner::Data(cursor) => cursor.remaining(),
            MethodCursorInner::Static(cursor) => cursor.remaining(),
        }
    }

    fn chunk(&self) -> &[u8] {
        match &self.0 {
            MethodCursorInner::Data(cursor) => cursor.chunk(),
            MethodCursorInner::Static(cursor) => cursor.chunk(),
        }
    }

    fn advance(&mut self, count: usize) {
        match &mut self.0 {
            MethodCursorInner::Data(cursor) => cursor.advance(count),
            MethodCursorInner::Static(cursor) => cursor.advance(count),
        }
    }

    fn copy_to_bytes(&mut self, len: usize) -> Bytes {
        match &mut self.0 {
            MethodCursorInner::Data(cursor) => cursor.copy_to_bytes(len),
            MethodCursorInner::Static(cursor) => cursor.copy_to_bytes(len),
        }
    }
}

impl<'a, B: Into<&'a [u8]>> From<MethodCursor<'a, B>> for &'a [u8] {
    fn from(cursor: MethodCursor<'a, B>) -> Self {
        match cursor.0 {
            MethodCursorInner::Data(cursor) => cursor.into(),
            MethodCursorInner::Static(cursor) => cursor.into(),
        }
    }
}

impl<D: AsBuf, E: AsBuf> PartialEq<Method<E>> for Method<D> {
    fn eq(&self, other: &Method<E>) -> bool {
        let a = self.as_buf();
        let b = other.as_buf();
        a.remaining() == b.remaining() && compare(a, b).is_eq()
    }
}

impl<D: AsBuf> Eq for Method<D> {}

impl<D: AsBuf> Hash for Method<D> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        token::hash_buf(self.as_buf(), false, state);
    }
}

impl<D: AsBuf> fmt::Display for Method<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        token::display_ascii(self.as_buf(), f)
    }
}

impl<D: AsBuf> fmt::Debug for Method<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Method({self})")
    }
}

/// The bytes are not a method: a method is a token (RFC 9110 §9.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("the method is not a token"))]
pub struct MethodError {
    source: TokenError,
}

impl MethodError {
    /// Why the bytes are not a token.
    pub const fn token_error(self) -> TokenError {
        self.source
    }
}

#[cfg(test)]
mod tests;
