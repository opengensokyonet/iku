//! CONNECT requests for an authority.

use super::{ConnectWithoutPortSnafu, RequestControlError};
use crate::field::{FieldIndexing, WithIndexing};
use crate::head::{IndexedRequestControl, IntoOwnedIndexing, IntoPlain, RequestControl};
use crate::method::Method;
use bytes::Bytes;
use core::{borrow::Borrow, marker::PhantomData};
use iku_uri::Authority;
use nitori_bytes::AsBuf;
use nitori_hetero::sum::Alternative;

/// A CONNECT request for an authority with a port.
pub struct Connect<M: AsBuf = Bytes, A: AsBuf = Bytes> {
    authority: Authority<A>,
    method_data: PhantomData<fn() -> M>,
}

request_value_traits!(Connect<M, A> { authority: Authority<A> }; method_data);

impl<M: AsBuf, A: AsBuf> RequestControl for Connect<M, A> {
    type MethodData = M;
    type Target<'a>
        = &'a Authority<A>
    where
        Self: 'a;

    fn method(&self) -> &Method<Self::MethodData> {
        Method::<M>::connect()
    }

    fn target(&self) -> Self::Target<'_> {
        &self.authority
    }
}

/// A CONNECT request for an authority with indexing policies for its control data.
pub struct IndexedConnect<M: AsBuf = Bytes, A: AsBuf = Bytes> {
    method_indexing: FieldIndexing,
    authority: WithIndexing<Authority<A>>,
    method_data: PhantomData<fn() -> M>,
}

request_value_traits!(IndexedConnect<M, A> {
    method_indexing: FieldIndexing,
    authority: WithIndexing<Authority<A>>,
}; method_data);

impl<M: AsBuf, A: AsBuf> RequestControl for IndexedConnect<M, A> {
    type MethodData = M;
    type Target<'a>
        = &'a WithIndexing<Authority<A>>
    where
        Self: 'a;

    fn method(&self) -> &Method<Self::MethodData> {
        Method::<M>::connect()
    }

    fn target(&self) -> Self::Target<'_> {
        &self.authority
    }
}

impl<M: AsBuf, A: AsBuf> IntoPlain for IndexedConnect<M, A> {
    type Plain = Connect<M, A>;

    fn into_plain(self) -> Self::Plain {
        Connect {
            authority: self.authority.into_plain(),
            method_data: self.method_data,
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

impl<M: AsBuf, A: AsBuf> IndexedRequestControl for IndexedConnect<M, A> {
    type Indexing = ConnectIndexing;
    type IndexingRef<'a>
        = ConnectIndexing<&'a FieldIndexing>
    where
        Self: 'a;
    type IndexingMut<'a>
        = ConnectIndexing<&'a mut FieldIndexing>
    where
        Self: 'a;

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
pub trait ConnectRequests<I = (), M: AsBuf = Bytes, A: AsBuf = Bytes>: Sized {
    /// Constructs a CONNECT request for `authority`. A control type with
    /// indexing policies uses Allow for both the method and the authority.
    ///
    /// # Errors
    ///
    /// The authority must include a port.
    fn connect(authority: Authority<A>) -> Result<Self, RequestControlError>;
}

/// Constructs CONNECT requests for an authority with explicit indexing
/// policies. In a sum, `I` selects the alternative.
pub trait IndexedConnectRequests<I = (), M: AsBuf = Bytes, A: AsBuf = Bytes>:
    ConnectRequests<I, M, A>
{
    /// Constructs a CONNECT request with the supplied policies.
    ///
    /// # Errors
    ///
    /// The authority must include a port.
    fn connect_with_indexing_policy(
        method: FieldIndexing,
        authority: WithIndexing<Authority<A>>,
    ) -> Result<Self, RequestControlError>;
}

fn check_port<A: AsBuf>(authority: &Authority<A>) -> Result<(), RequestControlError> {
    if authority.port().is_none() {
        return ConnectWithoutPortSnafu.fail();
    }
    Ok(())
}

impl<M: AsBuf, A: AsBuf> ConnectRequests<(), M, A> for Connect<M, A> {
    fn connect(authority: Authority<A>) -> Result<Self, RequestControlError> {
        check_port(&authority)?;
        Ok(Self {
            authority,
            method_data: PhantomData,
        })
    }
}

impl<M: AsBuf, A: AsBuf> ConnectRequests<(), M, A> for IndexedConnect<M, A> {
    fn connect(authority: Authority<A>) -> Result<Self, RequestControlError> {
        Self::connect_with_indexing_policy(
            FieldIndexing::Allow,
            WithIndexing {
                value: authority,
                indexing: FieldIndexing::Allow,
            },
        )
    }
}

impl<M: AsBuf, A: AsBuf> IndexedConnectRequests<(), M, A> for IndexedConnect<M, A> {
    fn connect_with_indexing_policy(
        method: FieldIndexing,
        authority: WithIndexing<Authority<A>>,
    ) -> Result<Self, RequestControlError> {
        check_port(&authority.value)?;
        Ok(Self {
            method_indexing: method,
            authority,
            method_data: PhantomData,
        })
    }
}

impl<I, M: AsBuf, A: AsBuf, T> ConnectRequests<(Connect<M, A>, I), M, A> for T
where
    T: Alternative<Connect<M, A>, I>,
{
    fn connect(authority: Authority<A>) -> Result<Self, RequestControlError> {
        Connect::<M, A>::connect(authority).map(Self::inject)
    }
}

impl<I, M: AsBuf, A: AsBuf, T> ConnectRequests<(IndexedConnect<M, A>, I), M, A> for T
where
    T: Alternative<IndexedConnect<M, A>, I>,
{
    fn connect(authority: Authority<A>) -> Result<Self, RequestControlError> {
        IndexedConnect::<M, A>::connect(authority).map(Self::inject)
    }
}

impl<I, M: AsBuf, A: AsBuf, T> IndexedConnectRequests<(IndexedConnect<M, A>, I), M, A> for T
where
    T: Alternative<IndexedConnect<M, A>, I>,
{
    fn connect_with_indexing_policy(
        method: FieldIndexing,
        authority: WithIndexing<Authority<A>>,
    ) -> Result<Self, RequestControlError> {
        IndexedConnect::<M, A>::connect_with_indexing_policy(method, authority).map(Self::inject)
    }
}
