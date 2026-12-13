//! Read ordinary fields in section order or by name.

use super::{Field, FieldName, FieldSection, FieldView, IndexedFieldLine, IndexedFieldView};
use crate::head::{HeadTypes, RequestHead, ResponseHead};
use nitori_bytes::AsBuf;
use nitori_iter::{FromIter, LendNext};

/// Iteration over checked field views. An item may borrow the current step.
///
/// Implement [`LendNext`] for a mutable borrow of your iterator, or use
/// [`FromIter`] to adapt an ordinary iterator over references to stored lines.
/// When the iterator reuses storage, finish using a line before advancing
/// the cursor, even when switching between indexed and ordinary access.
///
/// ```compile_fail,E0499
/// use iku_semantics::field::{FieldLine, FieldRows, IndexedFieldRows, IndexedFieldView};
/// use nitori_iter::LendNext;
///
/// struct Scratch(FieldLine);
///
/// impl<'a> LendNext for &'a mut Scratch {
///     type Item = &'a FieldLine;
///
///     fn lend_next(self) -> Option<Self::Item> {
///         Some(&self.0)
///     }
/// }
///
/// fn advance(rows: &mut Scratch) {
///     let line = rows.next_indexed().unwrap();
///     let _ = rows.next();
///     let _ = line.indexing();
/// }
/// ```
pub trait FieldRows {
    /// The view for this borrow of the iterator.
    type Line<'a>: FieldView
    where
        Self: 'a;

    /// Advances to the next field line.
    fn next(&mut self) -> Option<Self::Line<'_>>;
}

impl<I: ?Sized> FieldRows for I
where
    for<'a> &'a mut I: LendNext<Item: FieldView>,
{
    type Line<'a>
        = <&'a mut I as LendNext>::Item
    where
        Self: 'a;

    fn next(&mut self) -> Option<Self::Line<'_>> {
        self.lend_next()
    }
}

/// Read all the ordinary field lines of a section or those of one name.
///
/// Both operations keep section order and yield each occurrence separately.
/// A lookup can use a name index or scan the rows with [`Matching`].
/// The caller can read a request, response or field section in the same way.
///
/// ```
/// use iku_semantics::field::{
///     FieldLine, FieldName, FieldRows, FieldSection, FieldValue, FieldView, FieldsView,
/// };
///
/// fn cookie_bytes(fields: &impl FieldsView) -> usize {
///     let name = FieldName::COOKIE;
///     let mut rows = fields.matching(&name);
///     let mut bytes = 0;
///     while let Some(line) = rows.next() {
///         bytes += line.value().len();
///     }
///     bytes
/// }
///
/// let mut section = FieldSection::new();
/// for value in ["a=1", "a=22"] {
///     section.append(FieldLine::with_default_indexing(
///         FieldName::COOKIE, FieldValue::from_static(value)?,
///     ));
/// }
/// assert_eq!(cookie_bytes(&section), 7);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub trait FieldsView {
    /// All field lines, in section order.
    type Rows<'a>: FieldRows
    where
        Self: 'a;
    /// The field lines of the requested name, in section order.
    type Matches<'a, D: AsBuf + 'a>: FieldRows
    where
        Self: 'a;

    /// Iterates over the entire section.
    fn rows(&self) -> Self::Rows<'_>;

    /// Iterates over the complete lines of `name`, without combining their values.
    fn matching<'a, D: AsBuf + 'a>(&'a self, name: &'a FieldName<D>) -> Self::Matches<'a, D>;
}

/// A scan of an existing field iterator that yields only lines of one name.
pub struct Matching<'q, I, D> {
    rows: I,
    name: &'q FieldName<D>,
}

impl<'q, I: FieldRows, D: AsBuf> Matching<'q, I, D> {
    /// Filters `rows` by name, retaining the original view of each matching line.
    pub fn new(rows: I, name: &'q FieldName<D>) -> Self {
        Self { rows, name }
    }
}

impl<I: FieldRows, D: AsBuf> FieldRows for Matching<'_, I, D> {
    type Line<'a>
        = I::Line<'a>
    where
        Self: 'a;
    fn next(&mut self) -> Option<Self::Line<'_>> {
        while let Some(line) = self.rows.next() {
            if line.name() == *self.name {
                return Some(line);
            }
        }
        None
    }
}

impl<L: Field> FieldsView for FieldSection<L> {
    type Rows<'a>
        = FromIter<core::slice::Iter<'a, L>>
    where
        Self: 'a;
    type Matches<'a, D: AsBuf + 'a>
        = Matching<'a, Self::Rows<'a>, D>
    where
        Self: 'a;

