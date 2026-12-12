//! Forward control-data access without erasing the active alternative.

use super::{
    IndexedRequestControl, IndexedResponseControl, IntoOwnedIndexing, IntoPlain, RequestControl,
    ResponseControl,
};
use crate::{method::Method, status::StatusCode};
use bytes::Bytes;
use nitori_bytes::AsBuf;
use nitori_hetero::sum::{FullSum, for_sum_shapes};

// A tail is empty or a full segment. Put the full-segment bound on its
// target here. Quantifying over all target lifetimes at the use site
// would also require any storage borrowed by the tail to be 'static.
#[doc(hidden)]
pub trait RequestTail<D: AsBuf>: FullSum {
    type Target<'a>: FullSum
    where
        Self: 'a;
    fn tail_method(&self) -> &Method<D>;
    fn tail_target(&self) -> Self::Target<'_>;
}

macro_rules! request_control {
    ($krate:ident::sum::$shape:ident; $r:ident $next:ident;
        ($first:ident $first_value:ident $first_variant:ident)
        $(($ty:ident $value:ident $variant:ident))*) => {
        impl<
            $first: RequestControl,
            $($ty: RequestControl<MethodData = $first::MethodData>,)*
            $r: RequestTail<$first::MethodData>,
        > RequestControl for $krate::sum::$shape<$first, $($ty,)* $r>
        {
            type MethodData = $first::MethodData;
            type Target<'a> =
                $krate::sum::$shape<$first::Target<'a>, $($ty::Target<'a>,)* $r::Target<'a>>
                where Self: 'a;

            fn method(&self) -> &Method<Self::MethodData> {
                match self {
                    Self::$first_variant($first_value) => $first_value.method(),
                    $(Self::$variant($value) => $value.method(),)*
                    Self::$next(rest) => rest.tail_method(),
                }
            }

            fn target(&self) -> Self::Target<'_> {
                match self {
                    Self::$first_variant($first_value) =>
                        $krate::sum::$shape::$first_variant($first_value.target()),
                    $(Self::$variant($value) => $krate::sum::$shape::$variant($value.target()),)*
                    Self::$next(rest) => $krate::sum::$shape::$next(rest.tail_target()),
                }
            }
        }

        request_control!(@tail $krate::sum::$shape; $r; $first $($ty)*);
    };
    (@tail $krate:ident::sum::Sum7; $r:ident; $($ty:ident)+) => {
        impl<Data: AsBuf, $($ty: RequestControl<MethodData = Data>,)+ $r: RequestTail<Data>>
            RequestTail<Data> for $krate::sum::Sum7<$($ty,)+ $r>
        {
            type Target<'a> =
                $krate::sum::Sum7<$($ty::Target<'a>,)+ $r::Target<'a>> where Self: 'a;

            fn tail_method(&self) -> &Method<Data> {
                self.method()
            }

            fn tail_target(&self) -> Self::Target<'_> {
                self.target()
            }
        }
    };
    (@tail $krate:ident::sum::$shape:ident; $r:ident; $($ty:ident)+) => {};
}

macro_rules! indexed_control {
    (empty $control:ident: $tail:ident, $empty:path) => {
        // The same lifetime constraint as RequestTail applies to both
        // shared and mutable policy views.
        #[doc(hidden)]
        pub trait $tail: FullSum {
            type Indexing: FullSum;
            type IndexingRef<'a>: FullSum + IntoOwnedIndexing<Owned = Self::Indexing>
                where Self: 'a;
            type IndexingMut<'a>: FullSum + IntoOwnedIndexing<Owned = Self::Indexing>
                where Self: 'a;
            fn tail_ref(&self) -> Self::IndexingRef<'_>;
            fn tail_mut(&mut self) -> Self::IndexingMut<'_>;
        }

        impl $tail for $empty {
            type Indexing = Self;
            type IndexingRef<'a> = Self;
            type IndexingMut<'a> = Self;

            fn tail_ref(&self) -> Self { match *self {} }
            fn tail_mut(&mut self) -> Self { match *self {} }
        }

        impl $control for $empty {
            type Indexing = Self;
            type IndexingRef<'a> = Self;
            type IndexingMut<'a> = Self;

            fn indexing_ref(&self) -> Self::IndexingRef<'_> { match *self {} }
            fn indexing_mut(&mut self) -> Self::IndexingMut<'_> { match *self {} }
        }
    };
    (segment $control:ident: $base:ident, $tail:ident, $krate:ident::sum::$shape:ident; $r:ident $next:ident;
        $(($ty:ident $value:ident $variant:ident))+) => {
        impl<$($ty: $control,)+ $r: $tail>
            $control for $krate::sum::$shape<$($ty,)+ $r>
        where
            Self: $base,
        {
            type Indexing = $krate::sum::$shape<$($ty::Indexing,)+ $r::Indexing>;
            type IndexingRef<'a> =
                $krate::sum::$shape<$($ty::IndexingRef<'a>,)+ $r::IndexingRef<'a>> where Self: 'a;
            type IndexingMut<'a> =
                $krate::sum::$shape<$($ty::IndexingMut<'a>,)+ $r::IndexingMut<'a>> where Self: 'a;

            fn indexing_ref(&self) -> Self::IndexingRef<'_> {
                match self {
                    $(Self::$variant($value) => $krate::sum::$shape::$variant($control::indexing_ref($value)),)+
                    Self::$next(rest) => $krate::sum::$shape::$next($tail::tail_ref(rest)),
                }
            }

            fn indexing_mut(&mut self) -> Self::IndexingMut<'_> {
                match self {
                    $(Self::$variant($value) => $krate::sum::$shape::$variant($control::indexing_mut($value)),)+
                    Self::$next(rest) => $krate::sum::$shape::$next($tail::tail_mut(rest)),
                }
            }
        }

        indexed_control!(@tail $control: $base, $tail, $krate::sum::$shape; $r; $($ty)+);
    };
    (@tail $control:ident: $base:ident, $tail:ident, $krate:ident::sum::Sum7; $r:ident; $($ty:ident)+) => {
        impl<$($ty: $control,)+ $r: $tail> $tail for $krate::sum::Sum7<$($ty,)+ $r>
        where
            Self: $base,
        {
            type Indexing = $krate::sum::Sum7<$($ty::Indexing,)+ $r::Indexing>;
            type IndexingRef<'a> =
                $krate::sum::Sum7<$($ty::IndexingRef<'a>,)+ $r::IndexingRef<'a>> where Self: 'a;
            type IndexingMut<'a> =
                $krate::sum::Sum7<$($ty::IndexingMut<'a>,)+ $r::IndexingMut<'a>> where Self: 'a;

            fn tail_ref(&self) -> Self::IndexingRef<'_> {
                $control::indexing_ref(self)
            }

            fn tail_mut(&mut self) -> Self::IndexingMut<'_> {
                $control::indexing_mut(self)
            }
        }
    };
    (@tail $control:ident: $base:ident, $tail:ident, $krate:ident::sum::$shape:ident; $r:ident; $($ty:ident)+) => {};
}

