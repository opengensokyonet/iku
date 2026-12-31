//! The WT_CLOSE_SESSION capsule (draft-ietf-webtrans-http3-17 §6; the
//! HTTP/2 draft uses the same capsule, §6.12).

use crate::capsule_type::WebTransportCapsuleType;
use alloc::string::String;
use iku_capsule::{CapsuleHeader, CapsuleType};
use nitori_call::{DirectAccess, IntoReceiverAccess};
use nitori_io::{KnownLen, Value};
use sakuya_var_int::VarInt;
use snafu::Snafu;

mod codec;

pub use codec::{
    ReadCloseSession, ReadCloseSessionError, ReadCloseSessionExt, WriteCloseSessionValue,
    WriteCloseSessionValueError, WriteCloseSessionValueExt, read_close_session,
    write_close_session_value,
};

/// Host methods for [`read_close_session`].
///
/// # Panics
///
/// The `sync_*` methods require an always-ready host and read adapters.
/// They panic on `Pending` and leave any bytes already read consumed.
pub use codec::ReadCloseSessionHostExt;

/// Host methods for [`write_close_session_value`].
///
/// # Panics
///
/// The `sync_*` methods require an always-ready host and write adapters.
/// They panic on `Pending` and leave any bytes already written in the sink.
pub use codec::WriteCloseSessionValueHostExt;

/// The bytes of the Application Error Code at the start of the value.
const ERROR_CODE_LEN: u32 = 4;

/// The Application Error Message of a WT_CLOSE_SESSION capsule: UTF-8 text of
/// at most [`ApplicationErrorMessage::MAX_LEN`] bytes (HTTP/3 §6).
///
/// A sender that cuts a message down to the limit does so at a character
/// boundary; a [`String`] already is whole characters.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ApplicationErrorMessage(String);

impl ApplicationErrorMessage {
    /// The most bytes that a message has.
    pub const MAX_LEN: usize = 1024;

    /// The message `text`.
    ///
    /// # Errors
    ///
    /// [`ApplicationErrorMessageTooLongError`] if `text` is more than
    /// [`ApplicationErrorMessage::MAX_LEN`] bytes.
    pub fn new(text: String) -> Result<Self, ApplicationErrorMessageTooLongError> {
        if text.len() > Self::MAX_LEN {
            return Err(ApplicationErrorMessageTooLongError {
                length: u64::try_from(text.len()).unwrap_or(u64::MAX),
            });
        }
        Ok(Self(text))
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The text.
    pub fn into_string(self) -> String {
        self.0
    }

    /// The length in bytes, at most [`ApplicationErrorMessage::MAX_LEN`].
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the message is empty.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// An Application Error Message is more than 1024 bytes (HTTP/3 §6). A
/// receiver resets the CONNECT stream with H3_MESSAGE_ERROR (HTTP/2 §6.12: a
/// session error of type WT_ERROR). A sender meets it too, when
/// [`ApplicationErrorMessage::new`] is given text that is too long.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display(
    "the application error message is {length} bytes, above the limit of {} bytes",
    ApplicationErrorMessage::MAX_LEN
))]
pub struct ApplicationErrorMessageTooLongError {
    length: u64,
}

impl ApplicationErrorMessageTooLongError {
    /// The length of the message in bytes, above
    /// [`ApplicationErrorMessage::MAX_LEN`].
    pub const fn length(self) -> u64 {
        self.length
    }
}

/// The value of a WT_CLOSE_SESSION capsule is shorter than the 4 bytes of the
/// Application Error Code (HTTP/3 §6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display(
    "a WT_CLOSE_SESSION value of {} bytes cannot hold the 4 bytes of the application error code",
    length.get()
))]
pub struct CloseSessionTooShortError {
    length: VarInt,
}

impl CloseSessionTooShortError {
    /// The length of the value, 0 to 3.
    pub const fn length(self) -> VarInt {
        self.length
    }
}

/// The header of a WT_CLOSE_SESSION capsule whose length can hold a value:
/// the Application Error Code and a message that is not too long.
///
/// The capsule header says how long the value is, and the value is the
/// 4 bytes of the code and the message, which takes up the rest. This is
/// that header, checked before the value is read: [`read_close_session`]
/// takes it, so it never reads more than the limit allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CloseSessionHeader<M = ()> {
    header: CapsuleHeader<CapsuleType, M>,
    message_len: usize,
}

impl<M> CloseSessionHeader<M> {
    /// Checks that `header` is the header of a WT_CLOSE_SESSION capsule whose
    /// value can be one.
    ///
    /// # Errors
    ///
    /// [`CloseSessionHeaderError`] for the first rule that the header breaks,
    /// in the order of its variants. A receiver treats the capsule as
    /// malformed (RFC 9297 §3.3), and for a message that is too long resets
    /// the stream with H3_MESSAGE_ERROR (HTTP/3 §6).
    pub fn new(header: CapsuleHeader<CapsuleType, M>) -> Result<Self, CloseSessionHeaderError> {
        let capsule_type = header.capsule_type();
        if WebTransportCapsuleType::from_capsule_type(capsule_type)
            != Some(WebTransportCapsuleType::CloseSession)
        {
            return Err(CloseSessionHeaderError::NotCloseSession { capsule_type });
        }
        let length = header.length();
        let Some(message_len) = length.get().checked_sub(u64::from(ERROR_CODE_LEN)) else {
            return Err(CloseSessionHeaderError::TooShort {
                source: CloseSessionTooShortError { length },
            });
        };
        let message_len = match usize::try_from(message_len) {
            Ok(message_len) if message_len <= ApplicationErrorMessage::MAX_LEN => message_len,
            _ => {
                return Err(CloseSessionHeaderError::MessageTooLong {
                    source: ApplicationErrorMessageTooLongError {
                        length: message_len,
                    },
                });
            }
        };
        Ok(Self {
            header,
            message_len,
        })
    }

