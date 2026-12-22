//! The `Content-Length` field (RFC 9110 §8.6).

use crate::field::{
    Field, FieldDefinition, FieldLineWithoutIndexing, FieldName, FieldSection, FieldValue,
    ParseField, ReadField, SetField, list,
};
use bytes::{Buf, Bytes, BytesMut};
use core::fmt::Write;
use nitori_bytes::AsBuf;
use snafu::Snafu;

/// Selects the combined [`ContentLength`] of all `Content-Length` lines.
pub struct ContentLengthKey;

impl FieldDefinition for ContentLengthKey {
    fn name() -> FieldName {
        FieldName::CONTENT_LENGTH
    }

    type Value<D: AsBuf> = ContentLength;
    type Error = ContentLengthError;
}

impl<D: AsBuf> ParseField<D> for ContentLengthKey {
    fn parse_field(
        values: impl Iterator<Item = FieldValue<D>>,
    ) -> Result<Option<ContentLength>, ContentLengthError> {
        let mut values = values.peekable();
        if values.peek().is_none() {
            return Ok(None);
        }
        let mut length = None;
        let mut position = 0;
        for value in values {
            list::try_for_each_member_buf([&value], |member| {
                let number = parse_decimal(member, position)?;
                match length {
                    None => length = Some(number),
                    Some(first) if first != number => {
                        return DifferentValuesSnafu {
                            member: position,
                            first,
                            second: number,
                        }
                        .fail();
                    }
                    Some(_) => {}
                }
                position += 1;
                Ok(())
            })?;
        }
        match length {
            Some(octets) => Ok(Some(ContentLength(octets))),
            None => EmptySnafu.fail(),
        }
    }
}

impl<L: Field> ReadField<ContentLengthKey> for FieldSection<L> {
    type Data<'a>
        = Bytes
    where
        Self: 'a;
    type Output<'a>
        = ContentLength
    where
        Self: 'a;

    fn read_field(&self, _: ContentLengthKey) -> Result<Option<ContentLength>, ContentLengthError> {
        ContentLength::from_fields(self)
    }
}

impl SetField<ContentLengthKey> for FieldSection {
    type Error = !;

    fn set_field(&mut self, _: ContentLengthKey, value: ContentLength) -> Result<(), !> {
        self.replace_indexed_group(ContentLengthKey::name(), value.to_field_value(), []);
        Ok(())
    }
}

impl SetField<ContentLengthKey> for FieldSection<FieldLineWithoutIndexing> {
    type Error = !;

    fn set_field(&mut self, _: ContentLengthKey, value: ContentLength) -> Result<(), !> {
        self.replace_group(ContentLengthKey::name(), value.to_field_value(), []);
        Ok(())
    }
}

/// The length of a message's content in octets, as the `Content-Length` field
/// gives it (RFC 9110 §8.6).
///
/// HTTP/3 checks it against the length of the DATA frames ([RFC 9114
/// §4.1.2]); HTTP/1.1 frames the content with it.
///
/// [RFC 9114 §4.1.2]: https://www.rfc-editor.org/rfc/rfc9114.html#section-4.1.2
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContentLength(u64);

impl ContentLength {
    /// The length `octets`.
    pub const fn new(octets: u64) -> Self {
        Self(octets)
    }

