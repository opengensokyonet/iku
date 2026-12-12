//! Forward control-data access without erasing the active alternative.

use super::{
    IndexedRequestControl, IndexedResponseControl, IntoOwnedIndexing, IntoPlain, RequestControl,
    ResponseControl,
};
use crate::{method::Method, status::StatusCode};
use nitori_hetero::sum::{FullSum, for_sum_shapes};

macro_rules! indexed_control {
    (empty $control:ident, $empty:path) => {
        impl $control for $empty {
            type Indexing = Self;
            type IndexingRef<'a> = Self;
            type IndexingMut<'a> = Self;

            fn indexing_ref(&self) -> Self::IndexingRef<'_> { match *self {} }
            fn indexing_mut(&mut self) -> Self::IndexingMut<'_> { match *self {} }
        }
    };
    (segment $control:ident: $base:ident, $krate:ident::sum::$shape:ident; $r:ident $next:ident;
        $(($ty:ident $value:ident $variant:ident))+) => {
        impl<$($ty: $control,)+ $r: FullSum + $control>
            $control for $krate::sum::$shape<$($ty,)+ $r>
        where
            Self: $base,
            $r::Indexing: FullSum,
            for<'a> $r::IndexingRef<'a>: FullSum,
            for<'a> $r::IndexingMut<'a>: FullSum,
        {
            type Indexing = $krate::sum::$shape<$($ty::Indexing,)+ $r::Indexing>;
            type IndexingRef<'a> =
                $krate::sum::$shape<$($ty::IndexingRef<'a>,)+ $r::IndexingRef<'a>> where Self: 'a;
            type IndexingMut<'a> =
                $krate::sum::$shape<$($ty::IndexingMut<'a>,)+ $r::IndexingMut<'a>> where Self: 'a;

            fn indexing_ref(&self) -> Self::IndexingRef<'_> {
                match self {
                    $(Self::$variant($value) => $krate::sum::$shape::$variant($control::indexing_ref($value)),)+
                    Self::$next(rest) => $krate::sum::$shape::$next($control::indexing_ref(rest)),
                }
            }

            fn indexing_mut(&mut self) -> Self::IndexingMut<'_> {
                match self {
                    $(Self::$variant($value) => $krate::sum::$shape::$variant($control::indexing_mut($value)),)+
                    Self::$next(rest) => $krate::sum::$shape::$next($control::indexing_mut(rest)),
                }
            }
        }
    };
}

macro_rules! control {
    (empty $empty:path) => {
        indexed_control!(empty IndexedRequestControl, $empty);
        indexed_control!(empty IndexedResponseControl, $empty);

        impl IntoOwnedIndexing for $empty {
            type Owned = $empty;
            fn into_owned(self) -> Self::Owned { match self {} }
        }

        impl IntoPlain for $empty {
            type Plain = $empty;
            fn into_plain(self) -> Self::Plain { match self {} }
        }
        impl RequestControl for $empty {
            type Target<'a> = $empty;
            fn method(&self) -> &Method { match *self {} }
            fn target(&self) -> Self::Target<'_> { match *self {} }
        }
        impl ResponseControl for $empty {
            fn status(&self) -> StatusCode { match *self {} }
        }
    };
    (segment $krate:ident::sum::$shape:ident; $r:ident $next:ident;
        $(($ty:ident $value:ident $variant:ident))+) => {
        indexed_control!(segment IndexedRequestControl: RequestControl, $krate::sum::$shape; $r $next;
            $(($ty $value $variant))+);
        indexed_control!(segment IndexedResponseControl: ResponseControl, $krate::sum::$shape; $r $next;
            $(($ty $value $variant))+);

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
        impl<$($ty: RequestControl,)+ $r: FullSum + RequestControl>
            RequestControl for $krate::sum::$shape<$($ty,)+ $r>
        where
            for<'a> $r::Target<'a>: FullSum,
        {
            type Target<'a> = $krate::sum::$shape<$($ty::Target<'a>,)+ $r::Target<'a>> where Self: 'a;
            fn method(&self) -> &Method {
                match self {
                    $(Self::$variant($value) => $value.method(),)+
                    Self::$next(rest) => rest.method(),
                }
            }
            fn target(&self) -> Self::Target<'_> {
                match self {
                    $(Self::$variant($value) => $krate::sum::$shape::$variant($value.target()),)+
                    Self::$next(rest) => $krate::sum::$shape::$next(rest.target()),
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
