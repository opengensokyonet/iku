//! Request targets that retain each pseudo-header's indexing policy.

use super::{
    AsteriskTarget, IndexedAsteriskTargetRef, IndexedTargetUriRef, MissingAuthorityError,
    TargetUri, TargetUriError, check_authority, check_target_uri,
};
use crate::field::{FieldIndexing, WithIndexing};
use crate::head::{IntoOwnedIndexing, IntoPlain};
use bytes::Bytes;
use core::borrow::Borrow;
use iku_uri::{Authority, PathAndQuery, Scheme};
use nitori_bytes::AsBuf;

/// A checked target URI with a separate policy for each pseudo-header.
///
/// Ordinary requests and extended CONNECT use the same URI components.
/// The path and query share the policy of `:path`.
#[derive(Clone)]
pub struct IndexedTargetUri<S: AsBuf = Bytes, A: AsBuf = Bytes, P: AsBuf = Bytes> {
    scheme: WithIndexing<Scheme<S>>,
    authority: Option<WithIndexing<Authority<A>>>,
    path_and_query: WithIndexing<PathAndQuery<P>>,
}

request_component_traits!(IndexedTargetUri<S, A, P> { scheme, authority, path_and_query });

impl<S: AsBuf, A: AsBuf, P: AsBuf> IndexedTargetUri<S, A, P> {
    /// Combines the components with their supplied policies.
    ///
    /// # Errors
    ///
    /// [`TargetUriError`] if an HTTP or HTTPS target lacks an authority or has
    /// an empty path, or if a target without an authority has a path starting
    /// with `//`.
    pub fn new(
        scheme: WithIndexing<Scheme<S>>,
        authority: Option<WithIndexing<Authority<A>>>,
        path_and_query: WithIndexing<PathAndQuery<P>>,
    ) -> Result<Self, TargetUriError> {
        check_target_uri(
            &scheme.value,
            authority.as_ref().map(|a| &a.value),
            &path_and_query.value,
        )?;
        Ok(Self {
            scheme,
            authority,
            path_and_query,
        })
    }

    /// Borrows the policies independently, leaving the checked values intact.
    pub fn indexing_mut(&mut self) -> TargetUriIndexing<&mut FieldIndexing> {
        TargetUriIndexing {
            scheme: &mut self.scheme.indexing,
            authority: self.authority.as_mut().map(|a| &mut a.indexing),
            path_and_query: &mut self.path_and_query.indexing,
        }
    }
}

/// The policies of a target URI, without the method or extension fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TargetUriIndexing<P = FieldIndexing> {
    /// The policy of `:scheme`.
    pub scheme: P,
    /// The policy of the authority, when present.
    pub authority: Option<P>,
    /// The policy of `:path`, including the query.
    pub path_and_query: P,
}

impl<P: Borrow<FieldIndexing>> IntoOwnedIndexing for TargetUriIndexing<P> {
    type Owned = TargetUriIndexing;

    fn into_owned(self) -> Self::Owned {
        TargetUriIndexing {
            scheme: *self.scheme.borrow(),
            authority: self.authority.map(|a| *a.borrow()),
            path_and_query: *self.path_and_query.borrow(),
        }
    }
}

impl<'a, S: AsBuf, A: AsBuf, P: AsBuf> From<&'a IndexedTargetUri<S, A, P>>
    for IndexedTargetUriRef<'a, S, A, P>
{
    fn from(uri: &'a IndexedTargetUri<S, A, P>) -> Self {
        Self {
            scheme: &uri.scheme,
            authority: uri.authority.as_ref(),
            path_and_query: &uri.path_and_query,
        }
    }
}

fn allow<T>(value: T) -> WithIndexing<T> {
    WithIndexing {
        value,
        indexing: FieldIndexing::Allow,
    }
}

/// Starts each present component of a plain target with [`FieldIndexing::Allow`].
impl<S: AsBuf, A: AsBuf, P: AsBuf> From<TargetUri<S, A, P>> for IndexedTargetUri<S, A, P> {
    fn from(uri: TargetUri<S, A, P>) -> Self {
        Self {
            scheme: allow(uri.scheme),
            authority: uri.authority.map(allow),
            path_and_query: allow(uri.path_and_query),
        }
    }
}

impl<S: AsBuf, A: AsBuf, P: AsBuf> IntoPlain for IndexedTargetUri<S, A, P> {
    type Plain = TargetUri<S, A, P>;

    fn into_plain(self) -> Self::Plain {
        TargetUri {
            scheme: self.scheme.value,
            authority: self.authority.map(IntoPlain::into_plain),
            path_and_query: self.path_and_query.value,
        }
    }
}

/// An OPTIONS * target with policies for the scheme, optional authority
/// and literal asterisk. The fixed path needs only its policy.
#[derive(Clone)]
pub struct IndexedAsteriskTarget<S: AsBuf = Bytes, A: AsBuf = Bytes> {
    pub(crate) scheme: WithIndexing<Scheme<S>>,
    pub(crate) authority: Option<WithIndexing<Authority<A>>>,
    pub(crate) path_indexing: FieldIndexing,
}

request_component_traits!(IndexedAsteriskTarget<S, A> { scheme, authority, path_indexing });

impl<S: AsBuf, A: AsBuf> IndexedAsteriskTarget<S, A> {
    /// Combines the components with the policy for the literal `*`.
    ///
    /// # Errors
    ///
    /// [`MissingAuthorityError`] if an HTTP or HTTPS target lacks an authority.
    pub fn new(
        scheme: WithIndexing<Scheme<S>>,
        authority: Option<WithIndexing<Authority<A>>>,
        path_indexing: FieldIndexing,
    ) -> Result<Self, MissingAuthorityError> {
        check_authority(&scheme.value, authority.as_ref().map(|a| &a.value))?;
        Ok(Self {
            scheme,
            authority,
            path_indexing,
        })
    }
}

impl<'a, S: AsBuf, A: AsBuf> From<&'a IndexedAsteriskTarget<S, A>>
    for IndexedAsteriskTargetRef<'a, S, A>
{
    fn from(target: &'a IndexedAsteriskTarget<S, A>) -> Self {
        Self {
            scheme: &target.scheme,
            authority: target.authority.as_ref(),
            path_indexing: &target.path_indexing,
        }
    }
}

/// Starts each present component and the literal `*` with [`FieldIndexing::Allow`].
impl<S: AsBuf, A: AsBuf> From<AsteriskTarget<S, A>> for IndexedAsteriskTarget<S, A> {
    fn from(target: AsteriskTarget<S, A>) -> Self {
        Self {
            scheme: allow(target.scheme),
            authority: target.authority.map(allow),
            path_indexing: FieldIndexing::Allow,
        }
    }
}

impl<S: AsBuf, A: AsBuf> IntoPlain for IndexedAsteriskTarget<S, A> {
    type Plain = AsteriskTarget<S, A>;

    fn into_plain(self) -> Self::Plain {
        AsteriskTarget {
            scheme: self.scheme.value,
            authority: self.authority.map(IntoPlain::into_plain),
        }
    }
}
