//! Typed access to ordinary fields.

use super::FieldName;
use core::borrow::Borrow;
use nitori_bytes::AsBuf;

/// Identifies an ordinary field independently of its value representation.
///
/// Different keys can use the same value type. Declaring a key does not
/// require a parser or determine how a head stores the field.
pub trait FieldDefinition {
    /// The field name shared by all occurrences.
    fn name() -> FieldName;

    /// The field's semantic value, with byte storage `D` where needed.
    type Value<D: AsBuf>;

    /// Why the field's lines do not yield a valid value.
    type Error;
}

/// Reads the meaning of one field from a section or a whole head.
///
/// The result must agree with interpreting all current lines of the field
/// in order. A head can lend a value checked earlier or parse it on demand.
/// HTTP versions still perform any checks required on receipt.
///
/// ```
/// use core::borrow::Borrow;
/// use iku_semantics::content_length::{ContentLength, ContentLengthError, ContentLengthKey};
/// use iku_semantics::field::{FieldLine, FieldName, FieldSection, FieldValue, ReadField};
///
/// fn length(head: &impl ReadField<ContentLengthKey>)
///     -> Result<Option<ContentLength>, ContentLengthError>
/// {
///     Ok(head.read_field(ContentLengthKey)?.map(|value| *value.borrow()))
/// }
///
/// let mut fields = FieldSection::<FieldLine>::new();
/// assert_eq!(length(&fields)?, None);
/// fields.append(FieldLine::with_default_indexing(
///     FieldName::CONTENT_LENGTH, FieldValue::from_static("42, 042")?,
/// ));
/// assert_eq!(length(&fields)?, Some(ContentLength::new(42)));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub trait ReadField<F: FieldDefinition> {
    /// Byte storage for this read. Values such as a length can ignore it.
    type Data<'a>: AsBuf
    where
        Self: 'a;

    /// An owned value or a result from which the value can be borrowed.
    type Output<'a>: Borrow<F::Value<Self::Data<'a>>>
    where
        Self: 'a;

    /// Reads the field identified by `key`. Only an absent field gives `Ok(None)`.
    ///
    /// # Errors
    ///
    /// Returns the field's error if the lines violate its syntax or rules
    /// for multiple occurrences, even if each line holds a valid HTTP field value.
    fn read_field(&self, key: F) -> Result<Option<Self::Output<'_>>, F::Error>;
}