macro_rules! control {
    (empty $empty:path) => {
        indexed_control!(empty IndexedRequestControl: IndexedRequestTail, $empty);
        indexed_control!(empty IndexedResponseControl: IndexedResponseTail, $empty);

        impl IntoOwnedIndexing for $empty {
            type Owned = $empty;
            fn into_owned(self) -> Self::Owned { match self {} }
        }

        impl IntoPlain for $empty {
            type Plain = $empty;
            fn into_plain(self) -> Self::Plain { match self {} }
        }
        impl RequestControl for $empty {
            type MethodData = Bytes;
            type Target<'a> = $empty;
            fn method(&self) -> &Method<Self::MethodData> { match *self {} }
            fn target(&self) -> Self::Target<'_> { match *self {} }
        }
        impl<D: AsBuf> RequestTail<D> for $empty {
            type Target<'a> = $empty;
            fn tail_method(&self) -> &Method<D> { match *self {} }
            fn tail_target(&self) -> Self::Target<'_> { match *self {} }
        }
        impl ResponseControl for $empty {
            fn status(&self) -> StatusCode { match *self {} }
        }
    };
    (segment $krate:ident::sum::$shape:ident; $r:ident $next:ident;
        $(($ty:ident $value:ident $variant:ident))+) => {
        indexed_control!(segment IndexedRequestControl: RequestControl, IndexedRequestTail, $krate::sum::$shape; $r $next;
            $(($ty $value $variant))+);
        indexed_control!(segment IndexedResponseControl: ResponseControl, IndexedResponseTail, $krate::sum::$shape; $r $next;
            $(($ty $value $variant))+);
        request_control!($krate::sum::$shape; $r $next; $(($ty $value $variant))+);

        impl<$($ty: IntoOwnedIndexing,)+ $r: FullSum + IntoOwnedIndexing>
            IntoOwnedIndexing for $krate::sum::$shape<$($ty,)+ $r>
        where
            $r::Owned: FullSum,
        {
            type Owned = $krate::sum::$shape<$($ty::Owned,)+ $r::Owned>;

            fn into_owned(self) -> Self::Owned {
                match self {
                    $(Self::$variant($value) => $krate::sum::$shape::$variant($value.into_owned()),)+
                    Self::$next(rest) => $krate::sum::$shape::$next(rest.into_owned()),
                }
            }
        }

        impl<$($ty: IntoPlain,)+ $r: FullSum + IntoPlain>
            IntoPlain for $krate::sum::$shape<$($ty,)+ $r>
        where
            $r::Plain: FullSum,
        {
            type Plain = $krate::sum::$shape<$($ty::Plain,)+ $r::Plain>;

            fn into_plain(self) -> Self::Plain {
                match self {
                    $(Self::$variant($value) => $krate::sum::$shape::$variant($value.into_plain()),)+
                    Self::$next(rest) => $krate::sum::$shape::$next(rest.into_plain()),
                }
            }
        }
        impl<$($ty: ResponseControl,)+ $r: FullSum + ResponseControl>
            ResponseControl for $krate::sum::$shape<$($ty,)+ $r>
        {
            fn status(&self) -> StatusCode {
                match self {
                    $(Self::$variant($value) => $value.status(),)+
                    Self::$next(rest) => rest.status(),
                }
            }
        }
    };
}

for_sum_shapes!(control);
