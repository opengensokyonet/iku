//! Request forms defined by HTTP itself (RFC 9110 §7.1).

// Use the traits of the checked values so comparison and hashing preserve
// their semantics.
// A fixed method's storage marker is never part of the stored value.
macro_rules! request_value_traits {
    ($type:ident<$($data:ident),+> { $($field:ident: $ty:ty),+ $(,)? } $(; $marker:ident)?) => {
        impl<$($data: AsBuf),+> Clone for $type<$($data),+>
        where
            $($ty: Clone,)+
        {
            fn clone(&self) -> Self {
                Self {
                    $($field: <$ty as Clone>::clone(&self.$field),)+
                    $($marker: core::marker::PhantomData,)?
                }
            }
        }

        request_component_traits!($type<$($data),+> { $($field),+ });
    };
}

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
use bytes::Bytes;
use nitori_bytes::AsBuf;
use nitori_hetero::sum::Sum;
use snafu::Snafu;

/// The request forms defined by HTTP itself, without indexing policies.
pub type HttpRequestControl<M = Bytes, S = Bytes, A = Bytes, P = Bytes> =
    Sum![Standard<M, S, A, P>, Connect<M, A>, Asterisk<M, S, A>];

/// The request forms defined by HTTP itself, with indexing policies.
pub type IndexedHttpRequestControl<M = Bytes, S = Bytes, A = Bytes, P = Bytes> = Sum![
    IndexedStandard<M, S, A, P>,
    IndexedConnect<M, A>,
    IndexedAsterisk<M, S, A>
];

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
pub trait HttpRequests<
    I,
    J,
    K,
    M: AsBuf = Bytes,
    S: AsBuf = Bytes,
    A: AsBuf = Bytes,
    P: AsBuf = Bytes,
>:
    StandardRequests<I, M, S, A, P> + ConnectRequests<J, M, A> + AsteriskRequests<K, M, S, A>
{
    /// Checks that the method and the target form agree. A control type with
    /// indexing policies gives each part of the control data the Allow policy.
    ///
    /// # Errors
    ///
    /// Returns the rule violated by the method or target.
    fn new(method: Method<M>, target: RequestTarget<S, A, P>) -> Result<Self, RequestControlError> {
        match target {
            RequestTarget::Uri(uri) => Self::standard(method, uri),
            RequestTarget::Authority(authority) if method.eq(Method::<M>::connect()) => {
                Self::connect(authority)
            }
            RequestTarget::Authority(_) => AuthorityFormWithoutConnectSnafu.fail(),
            RequestTarget::Asterisk(target) if method.eq(Method::<M>::options()) => {
                Ok(Self::asterisk(target))
            }
            RequestTarget::Asterisk(_) => AsteriskWithoutOptionsSnafu.fail(),
        }
    }
}

impl<T, I, J, K, M: AsBuf, S: AsBuf, A: AsBuf, P: AsBuf> HttpRequests<I, J, K, M, S, A, P> for T where
    T: StandardRequests<I, M, S, A, P> + ConnectRequests<J, M, A> + AsteriskRequests<K, M, S, A>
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
