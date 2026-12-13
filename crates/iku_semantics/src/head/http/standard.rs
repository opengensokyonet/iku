//! Requests that target a URI.

use super::{ConnectWithoutAuthorityFormSnafu, RequestControlError};
use crate::field::{FieldIndexing, WithIndexing};
use crate::head::{IndexedRequestControl, IntoOwnedIndexing, IntoPlain, RequestControl};
use crate::method::Method;
use crate::target::{IndexedTargetUri, IndexedTargetUriRef, TargetUri, TargetUriRef};
use bytes::Bytes;
use core::borrow::Borrow;
use nitori_bytes::AsBuf;
use nitori_hetero::sum::Alternative;

/// A request for a target URI using a method other than CONNECT.
pub struct Standard<M: AsBuf = Bytes, S: AsBuf = Bytes, A: AsBuf = Bytes, P: AsBuf = Bytes> {
    method: Method<M>,
    target: TargetUri<S, A, P>,
}

request_value_traits!(Standard<M, S, A, P> {
    method: Method<M>,
    target: TargetUri<S, A, P>,
});

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf> RequestControl for Standard<M, S, A, P> {
    type MethodData = M;
    type Target<'a>
        = TargetUriRef<'a, S, A, P>
    where
        Self: 'a;

    fn method(&self) -> &Method<Self::MethodData> {
        &self.method
    }

    fn target(&self) -> Self::Target<'_> {
        (&self.target).into()
    }
}

/// A request for a target URI with indexing policies for its control data.
pub struct IndexedStandard<M: AsBuf = Bytes, S: AsBuf = Bytes, A: AsBuf = Bytes, P: AsBuf = Bytes> {
    method: WithIndexing<Method<M>>,
    target: IndexedTargetUri<S, A, P>,
}

request_value_traits!(IndexedStandard<M, S, A, P> {
    method: WithIndexing<Method<M>>,
    target: IndexedTargetUri<S, A, P>,
});

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf> RequestControl for IndexedStandard<M, S, A, P> {
    type MethodData = M;
    type Target<'a>
        = IndexedTargetUriRef<'a, S, A, P>
    where
        Self: 'a;

    fn method(&self) -> &Method<Self::MethodData> {
        &self.method.value
    }

    fn target(&self) -> Self::Target<'_> {
        (&self.target).into()
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf> IntoPlain for IndexedStandard<M, S, A, P> {
    type Plain = Standard<M, S, A, P>;

    fn into_plain(self) -> Self::Plain {
        Standard {
            method: self.method.into_plain(),
            target: self.target.into_plain(),
        }
    }
}

/// The indexing policies of a request for a target URI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StandardIndexing<P = FieldIndexing> {
    /// The method policy.
    pub method: P,
    /// The target scheme policy.
    pub scheme: P,
    /// The target authority policy, when the authority is present.
    pub authority: Option<P>,
    /// The target path and query policy.
    pub path_and_query: P,
}

impl<P: Borrow<FieldIndexing>> IntoOwnedIndexing for StandardIndexing<P> {
    type Owned = StandardIndexing;

    fn into_owned(self) -> Self::Owned {
        StandardIndexing {
            method: *self.method.borrow(),
            scheme: *self.scheme.borrow(),
            authority: self.authority.map(|mark| *mark.borrow()),
            path_and_query: *self.path_and_query.borrow(),
        }
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf> IndexedRequestControl for IndexedStandard<M, S, A, P> {
    type Indexing = StandardIndexing;
    type IndexingRef<'a>
        = StandardIndexing<&'a FieldIndexing>
    where
        Self: 'a;
    type IndexingMut<'a>
        = StandardIndexing<&'a mut FieldIndexing>
    where
        Self: 'a;

    fn indexing_ref(&self) -> Self::IndexingRef<'_> {
        let target = self.target();
        StandardIndexing {
            method: &self.method.indexing,
            scheme: &target.scheme.indexing,
            authority: target.authority.map(|authority| &authority.indexing),
            path_and_query: &target.path_and_query.indexing,
        }
    }

    fn indexing_mut(&mut self) -> Self::IndexingMut<'_> {
        let target = self.target.indexing_mut();
        StandardIndexing {
            method: &mut self.method.indexing,
            scheme: target.scheme,
            authority: target.authority,
            path_and_query: target.path_and_query,
        }
    }
}

