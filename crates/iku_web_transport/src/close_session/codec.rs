//! Reading and writing the value of a WT_CLOSE_SESSION capsule.

use super::{ApplicationErrorMessage, CloseSession, CloseSessionHeader};
use alloc::{string::String, vec::Vec};
use core::str::Utf8Error;
use nitori_call::{ReceiverAccess, call};
use nitori_codec::EncodeOn;
use nitori_io::{
    Combine, Value,
    adapters::{MapOptions, MappedOptions},
    calls::{ReadBeError, ReadExactError, WriteAllError, WriteBeError},
    error::IncompleteError,
    prelude::*,
};
use snafu::{IntoError, ResultExt, Snafu};

/// Reads the value of a WT_CLOSE_SESSION capsule whose header is `header`
/// (HTTP/3 §6): the 32-bit Application Error Code, then the Application Error
/// Message, which takes up the rest of the value.
///
/// The stream is at the start of the value after decoding the
/// [`iku_capsule::CapsuleHeader`]. The operation reads exactly the
/// value, `4 + header.message_len()` bytes, and not into the next capsule,
/// combining metadata separately for the code and the message. An empty
/// message has the identity metadata. To retain the header's metadata, pass
/// [`CloseSessionHeader::without_metadata`] as the checked header.
///
/// # Errors
///
/// A read failure leaves the stream partway through the code or message,
/// possibly before its first byte. A premature end means a truncated
/// capsule (RFC 9297 §3.3). [`ReadCloseSessionError::MessageNotUtf8`] is
/// reported only after the entire value has been read, at the next capsule
/// boundary. The receiver still resets the stream with H3_MESSAGE_ERROR
/// (HTTP/3 §6).
///
/// If the operation is dropped before it completes, the stream stops
/// at the first unread byte of the value. A caller that may drop it counts the
/// bytes that it takes from the stream itself, for example by reading through
/// a `nitori_io::adapters::ReadLimit`, to know where.
///
/// # Panics
///
/// Only the synchronous methods `sync_read_close_session` and
/// `sync_read_close_session_unpin` require immediate completion. The host
/// and every read through nested adapters must always be ready. The
/// operation waits only for reads. If the first poll returns `Pending`,
/// these methods panic. Bytes already read stay consumed, so restarting
/// at the current position would skip that prefix.
#[call(sync)]
pub async fn read_close_session<F: Read<Metadata: Combine>, A: ReceiverAccess<Family = F>>(
    io: &mut A,
    header: CloseSessionHeader,
) -> Result<CloseSession<F::Metadata>, ReadCloseSessionError<F::Error>> {
    let application_error_code = io
        .read_be::<u32>()
        .await
        .context(read_close_session_error::CodeSnafu)?;
    let message_len = header.message_len();
    let mut bytes = Vec::with_capacity(message_len);
    let metadata = match io.read_exact(&mut bytes, message_len).await {
        Ok(metadata) => metadata,
        // invariant: `read_exact` fails this way only when the destination has
        // less room than `message_len`, and a `Vec` can always take more.
        Err(ReadExactError::InsufficientCapacity { .. }) => {
            unreachable!("a Vec has room for the message")
        }
        Err(ReadExactError::Incomplete { source }) => {
            return Err(read_close_session_error::MessageIncompleteSnafu.into_error(source));
        }
        Err(ReadExactError::Receiver { source, completed }) => {
            return Err(
                read_close_session_error::MessageReceiverSnafu { completed }.into_error(source)
            );
        }
    };
    let text = String::from_utf8(bytes)
        .map_err(|error| error.utf8_error())
        .context(read_close_session_error::MessageNotUtf8Snafu)?;
    Ok(CloseSession {
        application_error_code,
        // The header checked the length, and the text is that many bytes.
        application_error_message: Value {
            value: ApplicationErrorMessage(text),
            metadata,
        },
    })
}

