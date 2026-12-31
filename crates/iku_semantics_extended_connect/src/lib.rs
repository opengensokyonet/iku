//! Extended CONNECT request control data ([RFC 8441 §4], [RFC 9220]).
//!
//! **Early preview (`0.1.0-alpha.1`):** Experimental API that may change
//! before stability. Also re-exported as `iku::semantics_extended_connect`
//! from the [`iku`](https://docs.rs/iku) umbrella crate when
//! `extended-connect` or `semantics-extended-connect` is enabled.
//!
//! This crate adds the Extended CONNECT request form to the selected HTTP
//! semantics without contributing a response form. The HTTP version layer
//! checks whether the peer negotiated support.
//!
//! # Key items
//!
//! - [`ExtendedConnect`] and [`IndexedExtendedConnect`]: plain and
//!   indexing-policy-aware request control data with fixed `CONNECT` method,
//!   a case-sensitive [`Token`] protocol, and a target URI.
//! - [`ExtendedConnectIndexing`]: per-component indexing policies.
//! - [`ExtendedConnectRequests`] and [`IndexedExtendedConnectRequests`]:
//!   constructor traits for standalone or heterogeneous-sum request types.
//!
//! A selection of HTTP request forms with Extended CONNECT is
//! `Sum![Standard, Connect, Asterisk, ExtendedConnect]` for plain requests,
//! and `Sum![IndexedStandard, IndexedConnect, IndexedAsterisk,
//! IndexedExtendedConnect]` for requests with compression policies, with the
//! first three forms from [`iku_semantics::head`].
//!
//! The `:protocol` value is a single case-sensitive [`Token`]. To reuse an
//! Upgrade [`Protocol`](iku_semantics::protocol::Protocol), call
//! `Token::try_from(protocol)`; this fails if the protocol carries a version.
//!
//! This crate builds in `no_std` environments with `alloc` and forbids
//! `unsafe` code.
//!
//! [RFC 8441 §4]: https://www.rfc-editor.org/rfc/rfc8441.html#section-4
//! [RFC 9220]: https://www.rfc-editor.org/rfc/rfc9220.html
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use bytes::Bytes;
use core::{
    borrow::Borrow,
    fmt,
    hash::{Hash, Hasher},
    marker::PhantomData,
};
use iku_semantics::{
    field::{FieldIndexing, WithIndexing},
    head::{IndexedRequestControl, IntoOwnedIndexing, IntoPlain, RequestControl},
    method::Method,
    target::{IndexedTargetUri, IndexedTargetUriRef, TargetUri, TargetUriRef},
    token::Token,
};
use nitori_bytes::AsBuf;
use nitori_hetero::sum::Alternative;

/// An extended CONNECT always has a protocol and a target URI. Its method
/// is fixed, so a different method cannot accompany the protocol.
pub struct ExtendedConnect<
    M: AsBuf = Bytes,
    S: AsBuf = Bytes,
    A: AsBuf = Bytes,
    P: AsBuf = Bytes,
    R: AsBuf = Bytes,
> {
    /// The case-sensitive protocol token for the tunnel.
    pub protocol: Token<R>,
    /// The target URI, including the path and query.
    pub target: TargetUri<S, A, P>,
    method_data: PhantomData<fn() -> M>,
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf> RequestControl
    for ExtendedConnect<M, S, A, P, R>
{
    type MethodData = M;
    type Target<'a>
        = TargetUriRef<'a, S, A, P>
    where
        Self: 'a;

    fn method(&self) -> &Method<Self::MethodData> {
        Method::<M>::connect()
    }

    fn target(&self) -> Self::Target<'_> {
        TargetUriRef::from(&self.target)
    }
}

