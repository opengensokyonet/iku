//! Tokens (RFC 9110 §5.6.2).

use crate::chars::is_tchar;
use crate::field::octets::{self, compare};
use bytes::{Buf, Bytes};
use core::{
    cmp::Ordering,
    fmt,
    hash::{Hash, Hasher},
};
use nitori_bytes::AsBuf;
use snafu::{ResultExt, Snafu};

/// A token: one or more `tchar` (RFC 9110 §5.6.2).
///
/// Methods, field names and connection options are tokens. A token is ASCII.
#[derive(Clone)]
pub struct Token<D: AsBuf = Bytes>(D);

impl<D: AsBuf> Token<D> {
    /// Checks that the remaining bytes in `data` form a token and keeps its storage.
    ///
    /// # Errors
    ///
    /// [`TokenError`] if the sequence is empty or holds a byte that is not a
    /// `tchar`.
    pub fn new(data: D) -> Result<Self, TokenError> {
        check_buf(data.as_buf())?;
        Ok(Self(data))
    }

    /// A token from storage already checked to contain one.
    pub(crate) fn from_checked(data: D) -> Self {
        debug_assert!(check_buf(data.as_buf()).is_ok());
        Self(data)
    }

    /// A cursor over the token in its original spelling.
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

    /// Borrows the token when the cursor can yield a slice.
    /// For segmented storage, use [`AsBuf::as_buf`].
    pub fn as_bytes<'a>(&'a self) -> &'a [u8]
    where
        D::Buf<'a>: Into<&'a [u8]>,
    {
        self.as_buf().into()
    }

    /// Recovers the original storage without copying it.
    pub fn into_bytes(self) -> D {
        self.0
    }

    /// Whether `self` and `other` are the same token ignoring ASCII case, as
    /// for connection options (RFC 9110 §7.6.1) and transfer codings
    /// (§10.1.4).
    pub fn eq_ignore_ascii_case(&self, other: &[u8]) -> bool {
        eq_ignore_ascii_case_buf(self.as_buf(), other)
    }
}

impl Token {
    /// Checks that `text` is a token, without copying it.
    ///
    /// # Errors
    ///
    /// As [`Token::new`].
    pub fn from_static(text: &'static str) -> Result<Self, TokenError> {
        Self::new(Bytes::from_static(text.as_bytes()))
    }

    /// A token from a constant that the tests of this package check.
    pub(crate) const fn from_checked_static(text: &'static str) -> Self {
        Self(Bytes::from_static(text.as_bytes()))
    }
}

impl<D: AsBuf> AsBuf for Token<D> {
    type Buf<'a>
        = D::Buf<'a>
    where
        Self: 'a;

    fn as_buf(&self) -> Self::Buf<'_> {
        self.0.as_buf()
    }
}

impl<D: AsBuf, E: AsBuf> PartialEq<Token<E>> for Token<D> {
    fn eq(&self, other: &Token<E>) -> bool {
        let a = self.as_buf();
        let b = other.as_buf();
        a.remaining() == b.remaining() && compare(a, b).is_eq()
    }
}

impl<D: AsBuf> Eq for Token<D> {}

impl<D: AsBuf, E: AsBuf> PartialOrd<Token<E>> for Token<D> {
    fn partial_cmp(&self, other: &Token<E>) -> Option<Ordering> {
        Some(compare(self.as_buf(), other.as_buf()))
    }
}

impl<D: AsBuf> Ord for Token<D> {
    fn cmp(&self, other: &Self) -> Ordering {
        compare(self.as_buf(), other.as_buf())
    }
}

impl<D: AsBuf> Hash for Token<D> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        hash_buf(self.as_buf(), false, state);
    }
}

/// Checks the bytes of a token.
pub(crate) fn check(bytes: &[u8]) -> Result<(), TokenError> {
    check_buf(bytes)
}

/// Checks the entire token, reporting positions from its first byte.
pub(crate) fn check_buf(mut bytes: impl Buf) -> Result<(), TokenError> {
    if !bytes.has_remaining() {
        return EmptySnafu.fail();
    }
    let mut offset = 0;
    while bytes.has_remaining() {
        let chunk = bytes.chunk();
        if let Err(mut error) = check_characters(chunk) {
            error.index += offset;
            return Err(error).context(InvalidCharacterSnafu);
        }
        let n = chunk.len();
        offset += n;
        bytes.advance(n);
    }
    Ok(())
}

/// Checks that every byte is a `tchar`, for bytes known not to be empty.
pub(crate) fn check_characters(bytes: &[u8]) -> Result<(), InvalidTokenCharacterError> {
    match bytes.iter().position(|&byte| !is_tchar(byte)) {
        Some(index) => Err(InvalidTokenCharacterError {
            index,
            byte: bytes[index],
        }),
        None => Ok(()),
    }
}

pub(super) fn eq_ignore_ascii_case_buf(mut a: impl Buf, mut b: impl Buf) -> bool {
    if a.remaining() != b.remaining() {
        return false;
    }
    while a.has_remaining() {
        let left = a.chunk();
        let right = b.chunk();
        let n = left.len().min(right.len());
        if !left[..n].eq_ignore_ascii_case(&right[..n]) {
            return false;
        }
        a.advance(n);
        b.advance(n);
    }
    true
}

pub(super) fn hash_buf(mut buf: impl Buf, ignore_ascii_case: bool, state: &mut impl Hasher) {
    if !ignore_ascii_case {
        return octets::hash(buf, state);
    }
    state.write_usize(buf.remaining());
    let mut scratch = [0; 64];
    while buf.has_remaining() {
        let n = buf.remaining().min(scratch.len());
        let chunk = &mut scratch[..n];
        buf.copy_to_slice(chunk);
        chunk.make_ascii_lowercase();
        state.write(chunk);
    }
}

pub(super) fn display_ascii(mut buf: impl Buf, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    while buf.has_remaining() {
        let chunk = buf.chunk();
        f.write_str(core::str::from_utf8(chunk).map_err(|_| fmt::Error)?)?;
        buf.advance(chunk.len());
    }
    Ok(())
}

impl<D: AsBuf> fmt::Display for Token<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        display_ascii(self.as_buf(), f)
    }
}

impl<D: AsBuf> fmt::Debug for Token<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Token({self})")
    }
}

/// The bytes are not a token (RFC 9110 §5.6.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum TokenError {
    /// A token has at least one character.
    #[snafu(display("a token is empty"))]
    Empty,
    /// A byte is not a `tchar`.
    #[snafu(display("a token holds a byte that is not a tchar"))]
    InvalidCharacter {
        /// Which byte, and where.
        source: InvalidTokenCharacterError,
    },
}

/// A byte that is not a `tchar` in what should be a token.
///
/// It is constructed only when the check fails, so its byte is never a
/// `tchar`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("byte {byte:#04x} at {index} is not a tchar"))]
pub struct InvalidTokenCharacterError {
    index: usize,
    byte: u8,
}

impl InvalidTokenCharacterError {
    /// Where the byte is, counted from the start of the token.
    pub const fn index(self) -> usize {
        self.index
    }

    /// The byte, which is not a `tchar`.
    pub const fn byte(self) -> u8 {
        self.byte
    }
}

#[cfg(test)]
pub(crate) mod tests;