    fn rows(&self) -> Self::Rows<'_> {
        FromIter(self.into_iter())
    }
    fn matching<'a, D: AsBuf + 'a>(&'a self, name: &'a FieldName<D>) -> Self::Matches<'a, D> {
        Matching::new(self.rows(), name)
    }
}

/// Rows that can supply the original indexing policy of each line.
///
/// Both entry points advance a single cursor. Calling [`FieldRows::next`]
/// followed by [`Self::next_indexed`] reads successive lines. To read the
/// name, value and policy of one occurrence, call only `next_indexed`.
pub trait IndexedFieldRows: FieldRows {
    /// The indexed view for this step.
    type IndexedLine<'a>: IndexedFieldView
    where
        Self: 'a;
    /// Returns the next line with its original indexing policy.
    fn next_indexed(&mut self) -> Option<Self::IndexedLine<'_>>;
}

impl<I: ?Sized> IndexedFieldRows for I
where
    for<'a> &'a mut I: LendNext<Item: IndexedFieldView>,
{
    type IndexedLine<'a>
        = <&'a mut I as LendNext>::Item
    where
        Self: 'a;
    fn next_indexed(&mut self) -> Option<Self::IndexedLine<'_>> {
        self.lend_next()
    }
}

impl<I: IndexedFieldRows, D: AsBuf> IndexedFieldRows for Matching<'_, I, D> {
    type IndexedLine<'a>
        = I::IndexedLine<'a>
    where
        Self: 'a;
    fn next_indexed(&mut self) -> Option<Self::IndexedLine<'_>> {
        while let Some(row) = self.rows.next_indexed() {
            if row.name() == *self.name {
                return Some(row);
            }
        }
        None
    }
}

/// Ordinary fields with the compression policy of every occurrence.
///
/// Both iterators must yield the same lines in the same order as the
/// corresponding [`FieldsView`] operations. Policies belong to individual
/// occurrences, even if their names and values are identical.
///
/// A plain section cannot recover the original indexing policies.
///
/// ```compile_fail,E0277
/// use iku_semantics::field::{FieldLineWithoutIndexing, FieldSection, IndexedFieldsView};
///
/// fn forward(fields: &impl IndexedFieldsView) {}
/// let plain = FieldSection::<FieldLineWithoutIndexing>::new();
/// forward(&plain);
/// ```
pub trait IndexedFieldsView: FieldsView {
    /// All the ordinary fields, including their indexing policies.
    type IndexedRows<'a>: IndexedFieldRows
    where
        Self: 'a;
    /// Every occurrence of the requested name, with its policy.
    type IndexedMatches<'a, D: AsBuf + 'a>: IndexedFieldRows
    where
        Self: 'a;
    /// Iterates in section order with access to the original policies.
    fn indexed_rows(&self) -> Self::IndexedRows<'_>;
    /// Looks up all lines of `name` without combining them or their policies.
    fn matching_indexed<'a, D: AsBuf + 'a>(
        &'a self,
        name: &'a FieldName<D>,
    ) -> Self::IndexedMatches<'a, D>;
}

macro_rules! forward_indexed {
    () => {
        type IndexedRows<'a>
            = Self::Rows<'a>
        where
            Self: 'a;
        type IndexedMatches<'a, D: AsBuf + 'a>
            = Self::Matches<'a, D>
        where
            Self: 'a;
        fn indexed_rows(&self) -> Self::IndexedRows<'_> {
            self.rows()
        }
        fn matching_indexed<'a, D: AsBuf + 'a>(
            &'a self,
            name: &'a FieldName<D>,
        ) -> Self::IndexedMatches<'a, D> {
            self.matching(name)
        }
    };
}

impl<L: IndexedFieldLine> IndexedFieldsView for FieldSection<L> {
    forward_indexed!();
}

macro_rules! head_fields {
    ($head:ident) => {
        impl<T: HeadTypes> FieldsView for $head<T> {
            type Rows<'a>
                = <FieldSection<T::FieldLine> as FieldsView>::Rows<'a>
            where
                Self: 'a;
            type Matches<'a, D: AsBuf + 'a>
                = <FieldSection<T::FieldLine> as FieldsView>::Matches<'a, D>
            where
                Self: 'a;
            fn rows(&self) -> Self::Rows<'_> {
                self.fields.rows()
            }
            fn matching<'a, D: AsBuf + 'a>(
                &'a self,
                name: &'a FieldName<D>,
            ) -> Self::Matches<'a, D> {
                self.fields.matching(name)
            }
        }
        impl<T: HeadTypes> IndexedFieldsView for $head<T>
        where
            T::FieldLine: IndexedFieldLine,
        {
            forward_indexed!();
        }
    };
}

head_fields!(RequestHead);
head_fields!(ResponseHead);
