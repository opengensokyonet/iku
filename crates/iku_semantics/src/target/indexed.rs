//! Request targets that retain each pseudo-header's indexing policy.

use super::{
    AsteriskTarget, IndexedAsteriskTargetRef, IndexedTargetUriRef, MissingAuthorityError,
    TargetUri, check_authority,
};
use crate::field::{FieldIndexing, WithIndexing};
use crate::head::{IntoOwnedIndexing, IntoPlain};
use core::borrow::Borrow;
use iku_uri::{Authority, PathAndQuery, Scheme};

/// A checked target URI with a separate policy for each pseudo-header.
///
/// Ordinary requests and extended CONNECT use the same URI components.
/// The path and query share the policy of `:path`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IndexedTargetUri {
    scheme: WithIndexing<Scheme>,
    authority: Option<WithIndexing<Authority>>,
    path_and_query: WithIndexing<PathAndQuery>,
}

impl IndexedTargetUri {
    /// Combines the components with their supplied policies.
    ///
    /// # Errors
    ///
    /// [`MissingAuthorityError`] if an HTTP or HTTPS target lacks an authority.
    pub fn new(
        scheme: WithIndexing<Scheme>,
        authority: Option<WithIndexing<Authority>>,
        path_and_query: WithIndexing<PathAndQuery>,
    ) -> Result<Self, MissingAuthorityError> {
        check_authority(&scheme.value, authority.as_ref().map(|a| &a.value))?;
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

impl<'a> From<&'a IndexedTargetUri> for IndexedTargetUriRef<'a> {
    fn from(uri: &'a IndexedTargetUri) -> Self {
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
impl From<TargetUri> for IndexedTargetUri {
    fn from(uri: TargetUri) -> Self {
        Self {
            scheme: allow(uri.scheme),
            authority: uri.authority.map(allow),
            path_and_query: allow(uri.path_and_query),
        }
    }
}

impl IntoPlain for IndexedTargetUri {
    type Plain = TargetUri;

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
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IndexedAsteriskTarget {
    pub(crate) scheme: WithIndexing<Scheme>,
    pub(crate) authority: Option<WithIndexing<Authority>>,
    pub(crate) path_indexing: FieldIndexing,
}

impl IndexedAsteriskTarget {
    /// Combines the components with the policy for the literal `*`.
    ///
    /// # Errors
    ///
    /// [`MissingAuthorityError`] if an HTTP or HTTPS target lacks an authority.
    pub fn new(
        scheme: WithIndexing<Scheme>,
        authority: Option<WithIndexing<Authority>>,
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

impl<'a> From<&'a IndexedAsteriskTarget> for IndexedAsteriskTargetRef<'a> {
    fn from(target: &'a IndexedAsteriskTarget) -> Self {
        Self {
            scheme: &target.scheme,
            authority: target.authority.as_ref(),
            path_indexing: &target.path_indexing,
        }
    }
}

/// Starts each present component and the literal `*` with [`FieldIndexing::Allow`].
impl From<AsteriskTarget> for IndexedAsteriskTarget {
    fn from(target: AsteriskTarget) -> Self {
        Self {
            scheme: allow(target.scheme),
            authority: target.authority.map(allow),
            path_indexing: FieldIndexing::Allow,
        }
    }
}

impl IntoPlain for IndexedAsteriskTarget {
    type Plain = AsteriskTarget;

    fn into_plain(self) -> Self::Plain {
        AsteriskTarget {
            scheme: self.scheme.value,
            authority: self.authority.map(IntoPlain::into_plain),
        }
    }
}
