//! Checked names and values borrowed from a field line.

use super::{Field, FieldIndexing, FieldName, FieldValue, IndexedFieldLine};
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

/// A field view that exposes the compression policy of this occurrence.
///
/// The policy can be stored separately from the name and value. Reading it
/// by value allows a view to decode a packed representation. A reference to
/// an [`IndexedFieldLine`] copies the existing policy, even when it differs
/// from the default for the name.
///
/// A plain field line does not supply a policy.
///
/// ```compile_fail,E0277
/// use iku_semantics::field::{FieldLineWithoutIndexing, IndexedFieldView};
///
/// fn forward(line: impl IndexedFieldView) {}
/// fn plain(line: &FieldLineWithoutIndexing) {
///     forward(line);
/// }
/// ```
pub trait IndexedFieldView: FieldView {
    /// Returns the actual indexing policy for this line.
    fn indexing(&self) -> FieldIndexing;
}

impl<L: IndexedFieldLine + ?Sized> IndexedFieldView for &L {
    fn indexing(&self) -> FieldIndexing {
        *IndexedFieldLine::indexing_policy(*self)
    }
}
