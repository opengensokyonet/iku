//! OPTIONS requests with the asterisk target.

use crate::field::FieldIndexing;
use crate::head::{IndexedRequestControl, IntoOwnedIndexing, IntoPlain, RequestControl};
use crate::method::Method;
use crate::target::{
    AsteriskTarget, AsteriskTargetRef, IndexedAsteriskTarget, IndexedAsteriskTargetRef,
};
use bytes::Bytes;
use core::{borrow::Borrow, marker::PhantomData};
use nitori_bytes::AsBuf;
use nitori_hetero::sum::Alternative;

/// An OPTIONS request for the asterisk target.
pub struct Asterisk<M: AsBuf = Bytes, S: AsBuf = Bytes, A: AsBuf = Bytes> {
    target: AsteriskTarget<S, A>,
    method_data: PhantomData<fn() -> M>,
}

request_value_traits!(Asterisk<M, S, A> { target: AsteriskTarget<S, A> }; method_data);

impl<M: AsBuf, S: AsBuf, A: AsBuf> RequestControl for Asterisk<M, S, A> {
    type MethodData = M;
    type Target<'a>
        = AsteriskTargetRef<'a, S, A>
    where
        Self: 'a;

    fn method(&self) -> &Method<Self::MethodData> {
        Method::<M>::options()
    }

    fn target(&self) -> Self::Target<'_> {
        (&self.target).into()
    }
}

/// An OPTIONS request for the asterisk target with indexing policies for its
/// control data.
pub struct IndexedAsterisk<M: AsBuf = Bytes, S: AsBuf = Bytes, A: AsBuf = Bytes> {
    method_indexing: FieldIndexing,
    target: IndexedAsteriskTarget<S, A>,
    method_data: PhantomData<fn() -> M>,
}

request_value_traits!(IndexedAsterisk<M, S, A> {
    method_indexing: FieldIndexing,
    target: IndexedAsteriskTarget<S, A>,
}; method_data);

impl<M: AsBuf, S: AsBuf, A: AsBuf> RequestControl for IndexedAsterisk<M, S, A> {
    type MethodData = M;
    type Target<'a>
        = IndexedAsteriskTargetRef<'a, S, A>
    where
        Self: 'a;

    fn method(&self) -> &Method<Self::MethodData> {
        Method::<M>::options()
    }

    fn target(&self) -> Self::Target<'_> {
        (&self.target).into()
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf> IntoPlain for IndexedAsterisk<M, S, A> {
    type Plain = Asterisk<M, S, A>;

    fn into_plain(self) -> Self::Plain {
        Asterisk {
            target: self.target.into_plain(),
            method_data: self.method_data,
        }
    }
}

/// The indexing policies of an OPTIONS request for the asterisk target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AsteriskIndexing<P = FieldIndexing> {
    /// The fixed OPTIONS method's policy.
    pub method: P,
    /// The target scheme policy.
    pub scheme: P,
    /// The target authority policy, when the authority is present.
    pub authority: Option<P>,
    /// The fixed asterisk path's policy.
    pub path: P,
}

impl<P: Borrow<FieldIndexing>> IntoOwnedIndexing for AsteriskIndexing<P> {
    type Owned = AsteriskIndexing;

    fn into_owned(self) -> Self::Owned {
        AsteriskIndexing {
            method: *self.method.borrow(),
            scheme: *self.scheme.borrow(),
            authority: self.authority.map(|mark| *mark.borrow()),
            path: *self.path.borrow(),
        }
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf> IndexedRequestControl for IndexedAsterisk<M, S, A> {
    type Indexing = AsteriskIndexing;
    type IndexingRef<'a>
        = AsteriskIndexing<&'a FieldIndexing>
    where
        Self: 'a;
    type IndexingMut<'a>
        = AsteriskIndexing<&'a mut FieldIndexing>
    where
        Self: 'a;

    fn indexing_ref(&self) -> Self::IndexingRef<'_> {
        let target = self.target();
        AsteriskIndexing {
            method: &self.method_indexing,
            scheme: &target.scheme.indexing,
            authority: target.authority.map(|authority| &authority.indexing),
            path: target.path_indexing,
        }
    }

    fn indexing_mut(&mut self) -> Self::IndexingMut<'_> {
        AsteriskIndexing {
            method: &mut self.method_indexing,
            scheme: &mut self.target.scheme.indexing,
            authority: self
                .target
                .authority
                .as_mut()
                .map(|authority| &mut authority.indexing),
            path: &mut self.target.path_indexing,
        }
    }
}

