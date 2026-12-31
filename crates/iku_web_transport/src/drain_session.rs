//! The WT_DRAIN_SESSION capsule (draft-ietf-webtrans-http3-17 §4.7; the
//! HTTP/2 draft uses the same capsule, §6.13).

use crate::capsule_type::WebTransportCapsuleType;
use core::future::{Ready, ready};
use iku_capsule::{CapsuleHeader, CapsuleType};
use nitori_call::{DirectAccess, IntoReceiverAccess, ReceiverAccess};
use nitori_codec::EncodeOn;
use nitori_io::{Combine, KnownLen, Write};
use sakuya_var_int::VarInt;
use snafu::Snafu;

/// The WT_DRAIN_SESSION capsule: the signal that the application is to end
/// the session as soon as it can (HTTP/3 §4.7).
///
/// The capsule has no value, so there is nothing to read or write after its
/// header: it is read as a [`CapsuleHeader`] that [`DrainSession::from_header`]
/// accepts, and written as the header of [`DrainSession::header`] alone.
/// As a payload of [`iku_capsule::Capsule`], [`KnownLen`] returns zero and
/// [`EncodeOn`] returns the identity report without touching the sink.
/// After sending or receiving it an endpoint may go on using the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DrainSession;

impl DrainSession {
    /// The header of the capsule: type 0x78ae and length 0, each in its
    /// shortest encoding.
    pub fn header() -> CapsuleHeader {
        CapsuleHeader::new(
            WebTransportCapsuleType::DrainSession.capsule_type(),
            VarInt::ZERO,
        )
    }

    /// The capsule that `header` is the header of. Pass
    /// [`CapsuleHeader::without_metadata`] to keep the received header.
    ///
    /// # Errors
    ///
    /// [`DrainSessionHeaderError`] if the type is not WT_DRAIN_SESSION or the
    /// length is not 0 (HTTP/3 §4.7). A receiver treats the capsule as
    /// malformed (RFC 9297 §3.3).
    pub fn from_header(header: CapsuleHeader) -> Result<Self, DrainSessionHeaderError> {
        let capsule_type = header.capsule_type();
        if WebTransportCapsuleType::from_capsule_type(capsule_type)
            != Some(WebTransportCapsuleType::DrainSession)
        {
            return Err(DrainSessionHeaderError::NotDrainSession { capsule_type });
        }
        let length = header.length();
        if length != VarInt::ZERO {
            return Err(DrainSessionHeaderError::NotEmpty {
                source: DrainSessionNotEmptyError { length },
            });
        }
        Ok(Self)
    }
}

impl KnownLen for DrainSession {
    type Length = usize;

    fn known_len(&self) -> usize {
        0
    }
}

impl IntoReceiverAccess for DrainSession {
    type Access = DirectAccess<Self>;

    fn into_receiver_access(self) -> Self::Access {
        DirectAccess(self)
    }
}

impl<'x, S> EncodeOn<&'x mut S> for DrainSession
where
    S: ReceiverAccess<Family: Write<(), Report: Combine>>,
{
    type Output = <S::Family as Write<()>>::Report;
    type Error = !;
    type EncodingOn = Ready<Result<Self::Output, Self::Error>>;

    fn encode_on(self, _: &'x mut S) -> Self::EncodingOn {
        ready(Ok(Self::Output::default()))
    }
}

/// The value of a WT_DRAIN_SESSION capsule is not empty (HTTP/3 §4.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("a WT_DRAIN_SESSION value of {} bytes is not empty", length.get()))]
pub struct DrainSessionNotEmptyError {
    length: VarInt,
}

impl DrainSessionNotEmptyError {
    /// The length of the value, above 0.
    pub const fn length(self) -> VarInt {
        self.length
    }
}

/// A capsule header is not the header of a WT_DRAIN_SESSION capsule
/// (HTTP/3 §4.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
pub enum DrainSessionHeaderError {
    /// The capsule type is not WT_DRAIN_SESSION (0x78ae).
    #[snafu(display("capsule type {capsule_type} is not WT_DRAIN_SESSION (0x78ae)"))]
    NotDrainSession {
        /// The type of the capsule.
        capsule_type: CapsuleType,
    },
    /// The value is not empty.
    #[snafu(display("the value of a WT_DRAIN_SESSION is not empty"))]
    NotEmpty {
        /// Why: the length of the value.
        source: DrainSessionNotEmptyError,
    },
}

#[cfg(test)]
mod tests;