    /// Returns the original header, moving both fields and their metadata.
    pub fn capsule_header(self) -> CapsuleHeader<CapsuleType, M> {
        self.header
    }

    /// Copies the checked header with the same widths and message length.
    /// Pass this copy to [`read_close_session`] to keep the original metadata.
    pub const fn without_metadata(&self) -> CloseSessionHeader {
        CloseSessionHeader {
            header: self.header.without_metadata(),
            message_len: self.message_len,
        }
    }

    /// The length of the Application Error Message in bytes: the length of
    /// the value less the code. At most [`ApplicationErrorMessage::MAX_LEN`].
    pub const fn message_len(&self) -> usize {
        self.message_len
    }
}

/// A capsule header is not the header of a WT_CLOSE_SESSION capsule that can
/// be read (HTTP/3 §6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
pub enum CloseSessionHeaderError {
    /// The capsule type is not WT_CLOSE_SESSION (0x2843).
    #[snafu(display("capsule type {capsule_type} is not WT_CLOSE_SESSION (0x2843)"))]
    NotCloseSession {
        /// The type of the capsule.
        capsule_type: CapsuleType,
    },
    /// The value is shorter than the 4 bytes of the Application Error Code.
    #[snafu(display("the value of a WT_CLOSE_SESSION is too short"))]
    TooShort {
        /// Why: the length of the value.
        source: CloseSessionTooShortError,
    },
    /// The message, the value less the code, is longer than the limit.
    #[snafu(display("the application error message of a WT_CLOSE_SESSION is too long"))]
    MessageTooLong {
        /// Why: the length, and the limit.
        source: ApplicationErrorMessageTooLongError,
    },
}

/// The value of a WT_CLOSE_SESSION capsule: the application's error code and
/// message for ending the session (HTTP/3 §6).
///
/// [`KnownLen`] and [`EncodeOn`](nitori_codec::EncodeOn) cover only the value.
/// Use [`iku_capsule::Capsule::new`] to include the type and length.
/// Encoding uses each field’s metadata as its write options and combines
/// the two reports in wire order, as [`write_close_session_value`] does.
///
/// A session that ends without the capsule, by closing the CONNECT stream,
/// is the same as one with code 0 and an empty message (§6); the receiver
/// makes that equivalence, not this type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CloseSession<M = ()> {
    /// Application Error Code with its read metadata or write options.
    pub application_error_code: Value<u32, M>,
    /// Application Error Message with its read metadata or write options.
    pub application_error_message: Value<ApplicationErrorMessage, M>,
}

impl CloseSession {
    /// The value with `application_error_code` and `application_error_message`.
    pub fn new(
        application_error_code: u32,
        application_error_message: ApplicationErrorMessage,
    ) -> Self {
        Self {
            application_error_code: Value {
                value: application_error_code,
                metadata: (),
            },
            application_error_message: Value {
                value: application_error_message,
                metadata: (),
            },
        }
    }
}

impl<M> CloseSession<M> {
    /// The Application Error Code, 32 bits.
    pub const fn application_error_code(&self) -> u32 {
        self.application_error_code.value
    }

    /// The Application Error Message.
    pub const fn application_error_message(&self) -> &ApplicationErrorMessage {
        &self.application_error_message.value
    }

    /// The Application Error Message.
    pub fn into_application_error_message(self) -> ApplicationErrorMessage {
        self.application_error_message.value
    }

    /// The header of the capsule that carries this value, with the type and
    /// the length in their shortest encodings; the length is the value's
    /// length, so a caller writes the header, then the value with
    /// [`write_close_session_value`]. This new header has unit metadata.
    /// Keep the received header to preserve its widths and metadata.
    pub fn header(&self) -> CloseSessionHeader {
        let message_len = self.application_error_message().len();
        // Invariant: a message is at most `ApplicationErrorMessage::MAX_LEN`
        // bytes, so the value is at most 1028 bytes.
        let length = VarInt::try_from(self.known_len()).expect("a close value fits in 1028 bytes");
        CloseSessionHeader {
            header: CapsuleHeader::new(
                WebTransportCapsuleType::CloseSession.capsule_type(),
                length,
            ),
            message_len,
        }
    }
}

impl<M> KnownLen for CloseSession<M> {
    type Length = usize;

    fn known_len(&self) -> usize {
        ERROR_CODE_LEN as usize + self.application_error_message().len()
    }
}

impl<M> IntoReceiverAccess for CloseSession<M>
where
    Self: Unpin,
{
    type Access = DirectAccess<Self>;

    fn into_receiver_access(self) -> Self::Access {
        DirectAccess(self)
    }
}

#[cfg(test)]
mod tests;
