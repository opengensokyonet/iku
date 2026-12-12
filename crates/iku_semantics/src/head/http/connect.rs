//! CONNECT requests for an authority.

use super::{ConnectWithoutPortSnafu, RequestControlError};
use crate::field::{FieldIndexing, WithIndexing};
use crate::head::{IndexedRequestControl, IntoOwnedIndexing, IntoPlain, RequestControl};
use crate::method::Method;
use bytes::Bytes;
use core::borrow::Borrow;
use iku_uri::Authority;
use nitori_hetero::sum::Alternative;

/// A CONNECT request for an authority with a port.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Connect {
    authority: Authority,
}

impl RequestControl for Connect {
    type MethodData = Bytes;
    type Target<'a> = &'a Authority;

    fn method(&self) -> &Method<Self::MethodData> {
        Method::connect()
    }

    fn target(&self) -> Self::Target<'_> {
        &self.authority
    }
}

/// A CONNECT request for an authority with indexing policies for its control data.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IndexedConnect {
    method_indexing: FieldIndexing,
    authority: WithIndexing<Authority>,
}

impl RequestControl for IndexedConnect {
    type MethodData = Bytes;
    type Target<'a> = &'a WithIndexing<Authority>;

    fn method(&self) -> &Method<Self::MethodData> {
        Method::connect()
    }

    fn target(&self) -> Self::Target<'_> {
        &self.authority
    }
}

impl IntoPlain for IndexedConnect {
    type Plain = Connect;

    fn into_plain(self) -> Self::Plain {
        Connect {
            authority: self.authority.into_plain(),
        }
    }
}

/// The indexing policies of a CONNECT request for an authority.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ConnectIndexing<P = FieldIndexing> {
    /// The fixed CONNECT method's policy.
    pub method: P,
    /// The target authority policy.
    pub authority: P,
}

impl<P: Borrow<FieldIndexing>> IntoOwnedIndexing for ConnectIndexing<P> {
    type Owned = ConnectIndexing;

    fn into_owned(self) -> Self::Owned {
        ConnectIndexing {
            method: *self.method.borrow(),
            authority: *self.authority.borrow(),
        }
    }
}

impl IndexedRequestControl for IndexedConnect {
    type Indexing = ConnectIndexing;
    type IndexingRef<'a> = ConnectIndexing<&'a FieldIndexing>;
    type IndexingMut<'a> = ConnectIndexing<&'a mut FieldIndexing>;

    fn indexing_ref(&self) -> Self::IndexingRef<'_> {
        ConnectIndexing {
            method: &self.method_indexing,
            authority: &self.authority.indexing,
        }
    }

    fn indexing_mut(&mut self) -> Self::IndexingMut<'_> {
        ConnectIndexing {
            method: &mut self.method_indexing,
            authority: &mut self.authority.indexing,
        }
    }
}

/// Constructs CONNECT requests for an authority. In a sum, `I` selects the
/// alternative.
pub trait ConnectRequests<I = ()>: Sized {
    /// Constructs a CONNECT request for `authority`. A control type with
    /// indexing policies uses Allow for both the method and the authority.
    ///
    /// # Errors
    ///
    /// The authority must include a port.
    fn connect(authority: Authority) -> Result<Self, RequestControlError>;
}

/// Constructs CONNECT requests for an authority with explicit indexing
/// policies. In a sum, `I` selects the alternative.
pub trait IndexedConnectRequests<I = ()>: ConnectRequests<I> {
    /// Constructs a CONNECT request with the supplied policies.
    ///
    /// # Errors
    ///
    /// The authority must include a port.
    fn connect_with_indexing_policy(
        method: FieldIndexing,
        authority: WithIndexing<Authority>,
    ) -> Result<Self, RequestControlError>;
}

fn check_port(authority: &Authority) -> Result<(), RequestControlError> {
    if authority.port().is_none() {
        return ConnectWithoutPortSnafu.fail();
    }
    Ok(())
}

impl ConnectRequests for Connect {
    fn connect(authority: Authority) -> Result<Self, RequestControlError> {
        check_port(&authority)?;
        Ok(Self { authority })
    }
}

impl ConnectRequests for IndexedConnect {
    fn connect(authority: Authority) -> Result<Self, RequestControlError> {
        Self::connect_with_indexing_policy(
            FieldIndexing::Allow,
            WithIndexing {
                value: authority,
                indexing: FieldIndexing::Allow,
            },
        )
    }
}

impl IndexedConnectRequests for IndexedConnect {
    fn connect_with_indexing_policy(
        method: FieldIndexing,
        authority: WithIndexing<Authority>,
    ) -> Result<Self, RequestControlError> {
        check_port(&authority.value)?;
        Ok(Self {
            method_indexing: method,
            authority,
        })
    }
}

impl<I, S: Alternative<Connect, I>> ConnectRequests<(Connect, I)> for S {
    fn connect(authority: Authority) -> Result<Self, RequestControlError> {
        Connect::connect(authority).map(Self::inject)
    }
}

impl<I, S: Alternative<IndexedConnect, I>> ConnectRequests<(IndexedConnect, I)> for S {
    fn connect(authority: Authority) -> Result<Self, RequestControlError> {
        IndexedConnect::connect(authority).map(Self::inject)
    }
}

impl<I, S: Alternative<IndexedConnect, I>> IndexedConnectRequests<(IndexedConnect, I)> for S {
    fn connect_with_indexing_policy(
        method: FieldIndexing,
        authority: WithIndexing<Authority>,
    ) -> Result<Self, RequestControlError> {
        IndexedConnect::connect_with_indexing_policy(method, authority).map(Self::inject)
    }
}
