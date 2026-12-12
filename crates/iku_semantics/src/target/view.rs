//! Borrow the components of a target without borrowing its storage layout.

use super::{AsteriskTarget, RequestTarget, TargetUri};
use crate::field::{FieldIndexing, WithIndexing};
use crate::head::IntoPlain;
use iku_uri::{Authority, PathAndQuery, Scheme};
use nitori_hetero::sum::{Sum, inject};

/// The borrowed target forms supplied by ordinary HTTP, in the order of
/// [`RequestTarget`]. An extension contributes its own view alongside
/// this sum when its request control data is selected.
pub type HttpTargetRef<'a> = Sum![TargetUriRef<'a>, &'a Authority, AsteriskTargetRef<'a>];

impl<'a> From<&'a RequestTarget> for HttpTargetRef<'a> {
    fn from(target: &'a RequestTarget) -> Self {
        match target {
            RequestTarget::Uri(uri) => inject(TargetUriRef::from(uri)),
            RequestTarget::Authority(authority) => inject(authority),
            RequestTarget::Asterisk(asterisk) => inject(AsteriskTargetRef::from(asterisk)),
        }
    }
}

/// The scheme, optional authority, and path with query borrowed independently.
/// Each reference lives as long as the source, even after the view is dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TargetUriRef<'a> {
    /// The target scheme.
    pub scheme: &'a Scheme,
    /// The target authority, when present.
    pub authority: Option<&'a Authority>,
    /// The path together with its query.
    pub path_and_query: &'a PathAndQuery,
}

impl<'a> From<&'a TargetUri> for TargetUriRef<'a> {
    fn from(uri: &'a TargetUri) -> Self {
        Self {
            scheme: uri.scheme(),
            authority: uri.authority(),
            path_and_query: uri.path_and_query(),
        }
    }
}

/// The components of the target of OPTIONS *.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AsteriskTargetRef<'a> {
    /// The target scheme.
    pub scheme: &'a Scheme,
    /// The target authority, when present.
    pub authority: Option<&'a Authority>,
}

impl<'a> From<&'a AsteriskTarget> for AsteriskTargetRef<'a> {
    fn from(target: &'a AsteriskTarget) -> Self {
        Self {
            scheme: target.scheme(),
            authority: target.authority(),
        }
    }
}

/// The ordinary HTTP target forms with the policy of each pseudo-header.
pub type IndexedHttpTargetRef<'a> = Sum![
    IndexedTargetUriRef<'a>,
    &'a WithIndexing<Authority>,
    IndexedAsteriskTargetRef<'a>
];

/// Borrow each target URI component together with its own indexing policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IndexedTargetUriRef<'a> {
    /// The scheme and its policy.
    pub scheme: &'a WithIndexing<Scheme>,
    /// The authority and its policy, when present.
    pub authority: Option<&'a WithIndexing<Authority>>,
    /// The path and query share one policy.
    pub path_and_query: &'a WithIndexing<PathAndQuery>,
}

impl<'a> IntoPlain for IndexedTargetUriRef<'a> {
    type Plain = TargetUriRef<'a>;

    fn into_plain(self) -> Self::Plain {
        TargetUriRef {
            scheme: &self.scheme.value,
            authority: self.authority.map(|authority| &authority.value),
            path_and_query: &self.path_and_query.value,
        }
    }
}

/// Borrow the target of OPTIONS * and the policy of its fixed path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IndexedAsteriskTargetRef<'a> {
    /// The scheme and its policy.
    pub scheme: &'a WithIndexing<Scheme>,
    /// The authority and its policy, when present.
    pub authority: Option<&'a WithIndexing<Authority>>,
    /// The policy of the literal `*` in the path pseudo-header.
    pub path_indexing: &'a FieldIndexing,
}

impl<'a> IntoPlain for IndexedAsteriskTargetRef<'a> {
    type Plain = AsteriskTargetRef<'a>;

    fn into_plain(self) -> Self::Plain {
        AsteriskTargetRef {
            scheme: &self.scheme.value,
            authority: self.authority.map(|authority| &authority.value),
        }
    }
}