impl<M: AsBuf, S: AsBuf + Clone, A: AsBuf + Clone, P: AsBuf + Clone, R: AsBuf + Clone> Clone
    for ExtendedConnect<M, S, A, P, R>
{
    fn clone(&self) -> Self {
        Self {
            protocol: self.protocol.clone(),
            target: self.target.clone(),
            method_data: PhantomData,
        }
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf> fmt::Debug
    for ExtendedConnect<M, S, A, P, R>
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExtendedConnect")
            .field("protocol", &self.protocol)
            .field("target", &self.target)
            .finish()
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf> PartialEq
    for ExtendedConnect<M, S, A, P, R>
{
    fn eq(&self, other: &Self) -> bool {
        self.protocol == other.protocol && self.target == other.target
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf> Eq for ExtendedConnect<M, S, A, P, R> {}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf> Hash for ExtendedConnect<M, S, A, P, R> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.protocol.hash(state);
        self.target.hash(state);
    }
}

/// An extended CONNECT with indexing policies for its control data.
pub struct IndexedExtendedConnect<
    M: AsBuf = Bytes,
    S: AsBuf = Bytes,
    A: AsBuf = Bytes,
    P: AsBuf = Bytes,
    R: AsBuf = Bytes,
> {
    /// The policy of the fixed CONNECT method.
    pub method_indexing: FieldIndexing,
    /// The case-sensitive protocol token and its policy.
    pub protocol: WithIndexing<Token<R>>,
    /// The target URI with a policy for each component.
    pub target: IndexedTargetUri<S, A, P>,
    method_data: PhantomData<fn() -> M>,
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf> RequestControl
    for IndexedExtendedConnect<M, S, A, P, R>
{
    type MethodData = M;
    type Target<'a>
        = IndexedTargetUriRef<'a, S, A, P>
    where
        Self: 'a;

    fn method(&self) -> &Method<Self::MethodData> {
        Method::<M>::connect()
    }

    fn target(&self) -> Self::Target<'_> {
        (&self.target).into()
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf> IntoPlain
    for IndexedExtendedConnect<M, S, A, P, R>
{
    type Plain = ExtendedConnect<M, S, A, P, R>;

    fn into_plain(self) -> Self::Plain {
        ExtendedConnect {
            protocol: self.protocol.into_plain(),
            target: self.target.into_plain(),
            method_data: PhantomData,
        }
    }
}

impl<M: AsBuf, S: AsBuf + Clone, A: AsBuf + Clone, P: AsBuf + Clone, R: AsBuf + Clone> Clone
    for IndexedExtendedConnect<M, S, A, P, R>
{
    fn clone(&self) -> Self {
        Self {
            method_indexing: self.method_indexing,
            protocol: self.protocol.clone(),
            target: self.target.clone(),
            method_data: PhantomData,
        }
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf> fmt::Debug
    for IndexedExtendedConnect<M, S, A, P, R>
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IndexedExtendedConnect")
            .field("method_indexing", &self.method_indexing)
            .field("protocol", &self.protocol)
            .field("target", &self.target)
            .finish()
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf> PartialEq
    for IndexedExtendedConnect<M, S, A, P, R>
{
    fn eq(&self, other: &Self) -> bool {
        self.method_indexing == other.method_indexing
            && self.protocol == other.protocol
            && self.target == other.target
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf> Eq
    for IndexedExtendedConnect<M, S, A, P, R>
{
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf> Hash
    for IndexedExtendedConnect<M, S, A, P, R>
{
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.method_indexing.hash(state);
        self.protocol.hash(state);
        self.target.hash(state);
    }
}

/// The indexing policies of an extended CONNECT request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExtendedConnectIndexing<P = FieldIndexing> {
    /// The fixed CONNECT method's policy.
    pub method: P,
    /// The protocol policy.
    pub protocol: P,
    /// The target scheme policy.
    pub scheme: P,
    /// The target authority policy, when the authority is present.
    pub authority: Option<P>,
    /// The target path and query policy.
    pub path_and_query: P,
}

impl<P: Borrow<FieldIndexing>> IntoOwnedIndexing for ExtendedConnectIndexing<P> {
    type Owned = ExtendedConnectIndexing;

    fn into_owned(self) -> Self::Owned {
        ExtendedConnectIndexing {
            method: *self.method.borrow(),
            protocol: *self.protocol.borrow(),
            scheme: *self.scheme.borrow(),
            authority: self.authority.map(|mark| *mark.borrow()),
            path_and_query: *self.path_and_query.borrow(),
        }
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf> IndexedRequestControl
    for IndexedExtendedConnect<M, S, A, P, R>
{
    type Indexing = ExtendedConnectIndexing;
    type IndexingRef<'a>
        = ExtendedConnectIndexing<&'a FieldIndexing>
    where
        Self: 'a;
    type IndexingMut<'a>
        = ExtendedConnectIndexing<&'a mut FieldIndexing>
    where
        Self: 'a;

    fn indexing_ref(&self) -> Self::IndexingRef<'_> {
        let target = self.target();
        ExtendedConnectIndexing {
            method: &self.method_indexing,
            protocol: &self.protocol.indexing,
            scheme: &target.scheme.indexing,
            authority: target.authority.map(|authority| &authority.indexing),
            path_and_query: &target.path_and_query.indexing,
        }
    }

    fn indexing_mut(&mut self) -> Self::IndexingMut<'_> {
        let target = self.target.indexing_mut();
        ExtendedConnectIndexing {
            method: &mut self.method_indexing,
            protocol: &mut self.protocol.indexing,
            scheme: target.scheme,
            authority: target.authority,
            path_and_query: target.path_and_query,
        }
    }
}

/// Constructs extended CONNECT requests in a type that includes this form.
/// In a sum, `I` selects the extended CONNECT alternative.
///
/// A combination containing only ordinary HTTP cannot construct it.
///
/// ```compile_fail,E0599
/// use iku_semantics::{head::HttpRequestControl, target::TargetUri, token::Token};
/// use iku_semantics_extended_connect::ExtendedConnectRequests;
/// type Http = HttpRequestControl;
/// fn request(protocol: Token, target: TargetUri) -> Http {
///     Http::extended_connect(protocol, target)
/// }
/// ```
///
/// An authority or an asterisk alone cannot serve as the target.
///
/// ```compile_fail,E0308
/// use iku_semantics::{target::RequestTarget, token::Token};
/// use iku_semantics_extended_connect::{ExtendedConnect, ExtendedConnectRequests};
/// fn request(protocol: Token, target: RequestTarget) -> ExtendedConnect {
///     ExtendedConnect::extended_connect(protocol, target)
/// }
/// ```
pub trait ExtendedConnectRequests<
    I = (),
    M: AsBuf = Bytes,
    S: AsBuf = Bytes,
    A: AsBuf = Bytes,
    P: AsBuf = Bytes,
    R: AsBuf = Bytes,
>: Sized
{
    /// Constructs the request for `protocol` at `target`. A control type
    /// with indexing policies uses Allow for every part of the control data.
    fn extended_connect(protocol: Token<R>, target: TargetUri<S, A, P>) -> Self;
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf> ExtendedConnectRequests<(), M, S, A, P, R>
    for ExtendedConnect<M, S, A, P, R>
{
    fn extended_connect(protocol: Token<R>, target: TargetUri<S, A, P>) -> Self {
        Self {
            protocol,
            target,
            method_data: PhantomData,
        }
    }
}

/// Constructs extended CONNECT requests with explicit indexing policies.
/// In a sum, `I` selects the extended CONNECT alternative.
pub trait IndexedExtendedConnectRequests<
    I = (),
    M: AsBuf = Bytes,
    S: AsBuf = Bytes,
    A: AsBuf = Bytes,
    P: AsBuf = Bytes,
    R: AsBuf = Bytes,
>: ExtendedConnectRequests<I, M, S, A, P, R>
{
    /// Constructs the request for `protocol` at `target` with the supplied policies.
    fn extended_connect_with_indexing_policy(
        method: FieldIndexing,
        protocol: WithIndexing<Token<R>>,
        target: IndexedTargetUri<S, A, P>,
    ) -> Self;
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf> ExtendedConnectRequests<(), M, S, A, P, R>
    for IndexedExtendedConnect<M, S, A, P, R>
{
    fn extended_connect(protocol: Token<R>, target: TargetUri<S, A, P>) -> Self {
        Self::extended_connect_with_indexing_policy(
            FieldIndexing::Allow,
            WithIndexing {
                value: protocol,
                indexing: FieldIndexing::Allow,
            },
            target.into(),
        )
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf>
    IndexedExtendedConnectRequests<(), M, S, A, P, R> for IndexedExtendedConnect<M, S, A, P, R>
{
    fn extended_connect_with_indexing_policy(
        method: FieldIndexing,
        protocol: WithIndexing<Token<R>>,
        target: IndexedTargetUri<S, A, P>,
    ) -> Self {
        Self {
            method_indexing: method,
            protocol,
            target,
            method_data: PhantomData,
        }
    }
}

impl<I, M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf, T>
    ExtendedConnectRequests<(ExtendedConnect<M, S, A, P, R>, I), M, S, A, P, R> for T
where
    T: Alternative<ExtendedConnect<M, S, A, P, R>, I>,
{
    fn extended_connect(protocol: Token<R>, target: TargetUri<S, A, P>) -> Self {
        Self::inject(ExtendedConnect::extended_connect(protocol, target))
    }
}

impl<I, M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf, T>
    ExtendedConnectRequests<(IndexedExtendedConnect<M, S, A, P, R>, I), M, S, A, P, R> for T
where
    T: Alternative<IndexedExtendedConnect<M, S, A, P, R>, I>,
{
    fn extended_connect(protocol: Token<R>, target: TargetUri<S, A, P>) -> Self {
        Self::inject(IndexedExtendedConnect::extended_connect(protocol, target))
    }
}

impl<I, M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf, R: AsBuf, T>
    IndexedExtendedConnectRequests<(IndexedExtendedConnect<M, S, A, P, R>, I), M, S, A, P, R> for T
where
    T: Alternative<IndexedExtendedConnect<M, S, A, P, R>, I>,
{
    fn extended_connect_with_indexing_policy(
        method: FieldIndexing,
        protocol: WithIndexing<Token<R>>,
        target: IndexedTargetUri<S, A, P>,
    ) -> Self {
        Self::inject(
            IndexedExtendedConnect::extended_connect_with_indexing_policy(method, protocol, target),
        )
    }
}
