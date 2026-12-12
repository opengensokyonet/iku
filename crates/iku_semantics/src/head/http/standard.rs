//! Requests that target a URI.

use super::{ConnectWithoutAuthorityFormSnafu, RequestControlError};
use crate::field::{FieldIndexing, WithIndexing};
use crate::head::{IndexedRequestControl, IntoOwnedIndexing, IntoPlain, RequestControl};
use crate::method::Method;
use crate::target::{IndexedTargetUri, IndexedTargetUriRef, TargetUri, TargetUriRef};
use bytes::Bytes;
use core::borrow::Borrow;
use nitori_hetero::sum::Alternative;

/// A request for a target URI using a method other than CONNECT.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Standard {
    method: Method,
    target: TargetUri,
}

impl RequestControl for Standard {
    type MethodData = Bytes;
    type Target<'a> = TargetUriRef<'a>;

    fn method(&self) -> &Method<Self::MethodData> {
        &self.method
    }

    fn target(&self) -> Self::Target<'_> {
        (&self.target).into()
    }
}

/// A request for a target URI with indexing policies for its control data.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IndexedStandard {
    method: WithIndexing<Method>,
    target: IndexedTargetUri,
}

impl RequestControl for IndexedStandard {
    type MethodData = Bytes;
    type Target<'a> = IndexedTargetUriRef<'a>;

    fn method(&self) -> &Method<Self::MethodData> {
        &self.method.value
    }

    fn target(&self) -> Self::Target<'_> {
        (&self.target).into()
    }
}

impl IntoPlain for IndexedStandard {
    type Plain = Standard;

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

impl IndexedRequestControl for IndexedStandard {
    type Indexing = StandardIndexing;
    type IndexingRef<'a> = StandardIndexing<&'a FieldIndexing>;
    type IndexingMut<'a> = StandardIndexing<&'a mut FieldIndexing>;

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
pub trait StandardRequests<I = ()>: Sized {
    /// Constructs a request for `target`. A control type with indexing policies
    /// uses Allow for the method and each part of the target.
    ///
    /// # Errors
    ///
    /// CONNECT requires the authority form.
    fn standard(method: Method, target: TargetUri) -> Result<Self, RequestControlError>;
}

/// Constructs requests for a target URI with explicit indexing policies.
/// In a sum, `I` selects the alternative.
pub trait IndexedStandardRequests<I = ()>: StandardRequests<I> {
    /// Constructs a request for `target` with the supplied policies.
    ///
    /// # Errors
    ///
    /// CONNECT requires the authority form.
    fn standard_with_indexing_policy(
        method: WithIndexing<Method>,
        target: IndexedTargetUri,
    ) -> Result<Self, RequestControlError>;
}

fn check_method(method: &Method) -> Result<(), RequestControlError> {
    if *method == Method::CONNECT {
        return ConnectWithoutAuthorityFormSnafu.fail();
    }
    Ok(())
}

impl StandardRequests for Standard {
    fn standard(method: Method, target: TargetUri) -> Result<Self, RequestControlError> {
        check_method(&method)?;
        Ok(Self { method, target })
    }
}

impl StandardRequests for IndexedStandard {
    fn standard(method: Method, target: TargetUri) -> Result<Self, RequestControlError> {
        Self::standard_with_indexing_policy(
            WithIndexing {
                value: method,
                indexing: FieldIndexing::Allow,
            },
            target.into(),
        )
    }
}

impl IndexedStandardRequests for IndexedStandard {
    fn standard_with_indexing_policy(
        method: WithIndexing<Method>,
        target: IndexedTargetUri,
    ) -> Result<Self, RequestControlError> {
        check_method(&method.value)?;
        Ok(Self { method, target })
    }
}

impl<I, S: Alternative<Standard, I>> StandardRequests<(Standard, I)> for S {
    fn standard(method: Method, target: TargetUri) -> Result<Self, RequestControlError> {
        Standard::standard(method, target).map(Self::inject)
    }
}

impl<I, S: Alternative<IndexedStandard, I>> StandardRequests<(IndexedStandard, I)> for S {
    fn standard(method: Method, target: TargetUri) -> Result<Self, RequestControlError> {
        IndexedStandard::standard(method, target).map(Self::inject)
    }
}

impl<I, S: Alternative<IndexedStandard, I>> IndexedStandardRequests<(IndexedStandard, I)> for S {
    fn standard_with_indexing_policy(
        method: WithIndexing<Method>,
        target: IndexedTargetUri,
    ) -> Result<Self, RequestControlError> {
        IndexedStandard::standard_with_indexing_policy(method, target).map(Self::inject)
    }
}
