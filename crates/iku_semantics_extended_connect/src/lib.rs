//! Extended CONNECT request control data ([RFC 8441 §4], [RFC 9220]).
//!
//! This part adds a request form to the selected HTTP semantics. It contributes
//! no response form. The HTTP version checks whether the peer enabled it.
//!
//! [RFC 8441 §4]: https://www.rfc-editor.org/rfc/rfc8441.html#section-4
//! [RFC 9220]: https://www.rfc-editor.org/rfc/rfc9220.html
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use core::borrow::Borrow;
use iku_semantics::{
    field::{FieldIndexing, WithIndexing},
    head::{Connect, IndexedRequestControl, IntoOwnedIndexing, IntoPlain, RequestControl},
    method::Method,
    protocol::Protocol,
    target::{IndexedTargetUri, IndexedTargetUriRef, TargetUri, TargetUriRef},
};
use nitori_hetero::sum::Alternative;

/// An extended CONNECT always has a protocol and a target URI. Its method
/// is fixed, so a different method cannot accompany the protocol.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ExtendedConnect {
    /// The protocol to speak through the tunnel.
    pub protocol: Protocol,
    /// The target URI, including the path and query.
    pub target: TargetUri,
}

impl RequestControl for ExtendedConnect {
    type MethodData = <Connect as RequestControl>::MethodData;
    type Target<'a> = TargetUriRef<'a>;

    fn method(&self) -> &Method<Self::MethodData> {
        Method::connect()
    }

    fn target(&self) -> TargetUriRef<'_> {
        TargetUriRef::from(&self.target)
    }
}

/// An extended CONNECT with indexing policies for its control data.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IndexedExtendedConnect {
    /// The policy of the fixed CONNECT method.
    pub method_indexing: FieldIndexing,
    /// The protocol and its policy.
    pub protocol: WithIndexing<Protocol>,
    /// The target URI with a policy for each component.
    pub target: IndexedTargetUri,
}

impl RequestControl for IndexedExtendedConnect {
    type MethodData = <Connect as RequestControl>::MethodData;
    type Target<'a> = IndexedTargetUriRef<'a>;

    fn method(&self) -> &Method<Self::MethodData> {
        Method::connect()
    }

    fn target(&self) -> Self::Target<'_> {
        (&self.target).into()
    }
}

impl IntoPlain for IndexedExtendedConnect {
    type Plain = ExtendedConnect;

    fn into_plain(self) -> Self::Plain {
        ExtendedConnect {
            protocol: self.protocol.into_plain(),
            target: self.target.into_plain(),
        }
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

impl IndexedRequestControl for IndexedExtendedConnect {
    type Indexing = ExtendedConnectIndexing;
    type IndexingRef<'a> = ExtendedConnectIndexing<&'a FieldIndexing>;
    type IndexingMut<'a> = ExtendedConnectIndexing<&'a mut FieldIndexing>;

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
/// use iku_semantics::{head::HttpRequestControl, protocol::Protocol, target::TargetUri};
/// use iku_semantics_extended_connect::ExtendedConnectRequests;
/// type Http = HttpRequestControl;
/// fn request(protocol: Protocol, target: TargetUri) -> Http {
///     Http::extended_connect(protocol, target)
/// }
/// ```
///
/// An authority or an asterisk alone cannot serve as the target.
///
/// ```compile_fail,E0308
/// use iku_semantics::{protocol::Protocol, target::RequestTarget};
/// use iku_semantics_extended_connect::{ExtendedConnect, ExtendedConnectRequests};
/// fn request(protocol: Protocol, target: RequestTarget) -> ExtendedConnect {
///     ExtendedConnect::extended_connect(protocol, target)
/// }
/// ```
pub trait ExtendedConnectRequests<I = ()>: Sized {
    /// Constructs the request for `protocol` at `target`. A control type
    /// with indexing policies uses Allow for every part of the control data.
    fn extended_connect(protocol: Protocol, target: TargetUri) -> Self;
}

impl ExtendedConnectRequests for ExtendedConnect {
    fn extended_connect(protocol: Protocol, target: TargetUri) -> Self {
        Self { protocol, target }
    }
}

/// Constructs extended CONNECT requests with explicit indexing policies.
/// In a sum, `I` selects the extended CONNECT alternative.
pub trait IndexedExtendedConnectRequests<I = ()>: ExtendedConnectRequests<I> {
    /// Constructs the request for `protocol` at `target` with the supplied policies.
    fn extended_connect_with_indexing_policy(
        method: FieldIndexing,
        protocol: WithIndexing<Protocol>,
        target: IndexedTargetUri,
    ) -> Self;
}

impl ExtendedConnectRequests for IndexedExtendedConnect {
    fn extended_connect(protocol: Protocol, target: TargetUri) -> Self {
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

impl IndexedExtendedConnectRequests for IndexedExtendedConnect {
    fn extended_connect_with_indexing_policy(
        method: FieldIndexing,
        protocol: WithIndexing<Protocol>,
        target: IndexedTargetUri,
    ) -> Self {
        Self {
            method_indexing: method,
            protocol,
            target,
        }
    }
}

impl<I, S: Alternative<ExtendedConnect, I>> ExtendedConnectRequests<(ExtendedConnect, I)> for S {
    fn extended_connect(protocol: Protocol, target: TargetUri) -> Self {
        Self::inject(ExtendedConnect::extended_connect(protocol, target))
    }
}

impl<I, S: Alternative<IndexedExtendedConnect, I>>
    ExtendedConnectRequests<(IndexedExtendedConnect, I)> for S
{
    fn extended_connect(protocol: Protocol, target: TargetUri) -> Self {
        Self::inject(IndexedExtendedConnect::extended_connect(protocol, target))
    }
}

impl<I, S: Alternative<IndexedExtendedConnect, I>>
    IndexedExtendedConnectRequests<(IndexedExtendedConnect, I)> for S
{
    fn extended_connect_with_indexing_policy(
        method: FieldIndexing,
        protocol: WithIndexing<Protocol>,
        target: IndexedTargetUri,
    ) -> Self {
        Self::inject(
            IndexedExtendedConnect::extended_connect_with_indexing_policy(method, protocol, target),
        )
    }
}
