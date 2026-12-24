//! Conversions between the extended CONNECT pseudo-headers and control data.

use crate::{ExtendedConnect, ProtocolField};
use iku_pseudo_headers::{AuthorityField, MethodField, PathField, SchemeField, StorageFor};
use iku_semantics::{
    field::WithIndexing,
    head::RequestControl,
    target::{IndexedTargetUri, TargetUriError},
};
use iku_semantics_extended_connect::{IndexedExtendedConnect, IndexedExtendedConnectRequests};
use iku_uri::Authority;

type Data<F, S> = <S as StorageFor<F>>::Data;
type Control<S> = IndexedExtendedConnect<
    Data<MethodField, S>,
    Data<SchemeField, S>,
    Data<AuthorityField, S>,
    Data<PathField, S>,
    Data<ProtocolField, S>,
>;

impl<S> ExtendedConnect<S>
where
    S: StorageFor<MethodField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>
        + StorageFor<ProtocolField>,
{
    /// Builds the extended CONNECT control data. An explicit `:authority`
    /// keeps its own policy. If absent, the HTTP version can supply the
    /// authority and policy of a checked `Host` line.
    ///
    /// # Errors
    ///
    /// Returns [`TargetUriError`] when the target URI requires an authority and
    /// neither source provides one, requires a path and it is empty, or has no
    /// authority with a path starting with `//`.
    pub fn into_control(
        self,
        host: Option<WithIndexing<Authority<Data<AuthorityField, S>>>>,
    ) -> Result<Control<S>, TargetUriError> {
        let target = IndexedTargetUri::new(self.scheme, self.authority.or(host), self.path)?;
        Ok(
            IndexedExtendedConnect::extended_connect_with_indexing_policy(
                self.method_indexing,
                self.protocol,
                target,
            ),
        )
    }
}

impl<S> From<&Control<S>> for ExtendedConnect<S>
where
    S: StorageFor<MethodField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>
        + StorageFor<ProtocolField>,
    Data<SchemeField, S>: Clone,
    Data<AuthorityField, S>: Clone,
    Data<PathField, S>: Clone,
    Data<ProtocolField, S>: Clone,
{
    fn from(control: &Control<S>) -> Self {
        let target = control.target();
        Self {
            method_indexing: control.method_indexing,
            protocol: control.protocol.clone(),
            scheme: target.scheme.clone(),
            authority: target.authority.cloned(),
            path: target.path_and_query.clone(),
        }
    }
}