    /// Reads the `Content-Length` lines of `fields`; `None` when there are
    /// none.
    ///
    /// The value is `1*DIGIT`. When it is a comma-separated list of the same
    /// number, over one line or several, it is read as that number: RFC 9110
    /// §8.6 lets a recipient replace such a list with a single instance, since
    /// an upstream processor likely duplicated or combined the field. Empty
    /// members of the list are ignored, as in any list (§5.6.1). The members
    /// are compared as numbers, so `42, 042` is 42.
    ///
    /// The lines of `fields` stay as they were received. An application that
    /// forwards the message replaces them with the length read, unless they
    /// are one line with one number already: a sender must not forward a
    /// value that is not `1*DIGIT` (§8.6), and must not generate several lines
    /// of this field (§5.3).
    ///
    /// ```
    /// use iku_semantics::{
    ///     content_length::{ContentLength, ContentLengthKey},
    ///     field::{FieldIndexing, FieldLine, FieldName, FieldSection, FieldValue, SetField},
    /// };
    ///
    /// let mut fields: FieldSection = FieldSection::new();
    /// fields.append(FieldLine {
    ///     name: FieldName::CONTENT_LENGTH,
    ///     value: FieldValue::from_static("42, 42")?,
    ///     indexing: FieldIndexing::Allow,
    /// });
    /// let length = ContentLength::from_fields(&fields)?.expect("a length was received");
    /// assert_eq!(length.get(), 42);
    ///
    /// let Ok(()) = fields.set_field(ContentLengthKey, length);
    /// let forwarded: Vec<_> = fields.iter().map(|line| line.value.as_bytes()).collect();
    /// assert_eq!(forwarded, [b"42"]);
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`ContentLengthError`] for the first rule that the lines break, going
    /// through the members in order.
    pub fn from_fields<L: Field>(
        fields: &FieldSection<L>,
    ) -> Result<Option<Self>, ContentLengthError> {
        let name = ContentLengthKey::name();
        ContentLengthKey::parse_field(fields.get_all(&name).map(FieldValue::from))
    }

    /// The length in octets.
    pub const fn get(self) -> u64 {
        self.0
    }

    /// The length as a field value: decimal digits without leading zeros.
    pub fn to_field_value(self) -> FieldValue {
        let mut digits = BytesMut::with_capacity(20);
        // Invariant: writing to a `BytesMut` grows it and never fails.
        write!(digits, "{}", self.0).expect("a BytesMut takes any text");
        // Digits are visible ASCII.
        FieldValue::from_checked(digits.freeze())
    }
}

/// The number that `digits`, the non-empty member at `member`, is in decimal.
fn parse_decimal(mut digits: impl Buf, member: usize) -> Result<u64, ContentLengthError> {
    let mut number: u64 = 0;
    for index in 0..digits.remaining() {
        let digit = digits.get_u8();
        if !digit.is_ascii_digit() {
            return NotDecimalSnafu {
                member,
                index,
                byte: digit,
            }
            .fail();
        }
        number = number
            .checked_mul(10)
            .and_then(|number| number.checked_add(u64::from(digit - b'0')))
            .ok_or(ContentLengthError::OutOfRange { member })?;
    }
    Ok(number)
}

/// The `Content-Length` lines do not give one length (RFC 9110 §8.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum ContentLengthError {
    /// The lines hold no number, only empty values or commas.
    #[snafu(display("content-length holds no number"))]
    Empty,
    /// A member holds a byte that is not a decimal digit.
    #[snafu(display(
        "content-length member {member} holds byte {byte:#04x} at {index}, which is not a decimal digit"
    ))]
    NotDecimal {
        /// Which member, counting the non-empty members of all lines from 0.
        member: usize,
        /// Where the byte is in the member.
        index: usize,
        /// The byte, not a digit.
        byte: u8,
    },
    /// A member is above `u64::MAX`; RFC 9110 §8.6 requires a recipient to
    /// guard against this overflow.
    #[snafu(display("content-length member {member} is above the largest length this type holds"))]
    OutOfRange {
        /// Which member, counting the non-empty members of all lines from 0.
        member: usize,
    },
    /// Two members are different numbers, so the length is unknown.
    #[snafu(display(
        "content-length member {member} is {second}, but the first member is {first}"
    ))]
    DifferentValues {
        /// Which member differs from the first, counting from 0.
        member: usize,
        /// The number of the first member.
        first: u64,
        /// The number of the member that differs.
        second: u64,
    },
}

#[cfg(test)]
mod tests;
