//! Typed access to ordinary fields.

use super::{FieldName, FieldValue};
use bytes::Bytes;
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

/// Parses the values of one ordinary field, in section order.
///
/// The caller selects all occurrences of this field. Each value can outlive
/// the step that yielded it. A parser can move its storage into the result
/// or consume the bytes directly. Storage may also borrow from the input.
/// A field that needs to concatenate its values can require
/// [`nitori_bytes::Join`] on its own implementation.
///
/// ```
/// use iku_semantics::field::{FieldValue, ParseField};
/// use iku_semantics::host::{HostField, HostKey};
///
/// let input = String::from("Example.org:443");
/// let value = FieldValue::new(input.as_bytes())?;
/// let host: HostField<&[u8]> = HostKey::parse_field(core::iter::once(value))?.unwrap();
/// assert_eq!(host.authority().unwrap().host_bytes(), b"Example.org");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub trait ParseField<D: AsBuf>: FieldDefinition {
    /// Returns `Ok(None)` for no occurrences. An empty value counts as an
    /// occurrence and is interpreted according to the field's own rules.
    ///
    /// # Errors
    ///
    /// Returns the field's error if the values violate its syntax or rules
    /// for multiple occurrences.
    fn parse_field(
        values: impl Iterator<Item = FieldValue<D>>,
    ) -> Result<Option<Self::Value<D>>, Self::Error>;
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

/// Sets the complete semantic value of a field.
///
/// The input storage `D` can differ from the storage used by a reader.
/// For a value independent of `D`, implement the trait with the default
/// parameter so callers can pass the value without specifying a byte type.
///
/// ```
/// use iku_semantics::content_length::{ContentLength, ContentLengthKey};
/// use iku_semantics::field::SetField;
///
/// struct Headers {
///     length: Option<ContentLength>,
/// }
///
/// impl SetField<ContentLengthKey> for Headers {
///     type Error = !;
///
///     fn set_field(
///         &mut self,
///         _: ContentLengthKey,
///         value: ContentLength,
///     ) -> Result<(), Self::Error> {
///         self.length = Some(value);
///         Ok(())
///     }
/// }
///
/// let mut headers = Headers { length: None };
/// let Ok(()) = headers.set_field(ContentLengthKey, ContentLength::new(42));
/// assert_eq!(headers.length, Some(ContentLength::new(42)));
/// ```
pub trait SetField<F: FieldDefinition, D: AsBuf = Bytes> {
    /// Why the implementation cannot set the value. Use `!` if it always can.
    type Error;

    /// Sets the field to `value`, replacing any previous value as a whole.
    ///
    /// # Errors
    ///
    /// Returns the implementation's error if it cannot store the new value.
    /// On `Err`, all observable state must remain unchanged, including control
    /// data, field lines and their order, indexing policies and the results of
    /// typed reads. Implementations may rebuild internal caches.
    fn set_field(&mut self, key: F, value: F::Value<D>) -> Result<(), Self::Error>;
}

/// A field whose semantic value supports appending individual members.
///
/// A member can occupy part of a field line. Multiple occurrences of a
/// field name alone do not imply that the field supports this operation.
/// For example, a second `Host` line is an error.
///
/// ```compile_fail,E0277
/// use iku_semantics::field::MemberField;
/// use iku_semantics::host::HostKey;
///
/// fn accepts_members(_: impl MemberField) {}
/// accepts_members(HostKey);
/// ```
pub trait MemberField: FieldDefinition {
    /// One member of the field's value, with byte storage `D` where needed.
    type Member<D: AsBuf>;
}

/// Appends one member to a field independently of [`SetField`].
///
/// The implementation chooses how to represent the resulting sequence
/// on field lines. Use [`FieldSection::append`](super::FieldSection::append)
/// to add a complete line to a section.
pub trait AppendMember<F: MemberField, D: AsBuf = Bytes> {
    /// Why the implementation cannot append this member.
    type Error;

    /// Adds `member` after the existing members, preserving their order.
    ///
    /// # Errors
    ///
    /// Returns the implementation's error if it cannot extend the field,
    /// for example because it cannot parse the existing members.
    /// On `Err`, all observable state must remain unchanged, as for
    /// [`SetField::set_field`].
    fn append_member(&mut self, key: F, member: F::Member<D>) -> Result<(), Self::Error>;
}
