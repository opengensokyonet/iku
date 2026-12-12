//! Checked names and values borrowed from a field line.

use super::{Field, FieldName, FieldValue};
use nitori_bytes::AsBuf;

/// Read a line as a checked name and value, independently of its layout.
///
/// Each accessor returns the checked wrapper by value. Its storage can
/// borrow from the line, including from a buffer valid for just this step
/// of an iteration. Different lines can use different storage behind a
/// common view. No indexing policy is required.
///
/// A reference to any [`Field`] already provides this view. Its wrappers
/// borrow the original storage without copying or checking the bytes again.
///
/// ```
/// use bytes::Buf;
/// use iku_semantics::field::{FieldLine, FieldName, FieldValue, FieldView};
///
/// fn is_example_host(line: impl FieldView) -> bool {
///     line.name() == FieldName::HOST
///         && line.value() == FieldValue::from_static("example.org").unwrap()
/// }
///
/// let name = FieldName::from_lowercase(b"ho".as_slice().chain(b"st".as_slice()))?;
/// let value = FieldValue::from_static("example.org")?;
/// let line = FieldLine::with_default_indexing(name, value);
/// assert!(is_example_host(&line));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub trait FieldView {
    /// The storage returned with a name for this borrow of the view.
    type NameData<'a>: AsBuf
    where
        Self: 'a;

    /// The storage returned with a value for this borrow of the view.
    type ValueData<'a>: AsBuf
    where
        Self: 'a;

    /// Returns the checked, lowercase field name.
    fn name(&self) -> FieldName<Self::NameData<'_>>;

    /// Returns the checked field value.
    fn value(&self) -> FieldValue<Self::ValueData<'_>>;
}

impl<'line, L: Field + ?Sized> FieldView for &'line L {
    type NameData<'a>
        = &'line L::NameData
    where
        Self: 'a;
    type ValueData<'a>
        = &'line L::ValueData
    where
        Self: 'a;

    fn name(&self) -> FieldName<Self::NameData<'_>> {
        Field::name(*self).into()
    }

    fn value(&self) -> FieldValue<Self::ValueData<'_>> {
        Field::value(*self).into()
    }
}
