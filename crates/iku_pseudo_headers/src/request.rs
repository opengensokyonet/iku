//! Interpret the fields together, after any extensions have had a chance
//! to claim a different request form.

use crate::{
    AuthorityField, MethodField, Part, Path, PathField, PseudoHeaderCollector, PseudoHeaderList,
    PseudoHeadersPart, SchemeField, StatusField, StorageFor, Uniform,
    collector::{Cell, Data},
};
use bytes::Bytes;
use core::fmt;
use iku_semantics::{
    field::{FieldIndexing, WithIndexing},
    head::RequestControlError,
    method::Method,
    status::StatusCode,
    target::EmptyPathError,
};
use iku_uri::{Authority, PathAndQuery, Scheme};
use nitori_hetero::list::Lookup;
use snafu::{OptionExt, Snafu};

/// The ordinary HTTP request pseudo-headers (RFC 9113 §8.3.1, RFC 9114 §4.3.1).
///
/// Only an actual `:authority` is stored here. The HTTP version checks
/// `Host` before supplying a fallback to the request control data.
pub enum RequestPseudoHeaders<S = Uniform<Bytes>>
where
    S: StorageFor<MethodField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>,
{
    /// A method other than CONNECT directed at a resource.
    Standard {
        /// The request method.
        method: WithIndexing<Method<Data<MethodField, S>>>,
        /// The target scheme.
        scheme: WithIndexing<Scheme<Data<SchemeField, S>>>,
        /// The authority pseudo-header, if present.
        authority: Option<WithIndexing<Authority<Data<AuthorityField, S>>>>,
        /// The absolute path with its optional query. It can be empty if the
        /// scheme is neither `http` nor `https`.
        path: WithIndexing<PathAndQuery<Data<PathField, S>>>,
    },
    /// A tunnel to a host and port.
    Connect {
        /// The policy of the fixed CONNECT method.
        method_indexing: FieldIndexing,
        /// The tunnel destination, including its explicit port.
        authority: WithIndexing<Authority<Data<AuthorityField, S>>>,
    },
    /// An OPTIONS request directed at the server as a whole.
    Asterisk {
        /// The policy of the fixed OPTIONS method.
        method_indexing: FieldIndexing,
        /// The target scheme.
        scheme: WithIndexing<Scheme<Data<SchemeField, S>>>,
        /// The authority pseudo-header, if present.
        authority: Option<WithIndexing<Authority<Data<AuthorityField, S>>>>,
        /// The policy of the literal asterisk.
        path_indexing: FieldIndexing,
    },
}

impl<S> fmt::Debug for RequestPseudoHeaders<S>
where
    S: StorageFor<MethodField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Standard {
                method,
                scheme,
                authority,
                path,
            } => f
                .debug_struct("Standard")
                .field("method", method)
                .field("scheme", scheme)
                .field("authority", authority)
                .field("path", path)
                .finish(),
            Self::Connect {
                method_indexing,
                authority,
            } => f
                .debug_struct("Connect")
                .field("method_indexing", method_indexing)
                .field("authority", authority)
                .finish(),
            Self::Asterisk {
                method_indexing,
                scheme,
                authority,
                path_indexing,
            } => f
                .debug_struct("Asterisk")
                .field("method_indexing", method_indexing)
                .field("scheme", scheme)
                .field("authority", authority)
                .field("path_indexing", path_indexing)
                .finish(),
        }
    }
}

impl<S> PartialEq for RequestPseudoHeaders<S>
where
    S: StorageFor<MethodField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>,
{
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Standard {
                    method,
                    scheme,
                    authority,
                    path,
                },
                Self::Standard {
                    method: other_method,
                    scheme: other_scheme,
                    authority: other_authority,
                    path: other_path,
                },
            ) => {
                method == other_method
                    && scheme == other_scheme
                    && authority == other_authority
                    && path == other_path
            }
            (
                Self::Connect {
                    method_indexing,
                    authority,
                },
                Self::Connect {
                    method_indexing: other_method_indexing,
                    authority: other_authority,
                },
            ) => method_indexing == other_method_indexing && authority == other_authority,
            (
                Self::Asterisk {
                    method_indexing,
                    scheme,
                    authority,
                    path_indexing,
                },
                Self::Asterisk {
                    method_indexing: other_method_indexing,
                    scheme: other_scheme,
                    authority: other_authority,
                    path_indexing: other_path_indexing,
                },
            ) => {
                method_indexing == other_method_indexing
                    && scheme == other_scheme
                    && authority == other_authority
                    && path_indexing == other_path_indexing
            }
            _ => false,
        }
    }
}

impl<S> Eq for RequestPseudoHeaders<S> where
    S: StorageFor<MethodField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>
{
}

