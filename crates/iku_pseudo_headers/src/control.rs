//! Convert request pseudo-headers and indexed HTTP control data.

use crate::{
    AuthorityField, MethodField, PathField, RequestPseudoHeaders, SchemeField, StorageFor,
};
use bytes::Bytes;
use iku_semantics::{
    field::WithIndexing,
    head::{
        IndexedAsterisk, IndexedAsteriskRequests, IndexedConnect, IndexedConnectRequests,
        IndexedHttpRequestControl, IndexedRequestControl, IndexedStandard, IndexedStandardRequests,
        RequestControl, RequestControlError,
    },
    target::{IndexedAsteriskTarget, IndexedTargetUri, MissingAuthorityError},
};
use iku_uri::Authority;
use nitori_hetero::sum::Sum3;
use snafu::{ResultExt, Snafu};

impl<S> RequestPseudoHeaders<S>
where
    S: StorageFor<MethodField, Data = Bytes>
        + StorageFor<SchemeField, Data = Bytes>
        + StorageFor<AuthorityField, Data = Bytes>
        + StorageFor<PathField, Data = Bytes>,
{
    /// Converts the request pseudo-headers into indexed HTTP control data.
    ///
    /// `host` is the authority and indexing policy of a Host field already
    /// checked by the HTTP version. A standard or asterisk request uses it
    /// only when `:authority` is absent. A CONNECT takes its authority from
    /// `:authority`.
    ///
    /// # Errors
    ///
    /// Returns the target or request control error if the request violates
    /// a semantic constraint.
    pub fn into_control(
        self,
        host: Option<WithIndexing<Authority>>,
    ) -> Result<IndexedHttpRequestControl, IntoRequestControlError> {
        match self {
            Self::Standard {
                method,
                scheme,
                authority,
                path,
            } => {
                let target = IndexedTargetUri::new(scheme, authority.or(host), path)
                    .context(MissingAuthoritySnafu)?;
                IndexedHttpRequestControl::standard_with_indexing_policy(method, target)
                    .context(InvalidRequestControlSnafu)
            }
            Self::Asterisk {
                method_indexing,
                scheme,
                authority,
                path_indexing,
            } => {
                let target = IndexedAsteriskTarget::new(scheme, authority.or(host), path_indexing)
                    .context(MissingAuthoritySnafu)?;
                Ok(IndexedHttpRequestControl::asterisk_with_indexing_policy(
                    method_indexing,
                    target,
                ))
            }
            Self::Connect {
                method_indexing,
                authority,
            } => {
                IndexedHttpRequestControl::connect_with_indexing_policy(method_indexing, authority)
                    .context(InvalidRequestControlSnafu)
            }
        }
    }
}

impl From<&IndexedStandard> for RequestPseudoHeaders {
    fn from(control: &IndexedStandard) -> Self {
        let target = control.target();
        Self::Standard {
            method: WithIndexing {
                value: control.method().clone(),
                indexing: *control.indexing_ref().method,
            },
            scheme: target.scheme.clone(),
            authority: target.authority.cloned(),
            path: target.path_and_query.clone(),
        }
    }
}

impl From<&IndexedAsterisk> for RequestPseudoHeaders {
    fn from(control: &IndexedAsterisk) -> Self {
        let target = control.target();
        Self::Asterisk {
            method_indexing: *control.indexing_ref().method,
            scheme: target.scheme.clone(),
            authority: target.authority.cloned(),
            path_indexing: *target.path_indexing,
        }
    }
}

impl From<&IndexedConnect> for RequestPseudoHeaders {
    fn from(control: &IndexedConnect) -> Self {
        Self::Connect {
            method_indexing: *control.indexing_ref().method,
            authority: control.target().clone(),
        }
    }
}

impl From<&IndexedHttpRequestControl> for RequestPseudoHeaders {
    fn from(control: &IndexedHttpRequestControl) -> Self {
        match control {
            Sum3::V0(standard) => Self::from(standard),
            Sum3::V1(connect) => Self::from(connect),
            Sum3::V2(asterisk) => Self::from(asterisk),
            Sum3::Next(rest) => match *rest {},
        }
    }
}

/// Request pseudo-headers cannot form HTTP control data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
pub enum IntoRequestControlError {
    /// Constructing an HTTP or HTTPS target requires an authority.
    #[snafu(display("cannot construct the request target"))]
    MissingAuthority {
        /// The authority required by the target is absent.
        source: MissingAuthorityError,
    },
    /// The method and the target do not agree.
    #[snafu(display("cannot construct request control data"))]
    InvalidRequestControl {
        /// The violated rule for the request form.
        source: RequestControlError,
    },
}
