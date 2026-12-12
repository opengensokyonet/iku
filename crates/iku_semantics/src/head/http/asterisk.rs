//! OPTIONS requests with the asterisk target.

use crate::field::FieldIndexing;
use crate::head::{IndexedRequestControl, IntoOwnedIndexing, IntoPlain, RequestControl};
use crate::method::Method;
use crate::target::{
    AsteriskTarget, AsteriskTargetRef, IndexedAsteriskTarget, IndexedAsteriskTargetRef,
};
use bytes::Bytes;
use core::borrow::Borrow;
use nitori_hetero::sum::Alternative;

/// An OPTIONS request for the asterisk target.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Asterisk {
    target: AsteriskTarget,
}

impl RequestControl for Asterisk {
    type MethodData = Bytes;
    type Target<'a> = AsteriskTargetRef<'a>;

    fn method(&self) -> &Method<Self::MethodData> {
        Method::options()
    }

    fn target(&self) -> Self::Target<'_> {
        (&self.target).into()
    }
}

/// An OPTIONS request for the asterisk target with indexing policies for its
/// control data.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IndexedAsterisk {
    method_indexing: FieldIndexing,
    target: IndexedAsteriskTarget,
}

impl RequestControl for IndexedAsterisk {
    type MethodData = Bytes;
    type Target<'a> = IndexedAsteriskTargetRef<'a>;

    fn method(&self) -> &Method<Self::MethodData> {
        Method::options()
    }

    fn target(&self) -> Self::Target<'_> {
        (&self.target).into()
    }
}

impl IntoPlain for IndexedAsterisk {
    type Plain = Asterisk;

    fn into_plain(self) -> Self::Plain {
        Asterisk {
            target: self.target.into_plain(),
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

impl IndexedRequestControl for IndexedAsterisk {
    type Indexing = AsteriskIndexing;
    type IndexingRef<'a> = AsteriskIndexing<&'a FieldIndexing>;
    type IndexingMut<'a> = AsteriskIndexing<&'a mut FieldIndexing>;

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
pub trait AsteriskRequests<I = ()>: Sized {
    /// Constructs an OPTIONS request for `target`. A control type with indexing
    /// policies uses Allow for the method and each part of the target.
    fn asterisk(target: AsteriskTarget) -> Self;
}

/// Constructs OPTIONS requests for the asterisk target with explicit indexing
/// policies. In a sum, `I` selects the alternative.
pub trait IndexedAsteriskRequests<I = ()>: AsteriskRequests<I> {
    /// Constructs an OPTIONS request with the supplied policies.
    fn asterisk_with_indexing_policy(method: FieldIndexing, target: IndexedAsteriskTarget) -> Self;
}

impl AsteriskRequests for Asterisk {
    fn asterisk(target: AsteriskTarget) -> Self {
        Self { target }
    }
}

impl AsteriskRequests for IndexedAsterisk {
    fn asterisk(target: AsteriskTarget) -> Self {
        Self::asterisk_with_indexing_policy(FieldIndexing::Allow, target.into())
    }
}

impl IndexedAsteriskRequests for IndexedAsterisk {
    fn asterisk_with_indexing_policy(method: FieldIndexing, target: IndexedAsteriskTarget) -> Self {
        Self {
            method_indexing: method,
            target,
        }
    }
}

impl<I, S: Alternative<Asterisk, I>> AsteriskRequests<(Asterisk, I)> for S {
    fn asterisk(target: AsteriskTarget) -> Self {
        Self::inject(Asterisk::asterisk(target))
    }
}

impl<I, S: Alternative<IndexedAsterisk, I>> AsteriskRequests<(IndexedAsterisk, I)> for S {
    fn asterisk(target: AsteriskTarget) -> Self {
        Self::inject(IndexedAsterisk::asterisk(target))
    }
}

impl<I, S: Alternative<IndexedAsterisk, I>> IndexedAsteriskRequests<(IndexedAsterisk, I)> for S {
    fn asterisk_with_indexing_policy(method: FieldIndexing, target: IndexedAsteriskTarget) -> Self {
        Self::inject(IndexedAsterisk::asterisk_with_indexing_policy(
            method, target,
        ))
    }
}