/// Constructs requests for a target URI. In a sum, `I` selects the alternative.
pub trait StandardRequests<
    I = (),
    M: AsBuf = Bytes,
    S: AsBuf = Bytes,
    A: AsBuf = Bytes,
    P: AsBuf = Bytes,
>: Sized
{
    /// Constructs a request for `target`. A control type with indexing policies
    /// uses Allow for the method and each part of the target.
    ///
    /// # Errors
    ///
    /// CONNECT requires the authority form.
    fn standard(method: Method<M>, target: TargetUri<S, A, P>)
    -> Result<Self, RequestControlError>;
}

/// Constructs requests for a target URI with explicit indexing policies.
/// In a sum, `I` selects the alternative.
pub trait IndexedStandardRequests<
    I = (),
    M: AsBuf = Bytes,
    S: AsBuf = Bytes,
    A: AsBuf = Bytes,
    P: AsBuf = Bytes,
>: StandardRequests<I, M, S, A, P>
{
    /// Constructs a request for `target` with the supplied policies.
    ///
    /// # Errors
    ///
    /// CONNECT requires the authority form.
    fn standard_with_indexing_policy(
        method: WithIndexing<Method<M>>,
        target: IndexedTargetUri<S, A, P>,
    ) -> Result<Self, RequestControlError>;
}

fn check_method<M: AsBuf>(method: &Method<M>) -> Result<(), RequestControlError> {
    if method == Method::<M>::connect() {
        return ConnectWithoutAuthorityFormSnafu.fail();
    }
    Ok(())
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf> StandardRequests<(), M, S, A, P>
    for Standard<M, S, A, P>
{
    fn standard(
        method: Method<M>,
        target: TargetUri<S, A, P>,
    ) -> Result<Self, RequestControlError> {
        check_method(&method)?;
        Ok(Self { method, target })
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf> StandardRequests<(), M, S, A, P>
    for IndexedStandard<M, S, A, P>
{
    fn standard(
        method: Method<M>,
        target: TargetUri<S, A, P>,
    ) -> Result<Self, RequestControlError> {
        Self::standard_with_indexing_policy(
            WithIndexing {
                value: method,
                indexing: FieldIndexing::Allow,
            },
            target.into(),
        )
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf> IndexedStandardRequests<(), M, S, A, P>
    for IndexedStandard<M, S, A, P>
{
    fn standard_with_indexing_policy(
        method: WithIndexing<Method<M>>,
        target: IndexedTargetUri<S, A, P>,
    ) -> Result<Self, RequestControlError> {
        check_method(&method.value)?;
        Ok(Self { method, target })
    }
}

impl<I, M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, T>
    StandardRequests<(Standard<M, S, A, P>, I), M, S, A, P> for T
where
    T: Alternative<Standard<M, S, A, P>, I>,
{
    fn standard(
        method: Method<M>,
        target: TargetUri<S, A, P>,
    ) -> Result<Self, RequestControlError> {
        Standard::standard(method, target).map(Self::inject)
    }
}

impl<I, M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, T>
    StandardRequests<(IndexedStandard<M, S, A, P>, I), M, S, A, P> for T
where
    T: Alternative<IndexedStandard<M, S, A, P>, I>,
{
    fn standard(
        method: Method<M>,
        target: TargetUri<S, A, P>,
    ) -> Result<Self, RequestControlError> {
        IndexedStandard::standard(method, target).map(Self::inject)
    }
}

impl<I, M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, T>
    IndexedStandardRequests<(IndexedStandard<M, S, A, P>, I), M, S, A, P> for T
where
    T: Alternative<IndexedStandard<M, S, A, P>, I>,
{
    fn standard_with_indexing_policy(
        method: WithIndexing<Method<M>>,
        target: IndexedTargetUri<S, A, P>,
    ) -> Result<Self, RequestControlError> {
        IndexedStandard::standard_with_indexing_policy(method, target).map(Self::inject)
    }
}
