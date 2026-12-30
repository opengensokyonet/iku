//! Decide between a tunnel and extended CONNECT only after collection.

use crate::{Part, ProtocolField};
use bytes::Bytes;
use core::fmt;
use iku_pseudo_headers::{
    AuthorityField, MethodField, Part as Http, Path, PathField, PseudoHeaderCollector,
    PseudoHeadersPart, RequestPseudoHeaders, RequestPseudoHeadersError, SchemeField, StatusField,
    StorageFor, Uniform,
};
use iku_semantics::{
    field::{FieldIndexing, WithIndexing},
    head::RequestControlError,
    method::Method,
    target::EmptyPathError,
    token::Token,
};
use iku_uri::{Authority, PathAndQuery, Scheme};
use nitori_hetero::{
    list::Concat,
    sum::{Sum, Sum2},
};
use snafu::Snafu;

type Fields =
    <<Http as PseudoHeadersPart>::Fields as Concat<<Part as PseudoHeadersPart>::Fields>>::Output;
type Data<F, S> = <S as StorageFor<F>>::Data;

/// The request form selected by a `:protocol` field (RFC 8441 §4).
///
/// Authority follows the URI rules. An absent `:authority` is preserved
/// until the HTTP version has checked the ordinary fields.
pub struct ExtendedConnect<S = Uniform<Bytes>>
where
    S: StorageFor<ProtocolField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>,
{
    /// The policy for the fixed CONNECT method.
    pub method_indexing: FieldIndexing,
    /// The case-sensitive protocol token for the tunnel.
    pub protocol: WithIndexing<Token<Data<ProtocolField, S>>>,
    /// The scheme of the target URI.
    pub scheme: WithIndexing<Scheme<Data<SchemeField, S>>>,
    /// The authority pseudo-header, if present.
    pub authority: Option<WithIndexing<Authority<Data<AuthorityField, S>>>>,
    /// The path and query of the target URI. They can be empty if the scheme is
    /// neither `http` nor `https`.
    pub path: WithIndexing<PathAndQuery<Data<PathField, S>>>,
}

impl<S> fmt::Debug for ExtendedConnect<S>
where
    S: StorageFor<ProtocolField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExtendedConnect")
            .field("method_indexing", &self.method_indexing)
            .field("protocol", &self.protocol)
            .field("scheme", &self.scheme)
            .field("authority", &self.authority)
            .field("path", &self.path)
            .finish()
    }
}

impl<S> PartialEq for ExtendedConnect<S>
where
    S: StorageFor<ProtocolField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>,
{
    fn eq(&self, other: &Self) -> bool {
        self.method_indexing == other.method_indexing
            && self.protocol == other.protocol
            && self.scheme == other.scheme
            && self.authority == other.authority
            && self.path == other.path
    }
}

impl<S> Eq for ExtendedConnect<S> where
    S: StorageFor<ProtocolField>
        + StorageFor<SchemeField>
        + StorageFor<AuthorityField>
        + StorageFor<PathField>
{
}

/// The collected fields do not form a request in this protocol selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
pub enum RequestError {
    /// The base HTTP rules rejected the request.
    #[snafu(transparent)]
    Http {
        /// The common rule that failed.
        source: RequestPseudoHeadersError,
    },
    /// Only CONNECT can select a protocol.
    #[snafu(display("a request with :protocol must use CONNECT"))]
    ProtocolWithoutConnect,
}

impl Part {
    /// Interprets the complete HTTP and extended CONNECT field collection.
    ///
    /// Without `:protocol`, the base HTTP part decides the request form.
    /// Enabling the extension on a particular connection is a separate
    /// check performed by the HTTP version.
    ///
    /// # Errors
    ///
    /// Returns [`RequestError`] for missing or inconsistent fields.
    pub fn request<S>(
        mut fields: PseudoHeaderCollector<Fields, S>,
    ) -> Result<Sum![RequestPseudoHeaders<S>, ExtendedConnect<S>], RequestError>
    where
        S: StorageFor<MethodField>
            + StorageFor<SchemeField>
            + StorageFor<AuthorityField>
            + StorageFor<PathField>
            + StorageFor<StatusField>
            + StorageFor<ProtocolField>,
    {
        let method = fields.take::<MethodField, _>();
        let scheme = fields.take::<SchemeField, _>();
        let authority = fields.take::<AuthorityField, _>();
        let path = fields.take::<PathField, _>();
        let Some(protocol) = fields.take::<ProtocolField, _>() else {
            let request = RequestPseudoHeaders::from_fields(method, scheme, authority, path)?;
            return Ok(Sum2::V0(request));
        };
        let method = method.ok_or(RequestPseudoHeadersError::MissingMethod)?;
        if method.value != Method::CONNECT {
            return ProtocolWithoutConnectSnafu.fail();
        }
        let scheme = scheme.ok_or(RequestPseudoHeadersError::MissingScheme)?;
        let WithIndexing { value, indexing } =
            path.ok_or(RequestPseudoHeadersError::MissingPath)?;
        let Path::PathAndQuery(value) = value else {
            return Err(RequestPseudoHeadersError::InconsistentRequest {
                source: RequestControlError::AsteriskWithoutOptions,
            }
            .into());
        };
        if value.is_empty() && scheme.value.is_http_or_https() {
            return Err(RequestPseudoHeadersError::EmptyPath {
                source: EmptyPathError,
            }
            .into());
        }
        Ok(Sum2::V1(ExtendedConnect {
            method_indexing: method.indexing,
            protocol,
            scheme,
            authority,
            path: WithIndexing { value, indexing },
        }))
    }
}
