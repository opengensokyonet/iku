//! Field values (RFC 9110 §5.5).

use crate::chars::is_whitespace;
use bytes::{Buf, Bytes};
use core::fmt;
use nitori_bytes::AsBuf;
use snafu::Snafu;

/// A field value (RFC 9110 §5.5).
///
/// It holds bytes, not text: besides visible ASCII, space and HTAB it can hold
/// `obs-text` (0x80 to 0xFF), which a recipient treats as opaque data. It holds
/// no other control character and no leading or trailing space or HTAB, and
/// it can be empty.
///
/// This type enforces the full field value syntax of RFC 9110 §5.5.
/// An HTTP/1.1 reader that replaces CR, LF or NUL with spaces must do so
/// before constructing the value.
///
/// HTTP/2 implementations SHOULD validate the full syntax. At a minimum,
/// they MUST treat messages with CR, LF or NUL anywhere in a value, or
/// SP or HTAB at either end, as malformed ([RFC 9113 §8.2.1]).
///
/// HTTP/3 implementations MUST treat a request or response as malformed
/// if a field value contains any character forbidden by `field-content`
/// ([RFC 9114 §10.3]).
///
/// [RFC 9113 §8.2.1]: https://www.rfc-editor.org/rfc/rfc9113.html#section-8.2.1
/// [RFC 9114 §10.3]: https://www.rfc-editor.org/rfc/rfc9114.html#section-10.3
#[derive(Clone)]
pub struct FieldValue<D = Bytes>(D);

super::octets::field_octets!(FieldValue);

impl FieldValue {
    /// As [`FieldValue::new`], without copying `text`.
    ///
    /// # Errors
    ///
    /// As [`FieldValue::new`].
    pub fn from_static(text: &'static str) -> Result<Self, FieldValueError> {
        Self::new(Bytes::from_static(text.as_bytes()))
    }

    /// A value made of other values' bytes that cannot break the rules.
    pub(crate) fn from_checked(bytes: Bytes) -> Self {
        debug_assert!(check(bytes.as_buf()).is_ok());
        Self(bytes)
    }

    /// Consumes the remaining bytes into an owned value, copying if needed.
    ///
    /// # Errors
    ///
    /// As [`FieldValue::new`].
    pub fn from_buf(mut buf: impl Buf) -> Result<Self, FieldValueError> {
        Self::new(buf.copy_to_bytes(buf.remaining()))
    }
}

impl<D: AsBuf> FieldValue<D> {
    /// Checks the whole value and keeps the original storage.
    ///
    /// # Errors
    ///
    /// [`FieldValueError`] for the first rule that the value breaks, checking
    /// leading whitespace, then each byte, then trailing whitespace.
    pub fn new(bytes: D) -> Result<Self, FieldValueError> {
        check(bytes.as_buf())?;
        Ok(Self(bytes))
    }

    /// The number of bytes.
    pub fn len(&self) -> usize {
        self.as_buf().remaining()
    }

    /// Whether the value is empty.
    pub fn is_empty(&self) -> bool {
        !self.as_buf().has_remaining()
    }
}

fn check(mut bytes: impl Buf) -> Result<(), FieldValueError> {
    if bytes.chunk().first().copied().is_some_and(is_whitespace) {
        return LeadingWhitespaceSnafu.fail();
    }
    let mut offset = 0;
    while bytes.has_remaining() {
        let chunk = bytes.chunk();
        if let Some(index) = chunk.iter().position(|&byte| is_control(byte)) {
            return Err(FieldValueError::ControlCharacter {
                index: offset + index,
                character: ControlCharacter(chunk[index]),
            });
        }
        let n = chunk.len();
        if n == bytes.remaining() && chunk.last().copied().is_some_and(is_whitespace) {
            return TrailingWhitespaceSnafu.fail();
        }
        offset += n;
        bytes.advance(n);
    }
    Ok(())
}

/// A control character other than HTAB: 0x00 to 0x1F except 0x09, and 0x7F.
const fn is_control(byte: u8) -> bool {
    (byte < 0x20 && byte != b'\t') || byte == 0x7f
}

impl<D: AsBuf> fmt::Debug for FieldValue<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FieldValue(\"")?;
        let mut buf = self.as_buf();
        while buf.has_remaining() {
            let chunk = buf.chunk();
            write!(f, "{}", chunk.escape_ascii())?;
            buf.advance(chunk.len());
        }
        f.write_str("\")")
    }
}

/// The bytes are not a field value (RFC 9110 §5.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum FieldValueError {
    /// The value starts with a space or HTAB.
    #[snafu(display("a field value starts with whitespace"))]
    LeadingWhitespace,
    /// The value holds a control character other than HTAB.
    #[snafu(display("a field value holds the control character {character} at {index}"))]
    ControlCharacter {
        /// Where the character is, counted from the start of the value.
        index: usize,
        /// The character.
        character: ControlCharacter,
    },
    /// The value ends with a space or HTAB.
    #[snafu(display("a field value ends with whitespace"))]
    TrailingWhitespace,
}

/// A control character that a field value cannot hold: 0x00 to 0x1F except
/// HTAB (0x09), and DEL (0x7F).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ControlCharacter(u8);

impl ControlCharacter {
    /// The byte.
    pub const fn byte(self) -> u8 {
        self.0
    }

    /// Whether it is CR, LF or NUL, which RFC 9110 §5.5 lets a recipient
    /// replace with a space instead of rejecting the message.
    pub const fn is_cr_lf_or_nul(self) -> bool {
        matches!(self.0, b'\r' | b'\n' | 0)
    }
}

impl fmt::Display for ControlCharacter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#04x}", self.0)
    }
}

#[cfg(test)]
mod tests;
