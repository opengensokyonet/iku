//! Protocols in the HTTP Upgrade field (RFC 9110 §7.8).

use crate::field::octets::compare;
use crate::token::{self, Token, TokenError};
use bytes::{Buf, Bytes};
use core::{
    fmt,
    hash::{Hash, Hasher},
};
use nitori_bytes::AsBuf;
use snafu::{ResultExt, Snafu};

/// One member of the Upgrade field, `protocol-name [ "/" protocol-version ]`
/// (RFC 9110 §7.8). Both parts are tokens. For the single, case-sensitive
/// `:protocol` value of extended CONNECT, use [`Token`] instead.
///
/// The name and version keep their original spelling. Equality and hashing
/// ignore ASCII case in the name (RFC 9110 §7.8, §16.7). The version is
/// case-sensitive.
#[derive(Clone)]
pub struct Protocol<D: AsBuf = Bytes> {
    data: D,
    /// Where the `/` is, if there is a version.
    slash: Option<usize>,
}

impl<D: AsBuf> Protocol<D> {
    /// Checks that the remaining bytes in `data` form an Upgrade field member and
    /// keeps its storage.
    ///
    /// # Errors
    ///
    /// [`ProtocolError`] if the name, or the version after a `/`, is not a
    /// token.
    pub fn new(data: D) -> Result<Self, ProtocolError> {
        let slash = slash_offset(data.as_buf());
        let mut bytes = data.as_buf();
        if let Some(slash) = slash {
            token::check_buf((&mut bytes).take(slash)).context(NameSnafu)?;
            bytes.advance(1);
            token::check_buf(bytes).context(VersionSnafu)?;
        } else {
            token::check_buf(bytes).context(NameSnafu)?;
        }
        Ok(Self { data, slash })
    }

    /// A cursor over the protocol name and version in its original spelling.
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

    /// Borrows the protocol in its original spelling when the cursor can
    /// yield a slice. For segmented storage, use [`AsBuf::as_buf`].
    pub fn as_bytes<'a>(&'a self) -> &'a [u8]
    where
        D::Buf<'a>: Into<&'a [u8]>,
    {
        self.as_buf().into()
    }

    /// Borrows the name in its original spelling when the cursor can yield a slice.
    pub fn name<'a>(&'a self) -> &'a [u8]
    where
        D::Buf<'a>: Into<&'a [u8]>,
    {
        let bytes = self.as_bytes();
        &bytes[..self.slash.unwrap_or(bytes.len())]
    }

    /// Borrows the version, if present, when the cursor can yield a slice.
    pub fn version<'a>(&'a self) -> Option<&'a [u8]>
    where
        D::Buf<'a>: Into<&'a [u8]>,
    {
        self.slash.map(|slash| &self.as_bytes()[slash + 1..])
    }

    /// Recovers the original storage without copying it.
    pub fn into_bytes(self) -> D {
        self.data
    }
}

impl Protocol {
    /// As [`Protocol::new`], without copying `text`.
    ///
    /// # Errors
    ///
    /// As [`Protocol::new`].
    pub fn from_static(text: &'static str) -> Result<Self, ProtocolError> {
        Self::new(Bytes::from_static(text.as_bytes()))
    }
}

fn slash_offset(mut bytes: impl Buf) -> Option<usize> {
    let mut offset = 0;
    while bytes.has_remaining() {
        let chunk = bytes.chunk();
        if let Some(index) = chunk.iter().position(|&byte| byte == b'/') {
            return Some(offset + index);
        }
        let len = chunk.len();
        offset += len;
        bytes.advance(len);
    }
    None
}

impl<D: AsBuf> AsBuf for Protocol<D> {
    type Buf<'a>
        = D::Buf<'a>
    where
        Self: 'a;

    fn as_buf(&self) -> Self::Buf<'_> {
        self.data.as_buf()
    }
}

impl<D: AsBuf, E: AsBuf> PartialEq<Protocol<E>> for Protocol<D> {
    fn eq(&self, other: &Protocol<E>) -> bool {
        let mut a = self.as_buf();
        let mut b = other.as_buf();
        if self.slash != other.slash || a.remaining() != b.remaining() {
            return false;
        }
        if let Some(slash) = self.slash {
            token::eq_ignore_ascii_case_buf((&mut a).take(slash), (&mut b).take(slash))
                && compare(a, b).is_eq()
        } else {
            token::eq_ignore_ascii_case_buf(a, b)
        }
    }
}

impl<D: AsBuf> Eq for Protocol<D> {}

impl<D: AsBuf> Hash for Protocol<D> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let mut bytes = self.as_buf();
        let name_len = self.slash.unwrap_or(bytes.remaining());
        token::hash_buf((&mut bytes).take(name_len), true, state);
        token::hash_buf(bytes, false, state);
    }
}

impl<D: AsBuf> fmt::Display for Protocol<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        token::display_ascii(self.as_buf(), f)
    }
}

impl<D: AsBuf> fmt::Debug for Protocol<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Protocol({self})")
    }
}

/// A single token gives an Upgrade protocol without a version.
impl<D: AsBuf> From<Token<D>> for Protocol<D> {
    fn from(name: Token<D>) -> Self {
        Self {
            data: name.into_bytes(),
            slash: None,
        }
    }
}

/// Keeps the original storage and spelling, rejecting any version suffix.
impl<D: AsBuf> TryFrom<Protocol<D>> for Token<D> {
    type Error = VersionedProtocolError;

    fn try_from(protocol: Protocol<D>) -> Result<Self, Self::Error> {
        if protocol.slash.is_some() {
            return VersionedProtocolSnafu.fail();
        }
        Ok(Token::from_checked(protocol.data))
    }
}

/// An Upgrade protocol with a version cannot be used as a single token.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("the protocol includes a version"))]
pub struct VersionedProtocolError;

/// The bytes are not an Upgrade field member (RFC 9110 §7.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum ProtocolError {
    /// The name is not a token.
    #[snafu(display("the protocol name is not a token"))]
    Name {
        /// Why.
        source: TokenError,
    },
    /// The version after `/` is not a token.
    #[snafu(display("the protocol version is not a token"))]
    Version {
        /// Why.
        source: TokenError,
    },
}

#[cfg(test)]
mod tests;
