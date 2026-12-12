//! Conversions between the extended CONNECT pseudo-headers and control data.

use crate::{ExtendedConnect, ProtocolField};
use bytes::Bytes;
use iku_pseudo_headers::{AuthorityField, PathField, SchemeField, StorageFor};
use iku_semantics::{
    field::WithIndexing,
    head::RequestControl,
    target::{IndexedTargetUri, MissingAuthorityError},
};
use iku_semantics_extended_connect::{IndexedExtendedConnect, IndexedExtendedConnectRequests};
use iku_uri::Authority;

impl<S> ExtendedConnect<S>
where
    S: StorageFor<ProtocolField, Data = Bytes>
        + StorageFor<SchemeField, Data = Bytes>
        + StorageFor<AuthorityField, Data = Bytes>
        + StorageFor<PathField, Data = Bytes>,
{
    /// Builds the extended CONNECT control data. An explicit `:authority`
    /// keeps its own policy. If absent, the HTTP version can supply the
    /// authority and policy of a checked `Host` line.
    ///
    /// # Errors
    ///
    /// Returns [`MissingAuthorityError`] when the target URI requires an
    /// authority and neither source provides one.
    pub fn into_control(
        self,
        host: Option<WithIndexing<Authority>>,
    ) -> Result<IndexedExtendedConnect, MissingAuthorityError> {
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

impl From<&IndexedExtendedConnect> for ExtendedConnect {
    fn from(control: &IndexedExtendedConnect) -> Self {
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
