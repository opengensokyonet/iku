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

use iku_semantics::{
    head::RequestControl,
    method::Method,
    protocol::Protocol,
    target::{TargetUri, TargetUriRef},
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
    type Target<'a> = TargetUriRef<'a>;

    fn method(&self) -> &Method {
        static CONNECT: Method = Method::CONNECT;
        &CONNECT
    }

    fn target(&self) -> TargetUriRef<'_> {
        TargetUriRef::from(&self.target)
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
/// use nitori_hetero::Sum;
/// type Http = Sum![HttpRequestControl];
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
    /// Constructs the request for `protocol` at `target`.
    fn extended_connect(protocol: Protocol, target: TargetUri) -> Self;
}

impl ExtendedConnectRequests for ExtendedConnect {
    fn extended_connect(protocol: Protocol, target: TargetUri) -> Self {
        Self { protocol, target }
    }
}

impl<I, S: Alternative<ExtendedConnect, I>> ExtendedConnectRequests<I> for S {
    fn extended_connect(protocol: Protocol, target: TargetUri) -> Self {
        Self::inject(ExtendedConnect::extended_connect(protocol, target))
    }
}