/// A combination of individually valid pseudo-headers is not an HTTP request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
pub enum RequestPseudoHeadersError {
    /// Every request needs a method.
    #[snafu(display("the request lacks :method"))]
    MissingMethod,
    /// An ordinary CONNECT omits the scheme.
    #[snafu(display("a CONNECT tunnel request contains :scheme"))]
    ConnectWithScheme,
    /// An ordinary CONNECT omits the path.
    #[snafu(display("a CONNECT tunnel request contains :path"))]
    ConnectWithPath,
    /// The destination of an ordinary CONNECT must be explicit.
    #[snafu(display("a CONNECT tunnel request lacks :authority"))]
    ConnectWithoutAuthority,
    /// A URI or asterisk target needs a scheme.
    #[snafu(display("the request lacks :scheme"))]
    MissingScheme,
    /// A URI or asterisk target needs a path.
    #[snafu(display("the request lacks :path"))]
    MissingPath,
    /// `:path` is empty, which the `http` and `https` schemes do not allow.
    #[snafu(display("the request has an empty :path"))]
    EmptyPath {
        /// The rule of the target.
        source: EmptyPathError,
    },
    /// The target and method do not meet the HTTP semantics requirements.
    #[snafu(display("the request method and target are inconsistent"))]
    InconsistentRequest {
        /// The rule that failed.
        source: RequestControlError,
    },
}

/// A response has no status pseudo-header.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("the response lacks :status"))]
pub struct MissingStatusError;

impl Part {
    /// Interprets a section containing only the base HTTP pseudo-headers.
    ///
    /// # Errors
    ///
    /// Returns the missing field or violated request rule.
    pub fn request<S>(
        mut fields: PseudoHeaderCollector<<Self as PseudoHeadersPart>::Fields, S>,
    ) -> Result<RequestPseudoHeaders<S>, RequestPseudoHeadersError>
    where
        S: StorageFor<MethodField>
            + StorageFor<SchemeField>
            + StorageFor<AuthorityField>
            + StorageFor<PathField>
            + StorageFor<StatusField>,
    {
        RequestPseudoHeaders::from_fields(
            fields.take::<MethodField, _>(),
            fields.take::<SchemeField, _>(),
            fields.take::<AuthorityField, _>(),
            fields.take::<PathField, _>(),
        )
    }

    /// Takes the response status and its policy, including in selections
    /// where additional request fields are available.
    ///
    /// # Errors
    ///
    /// Returns [`MissingStatusError`] if no status was collected.
    pub fn response<F, S, I>(
        mut fields: PseudoHeaderCollector<F, S>,
    ) -> Result<WithIndexing<StatusCode>, MissingStatusError>
    where
        S: StorageFor<StatusField>,
        F: PseudoHeaderList<S, Slots: Lookup<Cell<StatusField, S>, I>>,
    {
        fields.take::<StatusField, _>().context(MissingStatusSnafu)
    }
}

impl<S> RequestPseudoHeaders<S>
where
    S: StorageFor<MethodField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>,
{
    /// Interprets the base fields once no extension has claimed the request.
    ///
    /// # Errors
    ///
    /// Returns the missing field or violated request rule. A CONNECT
    /// without a protocol requires an explicit host and port even if a
    /// `Host` field is present.
    pub fn from_fields(
        method: Option<WithIndexing<Method<Data<MethodField, S>>>>,
        scheme: Option<WithIndexing<Scheme<Data<SchemeField, S>>>>,
        authority: Option<WithIndexing<Authority<Data<AuthorityField, S>>>>,
        path: Option<WithIndexing<Path<Data<PathField, S>>>>,
    ) -> Result<Self, RequestPseudoHeadersError> {
        let method = method.context(MissingMethodSnafu)?;
        if method.value == Method::CONNECT {
            if scheme.is_some() {
                return ConnectWithSchemeSnafu.fail();
            }
            if path.is_some() {
                return ConnectWithPathSnafu.fail();
            }
            let authority = authority.context(ConnectWithoutAuthoritySnafu)?;
            if authority.value.port().is_none() {
                return Err(RequestPseudoHeadersError::InconsistentRequest {
                    source: RequestControlError::ConnectWithoutPort,
                });
            }
            return Ok(Self::Connect {
                method_indexing: method.indexing,
                authority,
            });
        }
        let scheme = scheme.context(MissingSchemeSnafu)?;
        let WithIndexing { value, indexing } = path.context(MissingPathSnafu)?;
        match value {
            Path::Asterisk if method.value == Method::OPTIONS => Ok(Self::Asterisk {
                method_indexing: method.indexing,
                scheme,
                authority,
                path_indexing: indexing,
            }),
            Path::Asterisk => Err(RequestPseudoHeadersError::InconsistentRequest {
                source: RequestControlError::AsteriskWithoutOptions,
            }),
            Path::PathAndQuery(value) if value.is_empty() && scheme.value.is_http_or_https() => {
                Err(RequestPseudoHeadersError::EmptyPath {
                    source: EmptyPathError,
                })
            }
            Path::PathAndQuery(value) => Ok(Self::Standard {
                method,
                scheme,
                authority,
                path: WithIndexing { value, indexing },
            }),
        }
    }
}