/// Constructs OPTIONS requests for the asterisk target.
/// In a sum, `I` selects the alternative.
pub trait AsteriskRequests<I = (), M: AsBuf = Bytes, S: AsBuf = Bytes, A: AsBuf = Bytes>:
    Sized
{
    /// Constructs an OPTIONS request for `target`. A control type with indexing
    /// policies uses Allow for the method and each part of the target.
    fn asterisk(target: AsteriskTarget<S, A>) -> Self;
}

/// Constructs OPTIONS requests for the asterisk target with explicit indexing
/// policies. In a sum, `I` selects the alternative.
pub trait IndexedAsteriskRequests<I = (), M: AsBuf = Bytes, S: AsBuf = Bytes, A: AsBuf = Bytes>:
    AsteriskRequests<I, M, S, A>
{
    /// Constructs an OPTIONS request with the supplied policies.
    fn asterisk_with_indexing_policy(
        method: FieldIndexing,
        target: IndexedAsteriskTarget<S, A>,
    ) -> Self;
}

impl<M: AsBuf, S: AsBuf, A: AsBuf> AsteriskRequests<(), M, S, A> for Asterisk<M, S, A> {
    fn asterisk(target: AsteriskTarget<S, A>) -> Self {
        Self {
            target,
            method_data: PhantomData,
        }
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf> AsteriskRequests<(), M, S, A> for IndexedAsterisk<M, S, A> {
    fn asterisk(target: AsteriskTarget<S, A>) -> Self {
        Self::asterisk_with_indexing_policy(FieldIndexing::Allow, target.into())
    }
}

impl<M: AsBuf, S: AsBuf, A: AsBuf> IndexedAsteriskRequests<(), M, S, A>
    for IndexedAsterisk<M, S, A>
{
    fn asterisk_with_indexing_policy(
        method: FieldIndexing,
        target: IndexedAsteriskTarget<S, A>,
    ) -> Self {
        Self {
            method_indexing: method,
            target,
            method_data: PhantomData,
        }
    }
}

impl<I, M: AsBuf, S: AsBuf, A: AsBuf, T> AsteriskRequests<(Asterisk<M, S, A>, I), M, S, A> for T
where
    T: Alternative<Asterisk<M, S, A>, I>,
{
    fn asterisk(target: AsteriskTarget<S, A>) -> Self {
        Self::inject(Asterisk::<M, S, A>::asterisk(target))
    }
}

impl<I, M: AsBuf, S: AsBuf, A: AsBuf, T> AsteriskRequests<(IndexedAsterisk<M, S, A>, I), M, S, A>
    for T
where
    T: Alternative<IndexedAsterisk<M, S, A>, I>,
{
    fn asterisk(target: AsteriskTarget<S, A>) -> Self {
        Self::inject(IndexedAsterisk::<M, S, A>::asterisk(target))
    }
}

impl<I, M: AsBuf, S: AsBuf, A: AsBuf, T>
    IndexedAsteriskRequests<(IndexedAsterisk<M, S, A>, I), M, S, A> for T
where
    T: Alternative<IndexedAsterisk<M, S, A>, I>,
{
    fn asterisk_with_indexing_policy(
        method: FieldIndexing,
        target: IndexedAsteriskTarget<S, A>,
    ) -> Self {
        Self::inject(IndexedAsterisk::<M, S, A>::asterisk_with_indexing_policy(
            method, target,
        ))
    }
}
