//! Request forms defined by HTTP itself (RFC 9110 §7.1).

use super::RequestControl;
use crate::method::Method;
use crate::target::{AsteriskTarget, HttpTargetRef, RequestTarget, TargetUri};
use iku_uri::Authority;
use nitori_hetero::sum::Alternative;
use snafu::Snafu;

/// The method and target of an ordinary HTTP request, including OPTIONS *
/// and CONNECT to a host and port.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HttpRequestControl {
    method: Method,
    target: RequestTarget,
}

impl RequestControl for HttpRequestControl {
    type Target<'a> = HttpTargetRef<'a>;

    fn method(&self) -> &Method {
        &self.method
    }

    fn target(&self) -> HttpTargetRef<'_> {
        HttpTargetRef::from(&self.target)
    }
}

/// Construct the request forms defined in RFC 9110. In a sum, `I` selects
/// the alternative that supplies the HTTP request forms.
pub trait HttpRequests<I = ()>: Sized {
    /// Checks that the method and the target form agree.
    ///
    /// # Errors
    ///
    /// Returns the rule violated by the method or target.
    fn new(method: Method, target: RequestTarget) -> Result<Self, RequestControlError> {
        match target {
            RequestTarget::Uri(uri) => Self::standard(method, uri),
            RequestTarget::Authority(authority) if method == Method::CONNECT => {
                Self::connect(authority)
            }
            RequestTarget::Authority(_) => AuthorityFormWithoutConnectSnafu.fail(),
            RequestTarget::Asterisk(target) if method == Method::OPTIONS => {
                Ok(Self::asterisk(target))
            }
            RequestTarget::Asterisk(_) => AsteriskWithoutOptionsSnafu.fail(),
        }
    }

    /// Constructs a request for a target URI.
    ///
    /// # Errors
    ///
    /// CONNECT requires the authority form.
    fn standard(method: Method, target: TargetUri) -> Result<Self, RequestControlError>;

    /// Constructs OPTIONS *.
    fn asterisk(target: AsteriskTarget) -> Self;

    /// Constructs CONNECT to the supplied authority.
    ///
    /// # Errors
    ///
    /// The authority must include a port.
    fn connect(authority: Authority) -> Result<Self, RequestControlError>;
}

impl HttpRequests for HttpRequestControl {
    fn standard(method: Method, target: TargetUri) -> Result<Self, RequestControlError> {
        if method == Method::CONNECT {
            return ConnectWithoutAuthorityFormSnafu.fail();
        }
        Ok(Self {
            method,
            target: RequestTarget::Uri(target),
        })
    }

    fn asterisk(target: AsteriskTarget) -> Self {
        Self {
            method: Method::OPTIONS,
            target: RequestTarget::Asterisk(target),
        }
    }

    fn connect(authority: Authority) -> Result<Self, RequestControlError> {
        if authority.port().is_none() {
            return ConnectWithoutPortSnafu.fail();
        }
        Ok(Self {
            method: Method::CONNECT,
            target: RequestTarget::Authority(authority),
        })
    }
}

impl<I, S: Alternative<HttpRequestControl, I>> HttpRequests<I> for S {
    fn standard(method: Method, target: TargetUri) -> Result<Self, RequestControlError> {
        HttpRequestControl::standard(method, target).map(Self::inject)
    }

    fn asterisk(target: AsteriskTarget) -> Self {
        Self::inject(HttpRequestControl::asterisk(target))
    }

    fn connect(authority: Authority) -> Result<Self, RequestControlError> {
        HttpRequestControl::connect(authority).map(Self::inject)
    }
}

/// The method and request target do not agree (RFC 9110 §7.1, §9.3.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
pub enum RequestControlError {
    /// The authority form is only for CONNECT.
    #[snafu(display("the authority form is used with a method other than CONNECT"))]
    AuthorityFormWithoutConnect,
    /// The asterisk form is only for OPTIONS.
    #[snafu(display("the asterisk form is used with a method other than OPTIONS"))]
    AsteriskWithoutOptions,
    /// A CONNECT without a protocol requires an authority.
    #[snafu(display("a CONNECT without a protocol targets a URI"))]
    ConnectWithoutAuthorityForm,
    /// CONNECT has no default port.
    #[snafu(display("the target of a CONNECT has no port"))]
    ConnectWithoutPort,
}
