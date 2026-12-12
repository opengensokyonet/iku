//! Field names (RFC 9110 §5.1).

use crate::token::{self, TokenError};
use bytes::{Buf, Bytes};
use core::fmt;
use nitori_bytes::AsBuf;
use snafu::{ResultExt, Snafu};

/// A field name: a token, held in lowercase (RFC 9110 §5.1).
///
/// Field names are case-insensitive, and HTTP/2 and HTTP/3 send them in
/// lowercase ([RFC 9113 §8.2], [RFC 9114 §4.2]), so construction lowercases
/// the ASCII letters and two field names are the same name exactly when their
/// bytes are equal. An HTTP/1.1 writer that wants another case writes it out
/// in that case; the value keeps no other case.
///
/// [RFC 9113 §8.2]: https://www.rfc-editor.org/rfc/rfc9113.html#section-8.2
/// [RFC 9114 §4.2]: https://www.rfc-editor.org/rfc/rfc9114.html#section-4.2
#[derive(Clone)]
pub struct FieldName<D = Bytes>(D);

super::octets::field_octets!(FieldName);

impl FieldName {
    /// `authorization` (RFC 9110 §11.6.2).
    pub const AUTHORIZATION: Self = Self::from_checked_static("authorization");
    /// `connection` (RFC 9110 §7.6.1).
    pub const CONNECTION: Self = Self::from_checked_static("connection");
    /// `content-length` (RFC 9110 §8.6).
    pub const CONTENT_LENGTH: Self = Self::from_checked_static("content-length");
    /// `cookie` ([RFC 6265]).
    ///
    /// [RFC 6265]: https://www.rfc-editor.org/rfc/rfc6265.html
    pub const COOKIE: Self = Self::from_checked_static("cookie");
    /// `host` (RFC 9110 §7.2).
    pub const HOST: Self = Self::from_checked_static("host");
    /// `keep-alive` (RFC 2068 §19.7.1), removed before forwarding (RFC 9110
    /// §7.6.1).
    pub const KEEP_ALIVE: Self = Self::from_checked_static("keep-alive");
    /// `proxy-authorization` (RFC 9110 §11.7.2).
    pub const PROXY_AUTHORIZATION: Self = Self::from_checked_static("proxy-authorization");
    /// `proxy-connection` (RFC 9112 Appendix C.2.2), removed before forwarding
    /// (RFC 9110 §7.6.1).
    pub const PROXY_CONNECTION: Self = Self::from_checked_static("proxy-connection");
    /// `set-cookie` ([RFC 6265]), whose lines cannot be combined (RFC 9110
    /// §5.3).
    ///
    /// [RFC 6265]: https://www.rfc-editor.org/rfc/rfc6265.html
    pub const SET_COOKIE: Self = Self::from_checked_static("set-cookie");
    /// `te` (RFC 9110 §10.1.4).
    pub const TE: Self = Self::from_checked_static("te");
    /// `transfer-encoding` (RFC 9112 §6.1).
    pub const TRANSFER_ENCODING: Self = Self::from_checked_static("transfer-encoding");
    /// `upgrade` (RFC 9110 §7.8).
    pub const UPGRADE: Self = Self::from_checked_static("upgrade");

    /// Checks that `bytes` is a token and lowercases it.
    ///
    /// The bytes are copied only when they hold an uppercase letter.
    ///
    /// # Errors
    ///
    /// [`FieldNameError`] if `bytes` is not a token.
    pub fn new(bytes: Bytes) -> Result<Self, FieldNameError> {
        token::check(&bytes).context(FieldNameSnafu)?;
        if bytes.iter().any(u8::is_ascii_uppercase) {
            Ok(Self(Bytes::from(bytes.to_ascii_lowercase())))
        } else {
            Ok(Self(bytes))
        }
    }

    /// As [`FieldName::new`], without copying `text` when it is already
    /// lowercase.
    ///
    /// # Errors
    ///
    /// As [`FieldName::new`].
    pub fn from_static(text: &'static str) -> Result<Self, FieldNameError> {
        Self::new(Bytes::from_static(text.as_bytes()))
    }

    /// A name from a lowercase constant that the tests of this package check.
    const fn from_checked_static(text: &'static str) -> Self {
        Self(Bytes::from_static(text.as_bytes()))
    }

    /// Consumes the remaining bytes, copying if needed, and lowercases the name.
    ///
    /// # Errors
    ///
    /// As [`FieldName::new`].
    pub fn from_buf(mut buf: impl Buf) -> Result<Self, FieldNameError> {
        Self::new(buf.copy_to_bytes(buf.remaining()))
    }
}

impl<D: AsBuf> FieldName<D> {
    /// Checks an already lowercase name and keeps its storage intact.
    ///
    /// # Errors
    ///
    /// Reports uppercase ASCII letters before checking the token syntax.
    pub fn from_lowercase(data: D) -> Result<Self, LowercaseFieldNameError> {
        let mut buf = data.as_buf();
        let mut offset = 0;
        while buf.has_remaining() {
            let chunk = buf.chunk();
            if let Some(index) = chunk.iter().position(u8::is_ascii_uppercase) {
                return UppercaseSnafu {
                    index: offset + index,
                }
                .fail();
            }
            let n = chunk.len();
            offset += n;
            buf.advance(n);
        }
        drop(buf);
        token::check_buf(data.as_buf())
            .context(FieldNameSnafu)
            .context(InvalidSnafu)?;
        Ok(Self(data))
    }
}

impl<D: AsBuf> fmt::Display for FieldName<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // A field name is a token, so every byte is an ASCII character.
        let mut buf = self.as_buf();
        while buf.has_remaining() {
            fmt::Write::write_char(f, char::from(buf.get_u8()))?;
        }
        Ok(())
    }
}

impl<D: AsBuf> fmt::Debug for FieldName<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FieldName({self})")
    }
}

/// A field name that had to be lowercase could not be accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
pub enum LowercaseFieldNameError {
    /// The name contains an uppercase ASCII letter.
    #[snafu(display("uppercase letter at byte {index} in a field name"))]
    Uppercase {
        /// The first uppercase letter's zero-based position in the whole name.
        index: usize,
    },
    /// The name is not a token.
    #[snafu(display("invalid lowercase field name"))]
    Invalid {
        /// Why the name is invalid.
        source: FieldNameError,
    },
}

/// The bytes are not a field name: a field name is a token (RFC 9110 §5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("the field name is not a token"))]
pub struct FieldNameError {
    source: TokenError,
}

impl FieldNameError {
    /// Why the bytes are not a token.
    pub const fn token_error(self) -> TokenError {
        self.source
    }
}

#[cfg(test)]
mod tests;
