//! Access the indexing policies without mutating their checked values.

use super::{HeadTypes, RequestControl, RequestHead, ResponseControl, ResponseHead};
use crate::field::FieldIndexing;

/// Copies indexing policies out of a value or a borrowed view.
pub trait IntoOwnedIndexing {
    /// The indexing policies without references.
    type Owned;

    /// Returns the policies as owned values, preserving the active form of a sum.
    fn into_owned(self) -> Self::Owned;
}

impl IntoOwnedIndexing for FieldIndexing {
    type Owned = Self;

    fn into_owned(self) -> Self::Owned {
        self
    }
}

impl IntoOwnedIndexing for &FieldIndexing {
    type Owned = FieldIndexing;

    fn into_owned(self) -> Self::Owned {
        *self
    }
}

impl IntoOwnedIndexing for &mut FieldIndexing {
    type Owned = FieldIndexing;

    fn into_owned(self) -> Self::Owned {
        *self
    }
}

/// Request control data whose indexing policies can be read and edited.
pub trait IndexedRequestControl: RequestControl {
    /// The owned indexing policies of the active request form.
    type Indexing;
    /// The borrowed indexing policies of the active request form.
    type IndexingRef<'a>: IntoOwnedIndexing<Owned = Self::Indexing>
    where
        Self: 'a;
    /// The indexing policies of the active request form, borrowed mutably.
    type IndexingMut<'a>: IntoOwnedIndexing<Owned = Self::Indexing>
    where
        Self: 'a;

    /// Borrows the indexing policies.
    fn indexing_ref(&self) -> Self::IndexingRef<'_>;

    /// Borrows the indexing policies mutably.
    fn indexing_mut(&mut self) -> Self::IndexingMut<'_>;

    /// Copies the indexing policies.
    fn indexing(&self) -> Self::Indexing {
        self.indexing_ref().into_owned()
    }
}

impl<T: HeadTypes> IndexedRequestControl for RequestHead<T>
where
    T::RequestControl: IndexedRequestControl,
{
    type Indexing = <T::RequestControl as IndexedRequestControl>::Indexing;
    type IndexingRef<'a>
        = <T::RequestControl as IndexedRequestControl>::IndexingRef<'a>
    where
        Self: 'a;
    type IndexingMut<'a>
        = <T::RequestControl as IndexedRequestControl>::IndexingMut<'a>
    where
        Self: 'a;

    fn indexing_ref(&self) -> Self::IndexingRef<'_> {
        self.control.indexing_ref()
    }

    fn indexing_mut(&mut self) -> Self::IndexingMut<'_> {
        self.control.indexing_mut()
    }
}

/// Response control data whose indexing policies can be read and edited.
pub trait IndexedResponseControl: ResponseControl {
    /// The owned indexing policies of the active response form.
    type Indexing;
    /// The borrowed indexing policies of the active response form.
    type IndexingRef<'a>: IntoOwnedIndexing<Owned = Self::Indexing>
    where
        Self: 'a;
    /// The indexing policies of the active response form, borrowed mutably.
    type IndexingMut<'a>: IntoOwnedIndexing<Owned = Self::Indexing>
    where
        Self: 'a;

    /// Borrows the indexing policies.
    fn indexing_ref(&self) -> Self::IndexingRef<'_>;

    /// Borrows the indexing policies mutably.
    fn indexing_mut(&mut self) -> Self::IndexingMut<'_>;

    /// Copies the indexing policies.
    fn indexing(&self) -> Self::Indexing {
        self.indexing_ref().into_owned()
    }
}

impl<T: HeadTypes> IndexedResponseControl for ResponseHead<T>
where
    T::ResponseControl: IndexedResponseControl,
{
    type Indexing = <T::ResponseControl as IndexedResponseControl>::Indexing;
    type IndexingRef<'a>
        = <T::ResponseControl as IndexedResponseControl>::IndexingRef<'a>
    where
        Self: 'a;
    type IndexingMut<'a>
        = <T::ResponseControl as IndexedResponseControl>::IndexingMut<'a>
    where
        Self: 'a;

    fn indexing_ref(&self) -> Self::IndexingRef<'_> {
        self.control.indexing_ref()
    }

    fn indexing_mut(&mut self) -> Self::IndexingMut<'_> {
        self.control.indexing_mut()
    }
}
