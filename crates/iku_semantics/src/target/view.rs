//! Borrow the components of a target without borrowing its storage layout.

use super::{AsteriskTarget, RequestTarget, TargetUri};
use crate::field::{FieldIndexing, WithIndexing};
use crate::head::IntoPlain;
use bytes::Bytes;
use iku_uri::{Authority, PathAndQuery, Scheme};
use nitori_bytes::AsBuf;
use nitori_hetero::sum::{Sum, inject};

/// The borrowed target forms supplied by ordinary HTTP, in the order of
/// [`RequestTarget`]. Extensions add alternatives after these forms.
pub type HttpTargetRef<'a, S = Bytes, A = Bytes, P = Bytes> = Sum![
    TargetUriRef<'a, S, A, P>,
    &'a Authority<A>,
    AsteriskTargetRef<'a, S, A>
];

impl<'a, S: AsBuf, A: AsBuf, P: AsBuf> From<&'a RequestTarget<S, A, P>>
    for HttpTargetRef<'a, S, A, P>
{
    fn from(target: &'a RequestTarget<S, A, P>) -> Self {
        match target {
            RequestTarget::Uri(uri) => inject(TargetUriRef::from(uri)),
            RequestTarget::Authority(authority) => inject(authority),
            RequestTarget::Asterisk(asterisk) => inject(AsteriskTargetRef::from(asterisk)),
        }
    }
}

/// The scheme, optional authority, and path with query borrowed independently.
/// Each reference lives as long as the source, even after the view is dropped.
pub struct TargetUriRef<'a, S: AsBuf = Bytes, A: AsBuf = Bytes, P: AsBuf = Bytes> {
    /// The target scheme.
    pub scheme: &'a Scheme<S>,
    /// The target authority, when present.
    pub authority: Option<&'a Authority<A>>,
    /// The path together with its query.
    pub path_and_query: &'a PathAndQuery<P>,
}

request_component_traits!(TargetUriRef<'a, S, A, P> { scheme, authority, path_and_query });

impl<S: AsBuf, A: AsBuf, P: AsBuf> Copy for TargetUriRef<'_, S, A, P> {}

impl<S: AsBuf, A: AsBuf, P: AsBuf> Clone for TargetUriRef<'_, S, A, P> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<'a, S: AsBuf, A: AsBuf, P: AsBuf> From<&'a TargetUri<S, A, P>> for TargetUriRef<'a, S, A, P> {
    fn from(uri: &'a TargetUri<S, A, P>) -> Self {
        Self {
            scheme: uri.scheme(),
            authority: uri.authority(),
            path_and_query: uri.path_and_query(),
        }
    }
}

/// The components of the target of OPTIONS *.
pub struct AsteriskTargetRef<'a, S: AsBuf = Bytes, A: AsBuf = Bytes> {
    /// The target scheme.
    pub scheme: &'a Scheme<S>,
    /// The target authority, when present.
    pub authority: Option<&'a Authority<A>>,
}

request_component_traits!(AsteriskTargetRef<'a, S, A> { scheme, authority });

impl<S: AsBuf, A: AsBuf> Copy for AsteriskTargetRef<'_, S, A> {}

impl<S: AsBuf, A: AsBuf> Clone for AsteriskTargetRef<'_, S, A> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<'a, S: AsBuf, A: AsBuf> From<&'a AsteriskTarget<S, A>> for AsteriskTargetRef<'a, S, A> {
    fn from(target: &'a AsteriskTarget<S, A>) -> Self {
        Self {
            scheme: target.scheme(),
            authority: target.authority(),
        }
    }
}

/// The ordinary HTTP target forms with the policy of each pseudo-header.
pub type IndexedHttpTargetRef<'a, S = Bytes, A = Bytes, P = Bytes> = Sum![
    IndexedTargetUriRef<'a, S, A, P>,
    &'a WithIndexing<Authority<A>>,
    IndexedAsteriskTargetRef<'a, S, A>
];

/// Borrow each target URI component together with its own indexing policy.
pub struct IndexedTargetUriRef<'a, S: AsBuf = Bytes, A: AsBuf = Bytes, P: AsBuf = Bytes> {
    /// The scheme and its policy.
    pub scheme: &'a WithIndexing<Scheme<S>>,
    /// The authority and its policy, when present.
    pub authority: Option<&'a WithIndexing<Authority<A>>>,
    /// The path and query share one policy.
    pub path_and_query: &'a WithIndexing<PathAndQuery<P>>,
}

request_component_traits!(IndexedTargetUriRef<'a, S, A, P> { scheme, authority, path_and_query });

impl<S: AsBuf, A: AsBuf, P: AsBuf> Copy for IndexedTargetUriRef<'_, S, A, P> {}

impl<S: AsBuf, A: AsBuf, P: AsBuf> Clone for IndexedTargetUriRef<'_, S, A, P> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<'a, S: AsBuf, A: AsBuf, P: AsBuf> IntoPlain for IndexedTargetUriRef<'a, S, A, P> {
    type Plain = TargetUriRef<'a, S, A, P>;

    fn into_plain(self) -> Self::Plain {
        TargetUriRef {
            scheme: &self.scheme.value,
            authority: self.authority.map(|authority| &authority.value),
            path_and_query: &self.path_and_query.value,
        }
    }
}

/// Borrow the target of OPTIONS * and the policy of its fixed path.
pub struct IndexedAsteriskTargetRef<'a, S: AsBuf = Bytes, A: AsBuf = Bytes> {
    /// The scheme and its policy.
    pub scheme: &'a WithIndexing<Scheme<S>>,
    /// The authority and its policy, when present.
    pub authority: Option<&'a WithIndexing<Authority<A>>>,
    /// The policy of the literal `*` in the path pseudo-header.
    pub path_indexing: &'a FieldIndexing,
}

request_component_traits!(IndexedAsteriskTargetRef<'a, S, A> { scheme, authority, path_indexing });

impl<S: AsBuf, A: AsBuf> Copy for IndexedAsteriskTargetRef<'_, S, A> {}

impl<S: AsBuf, A: AsBuf> Clone for IndexedAsteriskTargetRef<'_, S, A> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<'a, S: AsBuf, A: AsBuf> IntoPlain for IndexedAsteriskTargetRef<'a, S, A> {
    type Plain = AsteriskTargetRef<'a, S, A>;

    fn into_plain(self) -> Self::Plain {
        AsteriskTargetRef {
            scheme: &self.scheme.value,
            authority: self.authority.map(|authority| &authority.value),
        }
    }
}
