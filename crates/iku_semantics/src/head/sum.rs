//! Forward control-data access without erasing the active alternative.

use super::{IntoPlain, RequestControl, ResponseControl};
use crate::{method::Method, status::StatusCode};
use nitori_hetero::sum::{FullSum, for_sum_shapes};

macro_rules! control {
    (empty $empty:path) => {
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