/// The value of a WT_CLOSE_SESSION capsule could not be read (HTTP/3 §6).
#[derive(Debug, Snafu)]
#[snafu(module(read_close_session_error))]
pub enum ReadCloseSessionError<E> {
    /// The Application Error Code could not be read: the stream ended inside
    /// it, or reading failed.
    #[snafu(display("could not read the application error code"))]
    Code {
        /// Why.
        source: ReadBeError<E>,
    },
    /// The stream ended inside the Application Error Message.
    #[snafu(display("the stream ended inside the application error message"))]
    MessageIncomplete {
        /// Why: the bytes that the message needs, and the bytes that were read.
        source: IncompleteError,
    },
    /// Reading the Application Error Message failed.
    #[snafu(display("could not read the application error message"))]
    MessageReceiver {
        /// Why.
        source: E,
        /// The bytes of the message read before the failure.
        completed: usize,
    },
    /// The entire Application Error Message was read but is not UTF-8.
    /// No bytes of the next capsule have been read.
    #[snafu(display("the application error message is not UTF-8"))]
    MessageNotUtf8 {
        /// Where the text stops being UTF-8.
        source: Utf8Error,
    },
}

struct BorrowedOptions<'a, O>(&'a O);

impl<O> MapOptions<()> for BorrowedOptions<'_, O> {
    type Options = O;

    fn map_options<'a>(&'a mut self, _: &'a ()) -> &'a O {
        self.0
    }
}

/// Writes the value of a WT_CLOSE_SESSION capsule (HTTP/3 §6): the 32-bit
/// Application Error Code, then the Application Error Message. Returns the
/// sink's merged report of the bytes written. Each field lends its own
/// write options for all writes of that field.
///
/// First encode the [`iku_capsule::CapsuleHeader`] obtained from
/// [`CloseSession::header`] or retained from the incoming capsule.
///
/// # Errors
///
/// [`WriteCloseSessionValueError`] if writing fails. The bytes written before
/// are not taken back.
///
/// # Panics
///
/// Only the synchronous methods `sync_write_close_session_value` and
/// `sync_write_close_session_value_unpin` require immediate completion.
/// The host and every write through nested adapters must always be ready.
/// The operation waits only for writes. If the first poll returns `Pending`,
/// these methods panic. Bytes already written stay in the sink, so
/// restarting the value would duplicate that prefix.
#[call(sync)]
pub async fn write_close_session_value<
    F: Write<O, Report: Combine>,
    A: ReceiverAccess<Family = F>,
    O,
>(
    io: &mut A,
    close_session: &CloseSession<O>,
) -> Result<F::Report, WriteCloseSessionValueError<F::Error>> {
    let code = MappedOptions::new(
        &mut *io,
        BorrowedOptions(&close_session.application_error_code.metadata),
    )
    .write_be(close_session.application_error_code(), ())
    .await
    .context(write_close_session_value_error::CodeSnafu)?;
    let message = MappedOptions::new(
        io,
        BorrowedOptions(&close_session.application_error_message.metadata),
    )
    .write_all(
        close_session
            .application_error_message()
            .as_str()
            .as_bytes(),
        (),
    )
    .await
    .context(write_close_session_value_error::MessageSnafu)?;
    Ok(code.combine(message))
}

impl<'x, S, O> EncodeOn<&'x mut S> for CloseSession<O>
where
    S: ReceiverAccess<Family: Write<O, Report: Combine>>,
{
    type Output = <S::Family as Write<O>>::Report;
    type Error = WriteCloseSessionValueError<<S::Family as Write<O>>::Error>;
    type EncodingOn = impl Future<Output = Result<Self::Output, Self::Error>>;

    fn encode_on(self, io: &'x mut S) -> Self::EncodingOn {
        async move { write_close_session_value(io, &self).await }
    }
}

/// The value of a WT_CLOSE_SESSION capsule could not be written.
#[derive(Debug, Snafu)]
#[snafu(module(write_close_session_value_error))]
pub enum WriteCloseSessionValueError<E> {
    /// The Application Error Code could not be written.
    #[snafu(display("could not write the application error code"))]
    Code {
        /// Why.
        source: WriteBeError<E>,
    },
    /// The Application Error Message could not be written.
    #[snafu(display("could not write the application error message"))]
    Message {
        /// Why.
        source: WriteAllError<E>,
    },
}
