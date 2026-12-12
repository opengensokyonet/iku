//! Request and response heads (RFC 9110 §6).
//!
//! Each head contains checked control data and an ordered field section.
//! The selected HTTP parts determine the control data, including which
//! request targets can occur. A head does not include content or trailers.
//!
//! The heads delegate [`SetField`] and [`AppendMember`] to the field section.
//! Editing `Host` leaves the request target and its indexing policies intact.
//! The HTTP version must handle any discrepancy when writing the request.

mod http;
mod indexing;
mod plain;
mod response;
mod sum;

pub use http::{
    Asterisk, AsteriskIndexing, AsteriskRequests, Connect, ConnectIndexing, ConnectRequests,
    HttpRequestControl, HttpRequests, IndexedAsterisk, IndexedAsteriskRequests, IndexedConnect,
    IndexedConnectRequests, IndexedHttpRequestControl, IndexedStandard, IndexedStandardRequests,
    RequestControlError, Standard, StandardIndexing, StandardRequests,
};
pub use indexing::{IndexedRequestControl, IndexedResponseControl, IntoOwnedIndexing};
pub use plain::{IntoPlain, PlainHeadError};
pub use response::{IndexedResponses, ResponseControl, Responses};

use crate::field::{
    AppendMember, Field, FieldDefinition, FieldSection, MemberField, ReadField, SetField,
};
use crate::method::Method;
use crate::status::StatusCode;
use core::fmt;
use nitori_bytes::AsBuf;

/// The control data and field line types selected for a pair of HTTP heads.
pub trait HeadTypes {
    /// The control data of a request.
    type RequestControl: RequestControl;
    /// The control data of a response.
    type ResponseControl: ResponseControl;
    /// One ordinary field line, with its name and value storage.
    type FieldLine: Field;
}

/// Head types with compression metadata and their corresponding plain types.
pub trait IndexedHeadTypes: HeadTypes {
    /// The same HTTP parts and storage without indexing policies.
    type Plain: HeadTypes;
}

/// The method and target of a request, including extension-defined forms.
pub trait RequestControl {
    /// The byte storage used by the request method.
    type MethodData: AsBuf;

    /// A borrowed view of the target, selected by the active request form.
    type Target<'a>
    where
        Self: 'a;

    /// The request method.
    fn method(&self) -> &Method<Self::MethodData>;

    /// The request target.
    fn target(&self) -> Self::Target<'_>;
}

/// A request's control data and ordinary header fields.
pub struct RequestHead<T: HeadTypes> {
    /// The checked control data of the active request form.
    pub control: T::RequestControl,
    /// The header section, excluding pseudo-header fields.
    pub fields: FieldSection<T::FieldLine>,
}

/// A response's control data and ordinary header fields.
pub struct ResponseHead<T: HeadTypes> {
    /// The response control data.
    pub control: T::ResponseControl,
    /// The header section, excluding pseudo-header fields.
    pub fields: FieldSection<T::FieldLine>,
}

impl<T: HeadTypes> RequestHead<T> {
    /// The method of the active request form.
    pub fn method(&self) -> &Method<<T::RequestControl as RequestControl>::MethodData> {
        RequestControl::method(self)
    }

    /// The target of the active request form.
    pub fn target(&self) -> <T::RequestControl as RequestControl>::Target<'_> {
        RequestControl::target(self)
    }
}

impl<T: HeadTypes> RequestControl for RequestHead<T> {
    type MethodData = <T::RequestControl as RequestControl>::MethodData;
    type Target<'a>
        = <T::RequestControl as RequestControl>::Target<'a>
    where
        Self: 'a;

    fn method(&self) -> &Method<Self::MethodData> {
        self.control.method()
    }

    fn target(&self) -> Self::Target<'_> {
        self.control.target()
    }
}

impl<T: HeadTypes> ResponseHead<T> {
    /// The response status code.
    pub fn status(&self) -> StatusCode {
        ResponseControl::status(self)
    }
}

impl<T: HeadTypes> ResponseControl for ResponseHead<T> {
    fn status(&self) -> StatusCode {
        self.control.status()
    }
}

// The bounds concern the stored values only. The type that selects them
// need not be cloneable, comparable or even inhabited.
macro_rules! head {
    ($head:ident, $control:ident) => {
        impl<T: HeadTypes> $head<T> {
            /// The header section.
            pub fn fields(&self) -> &FieldSection<T::FieldLine> {
                &self.fields
            }

            /// The header section, to change.
            pub fn fields_mut(&mut self) -> &mut FieldSection<T::FieldLine> {
                &mut self.fields
            }
        }

        impl<T: HeadTypes, F: FieldDefinition> ReadField<F> for $head<T>
        where
            FieldSection<T::FieldLine>: ReadField<F>,
        {
            type Data<'a>
                = <FieldSection<T::FieldLine> as ReadField<F>>::Data<'a>
            where
                Self: 'a;
            type Output<'a>
                = <FieldSection<T::FieldLine> as ReadField<F>>::Output<'a>
            where
                Self: 'a;

            fn read_field(&self, key: F) -> Result<Option<Self::Output<'_>>, F::Error> {
                self.fields.read_field(key)
            }
        }

        impl<T: HeadTypes, F: FieldDefinition, D: AsBuf> SetField<F, D> for $head<T>
        where
            FieldSection<T::FieldLine>: SetField<F, D>,
        {
            type Error = <FieldSection<T::FieldLine> as SetField<F, D>>::Error;

            fn set_field(&mut self, key: F, value: F::Value<D>) -> Result<(), Self::Error> {
                self.fields.set_field(key, value)
            }
        }

        impl<T: HeadTypes, F: MemberField, D: AsBuf> AppendMember<F, D> for $head<T>
        where
            FieldSection<T::FieldLine>: AppendMember<F, D>,
        {
            type Error = <FieldSection<T::FieldLine> as AppendMember<F, D>>::Error;

            fn append_member(&mut self, key: F, member: F::Member<D>) -> Result<(), Self::Error> {
                self.fields.append_member(key, member)
            }
        }

        impl<T: HeadTypes> Clone for $head<T>
        where
            T::$control: Clone,
            T::FieldLine: Clone,
        {
            fn clone(&self) -> Self {
                Self {
                    control: self.control.clone(),
                    fields: self.fields.clone(),
                }
            }
        }

        impl<T: HeadTypes> fmt::Debug for $head<T>
        where
            T::$control: fmt::Debug,
            T::FieldLine: fmt::Debug,
        {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($head))
                    .field("control", &self.control)
                    .field("fields", &self.fields)
                    .finish()
            }
        }

        impl<T: HeadTypes> PartialEq for $head<T>
        where
            T::$control: PartialEq,
            T::FieldLine: PartialEq,
        {
            fn eq(&self, other: &Self) -> bool {
                self.control == other.control && self.fields == other.fields
            }
        }

        impl<T: HeadTypes> Eq for $head<T>
        where
            T::$control: Eq,
            T::FieldLine: Eq,
        {
        }
    };
}

head!(RequestHead, RequestControl);
head!(ResponseHead, ResponseControl);

#[cfg(test)]
mod tests;
