//! Request forms defined by HTTP itself (RFC 9110 §7.1).

mod asterisk;
mod connect;
mod standard;

pub use asterisk::{
    Asterisk, AsteriskIndexing, AsteriskRequests, IndexedAsterisk, IndexedAsteriskRequests,
};
pub use connect::{
    Connect, ConnectIndexing, ConnectRequests, IndexedConnect, IndexedConnectRequests,
};
pub use standard::{
    IndexedStandard, IndexedStandardRequests, Standard, StandardIndexing, StandardRequests,
};

use crate::method::Method;
use crate::target::RequestTarget;
use nitori_hetero::sum::Sum;
use snafu::Snafu;

/// The request forms defined by HTTP itself, without indexing policies.
pub type HttpRequestControl = Sum![Standard, Connect, Asterisk];

/// The request forms defined by HTTP itself, with indexing policies.
pub type IndexedHttpRequestControl = Sum![IndexedStandard, IndexedConnect, IndexedAsterisk];

/// Constructs any of the three request forms defined by HTTP itself.
///
/// The parameters select the three alternatives when constructing a sum.
/// A combination that supports one form uses that form's constructor.
///
/// ```compile_fail,E0599
/// use iku_semantics::{head::{HttpRequests, Standard}, method::Method, target::RequestTarget};
/// use nitori_hetero::sum::Sum;
/// type OnlyStandard = Sum![Standard];
/// fn request(target: RequestTarget) {
///     let _ = OnlyStandard::new(Method::GET, target);
/// }
/// ```
pub trait HttpRequests<I, J, K>:
    StandardRequests<I> + ConnectRequests<J> + AsteriskRequests<K>
{
    /// Checks that the method and the target form agree. A control type with
    /// indexing policies gives each part of the control data the Allow policy.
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
}

impl<S, I, J, K> HttpRequests<I, J, K> for S where
    S: StandardRequests<I> + ConnectRequests<J> + AsteriskRequests<K>
{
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
