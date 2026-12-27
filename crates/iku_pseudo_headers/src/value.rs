//! Synchronous parsing of a complete pseudo-header value.

use crate::Path;
use bytes::Buf;
use core::error::Error;
use iku_semantics::{
    method::{Method, MethodError},
    protocol::{Protocol, ProtocolError},
    status::{ParseStatusCodeError, StatusCode},
};
use iku_uri::{Authority, AuthorityError, PathAndQuery, PathAndQueryError, Scheme, SchemeError};
use nitori_bytes::AsBuf;

/// Parses the complete storage of one pseudo-header by value.
///
/// Implement this for a custom [`PseudoHeader::Value`](crate::PseudoHeader::Value)
/// to collect it with [`read_field`](crate::PseudoHeaderCollector::read_field).
/// Several markers can use the same parser without sharing a slot.
pub trait ParsePseudoHeaderValue<D: AsBuf>: Sized {
    /// The syntax error for this value.
    type Error: Error + 'static;

    /// Checks the entire value and may retain its storage.
    ///
    /// # Errors
    ///
    /// Returns the value's syntax error if any part of `data` is invalid.
    fn parse_value(data: D) -> Result<Self, Self::Error>;
}

macro_rules! parse_value {
    ($value:ident, $error:ty, $constructor:ident) => {
        impl<D: AsBuf> ParsePseudoHeaderValue<D> for $value<D> {
            type Error = $error;

            fn parse_value(data: D) -> Result<Self, Self::Error> {
                Self::$constructor(data)
            }
        }
    };
}

parse_value!(Method, MethodError, new);
parse_value!(Protocol, ProtocolError, new);
parse_value!(Scheme, SchemeError, new);
parse_value!(Authority, AuthorityError, from_data);
parse_value!(PathAndQuery, PathAndQueryError, new);
parse_value!(Path, PathAndQueryError, new);

impl<D: AsBuf> ParsePseudoHeaderValue<D> for StatusCode {
    type Error = ParseStatusCodeError;

    fn parse_value(data: D) -> Result<Self, Self::Error> {
        let mut input = data.as_buf();
        let mut digits = [0; 3];
        if input.remaining() != digits.len() {
            return Err(ParseStatusCodeError::NotThreeDigits);
        }
        input.copy_to_slice(&mut digits);
        Self::parse(&digits)
    }
}
