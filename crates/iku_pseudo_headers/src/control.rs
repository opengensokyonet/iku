//! Convert request pseudo-headers and indexed HTTP control data.

use crate::{
    AuthorityField, MethodField, PathField, RequestPseudoHeaders, SchemeField, StorageFor,
    collector::Data,
};
use iku_semantics::{
    field::WithIndexing,
    head::{
        IndexedAsterisk, IndexedAsteriskRequests, IndexedConnect, IndexedConnectRequests,
        IndexedHttpRequestControl, IndexedRequestControl, IndexedStandard, IndexedStandardRequests,
        RequestControl, RequestControlError,
    },
    target::{
        DoubleSlashPathError, EmptyPathError, IndexedAsteriskTarget, IndexedTargetUri,
        MissingAuthorityError, TargetUriError,
    },
};
use iku_uri::Authority;
use nitori_hetero::sum::Sum3;
use snafu::{ResultExt, Snafu};

type Control<S> = IndexedHttpRequestControl<
    Data<MethodField, S>,
    Data<SchemeField, S>,
    Data<AuthorityField, S>,
    Data<PathField, S>,
>;
type Standard<S> = IndexedStandard<
    Data<MethodField, S>,
    Data<SchemeField, S>,
    Data<AuthorityField, S>,
    Data<PathField, S>,
>;
type Asterisk<S> =
    IndexedAsterisk<Data<MethodField, S>, Data<SchemeField, S>, Data<AuthorityField, S>>;
type Connect<S> = IndexedConnect<Data<MethodField, S>, Data<AuthorityField, S>>;

impl<S> RequestPseudoHeaders<S>
where
    S: StorageFor<MethodField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>,
{
    /// Converts the request pseudo-headers into indexed HTTP control data.
    ///
    /// `host` is the authority and indexing policy of a Host field already
    /// checked by the HTTP version. A standard or asterisk request uses it
    /// only when `:authority` is absent. A CONNECT takes its authority from
    /// `:authority`. Both sources use the selected authority storage. The
    /// conversion moves each component without changing its byte storage.
    ///
    /// # Errors
    ///
    /// Returns the target or request control error if the request violates
    /// a semantic constraint.
    pub fn into_control(
        self,
        host: Option<WithIndexing<Authority<Data<AuthorityField, S>>>>,
    ) -> Result<Control<S>, IntoRequestControlError> {
        match self {
            Self::Standard {
                method,
                scheme,
                authority,
                path,
            } => {
                let target = IndexedTargetUri::new(scheme, authority.or(host), path)?;
                Control::<S>::standard_with_indexing_policy(method, target)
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
                Ok(Control::<S>::asterisk_with_indexing_policy(
                    method_indexing,
                    target,
                ))
            }
            Self::Connect {
                method_indexing,
                authority,
            } => Control::<S>::connect_with_indexing_policy(method_indexing, authority)
                .context(InvalidRequestControlSnafu),
        }
    }
}

impl<S> From<&Standard<S>> for RequestPseudoHeaders<S>
where
    S: StorageFor<MethodField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>,
    Data<MethodField, S>: Clone,
    Data<SchemeField, S>: Clone,
    Data<AuthorityField, S>: Clone,
    Data<PathField, S>: Clone,
{
    fn from(control: &Standard<S>) -> Self {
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

impl<S> From<&Asterisk<S>> for RequestPseudoHeaders<S>
where
    S: StorageFor<MethodField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>,
    Data<SchemeField, S>: Clone,
    Data<AuthorityField, S>: Clone,
{
    fn from(control: &Asterisk<S>) -> Self {
        let target = control.target();
        Self::Asterisk {
            method_indexing: *control.indexing_ref().method,
            scheme: target.scheme.clone(),
            authority: target.authority.cloned(),
            path_indexing: *target.path_indexing,
        }
    }
}

impl<S> From<&Connect<S>> for RequestPseudoHeaders<S>
where
    S: StorageFor<MethodField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>,
    Data<AuthorityField, S>: Clone,
{
    fn from(control: &Connect<S>) -> Self {
        Self::Connect {
            method_indexing: *control.indexing_ref().method,
            authority: control.target().clone(),
        }
    }
}

impl<S> From<&Control<S>> for RequestPseudoHeaders<S>
where
    S: StorageFor<MethodField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>,
    Data<MethodField, S>: Clone,
    Data<SchemeField, S>: Clone,
    Data<AuthorityField, S>: Clone,
    Data<PathField, S>: Clone,
{
    fn from(control: &Control<S>) -> Self {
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
    /// The path of an HTTP or HTTPS target is empty.
    #[snafu(display("cannot construct the request target"))]
    EmptyPath {
        /// The path of the target is empty.
        source: EmptyPathError,
    },
    /// A target without an authority has a path starting with `//`.
    #[snafu(display("cannot construct the request target"))]
    DoubleSlashPath {
        /// The path starts with two slashes without an authority.
        source: DoubleSlashPathError,
    },
    /// The method and the target do not agree.
    #[snafu(display("cannot construct request control data"))]
    InvalidRequestControl {
        /// The violated rule for the request form.
        source: RequestControlError,
    },
}

impl From<TargetUriError> for IntoRequestControlError {
    fn from(error: TargetUriError) -> Self {
        match error {
            TargetUriError::MissingAuthority { source } => Self::MissingAuthority { source },
            TargetUriError::EmptyPath { source } => Self::EmptyPath { source },
            TargetUriError::DoubleSlashPath { source } => Self::DoubleSlashPath { source },
        }
    }
}
