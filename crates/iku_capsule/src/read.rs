//! Reading capsules from a data stream (RFC 9297 §3.2, §3.3).

use crate::capsule_type::{CapsuleHeader, CapsuleType};
use core::num::NonZeroUsize;
use nitori_call::{ReceiverAccess, call};
use nitori_codec::Decode as _;
use nitori_io::{Combine, Value, adapters::ReadLimit, prelude::*};
use sakuya_var_int::{VarInt, VarIntField, stream::ReadVarIntError};
use snafu::{ResultExt, Snafu};

/// Reads the header of the next capsule: `None` when the stream ends before
/// it, between two capsules.
///
/// The header keeps the widths of the encodings it was read from. Each field
/// combines the metadata of its own bytes in order. The value follows.
/// Wrap the stream with
/// [`CapsuleHeader::value_limit`] to read up to the end of the value, or
/// drop the value with [`skip_capsule_value`].
///
/// A stream that ends inside the header is a truncated capsule, which the
/// recipient treats as a malformed or incomplete message (RFC 9297 §3.3);
/// the error then holds [`nitori_io::error::IncompleteError`].
///
/// Keep polling the same future across `Pending`. Dropping it discards
/// any partial header without putting the bytes back. A new call starts
/// at the current stream position and cannot resume that header.
#[call(sync)]
pub async fn read_capsule_header<F: Read<Metadata: Combine>, A: ReceiverAccess<Family = F>>(
    io: &mut A,
) -> Result<Option<CapsuleHeader<F::Metadata>>, ReadCapsuleHeaderError<F::Error>> {
    let capsule_type = match io
        .decode::<Value<VarIntField<CapsuleType>, F::Metadata>>()
        .await
    {
        Ok(capsule_type) => capsule_type,
        // The stream ended before the first byte of the header.
        Err(error) if error.is_incomplete() && error.completed() == 0 => return Ok(None),
        Err(source) => return Err(ReadCapsuleHeaderError::Type { source }),
    };
    let length = io
        .decode::<Value<VarIntField<VarInt>, F::Metadata>>()
        .await
        .context(LengthSnafu)?;
    Ok(Some(CapsuleHeader {
        capsule_type,
        length,
    }))
}

/// The header of a capsule could not be read (RFC 9297 §3.2).
#[derive(Debug, Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum ReadCapsuleHeaderError<E> {
    /// The Capsule Type could not be read: the stream ended inside it, or
    /// reading failed.
    #[snafu(display("could not read the capsule type"))]
    Type {
        /// Why.
        source: ReadVarIntError<E>,
    },
    /// The Capsule Length could not be read: the stream ended before or
    /// inside it, or reading failed.
    #[snafu(display("could not read the capsule length"))]
    Length {
        /// Why.
        source: ReadVarIntError<E>,
    },
}

impl<M, T> CapsuleHeader<M, T> {
    /// Wraps `io` with the capsule value's length as its read quota.
    /// `header.value_limit(&mut *io)` borrows the stream and stops reads at
    /// the end of the value, before the next capsule.
    ///
    /// The quota left afterwards, from [`ReadLimit::quota`] or
    /// [`ReadLimit::into_parts`], is the number of unread bytes in the value.
    /// A recipient that parses a capsule type it knows
    /// treats bytes left after the fields that the type defines as a
    /// malformed capsule (RFC 9297 §3.3); only a capsule that is dropped
    /// whole, such as one of an unknown type, has its rest skipped with
    /// [`skip_capsule_value`].
    pub fn value_limit<IO>(&self, io: IO) -> ReadLimit<IO, u64> {
        ReadLimit::new(io, self.length().get())
    }
}

/// Reads `length` bytes and drops them, without holding them: the value of a
/// capsule that is dropped (RFC 9297 §3.2: a capsule of an unknown type; §3.5:
/// a DATAGRAM that is too long), or what is left of such a value after
/// reading part of it. Bytes left after the fields of a capsule type that
/// the recipient knows make the capsule malformed (§3.3) and are not for
/// skipping.
///
/// The length is a `u64`, so a value longer than memory sizes on a 32-bit
/// target is dropped like any other. Each read asks for at most 16 KiB, so
/// the length that the peer states never becomes the size of one request.
///
/// # Progress and cancellation
///
/// The same future keeps its remaining count across `Pending`. Dropping
/// it loses that count and returns no [`SkipProgress`]. Bytes already
/// consumed stay consumed. To allow cancellation, keep an outer
/// [`CapsuleHeader::value_limit`] or [`crate::CapsulePayload`] and borrow it
/// for the skip. After cancellation, skip only the [quota](ReadLimit::quota)
/// or [payload bytes](crate::CapsulePayload::remaining) still left. Repeating
/// the original length on the unbounded stream could consume the next header.
///
/// # Errors
///
/// [`SkipCapsuleValueError::Incomplete`] if the stream ends first: a
/// truncated capsule (§3.3). [`SkipCapsuleValueError::Receiver`] if reading
/// fails. Both report progress for this call only. If the receiver error
/// is recoverable, resume with `error.length() - error.completed()` bytes.
#[call(sync)]
pub async fn skip_capsule_value<F: ReadChunk, A: ReceiverAccess<Family = F>>(
    io: &mut A,
    length: u64,
) -> Result<(), SkipCapsuleValueError<F::Error>> {
    let mut value = ReadLimit::new(io, length);
    while *value.quota() != 0 {
        match value.read_chunk(SKIP_CHUNK_MAXIMUM).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                let progress = SkipProgress::from_checked(length, length - *value.quota());
                return IncompleteSnafu { progress }.fail();
            }
            Err(source) => {
                let progress = SkipProgress::from_checked(length, length - *value.quota());
                return Err(SkipCapsuleValueError::Receiver { source, progress });
            }
        }
    }
    Ok(())
}

/// The largest number of bytes that [`skip_capsule_value`] asks for at once.
const SKIP_CHUNK_MAXIMUM: NonZeroUsize = NonZeroUsize::new(16 * 1024).unwrap();

/// How far [`skip_capsule_value`] got before it failed: `completed < length`.
///
/// The counts are `u64`, as the length of a capsule is, rather than the
/// `usize` of `nitori_io::error::IncompleteError`, which does not hold every
/// length on a 32-bit target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkipProgress {
    length: u64,
    completed: u64,
}

impl SkipProgress {
    /// Checks that `completed < length` and builds a progress value.
    ///
    /// # Errors
    ///
    /// [`InvalidSkipProgressError`] if `completed >= length`.
    pub const fn new(length: u64, completed: u64) -> Result<Self, InvalidSkipProgressError> {
        if completed < length {
            Ok(Self { length, completed })
        } else {
            Err(InvalidSkipProgressError { length, completed })
        }
    }

    fn from_checked(length: u64, completed: u64) -> Self {
        debug_assert!(completed < length);
        Self { length, completed }
    }

    /// The bytes to drop.
    pub const fn length(self) -> u64 {
        self.length
    }

    /// The bytes dropped before the failure, fewer than `length`.
    pub const fn completed(self) -> u64 {
        self.completed
    }
}

/// A skip progress value had `completed >= length`.
///
/// It is constructed only when [`SkipProgress::new`] fails, so `completed` is
/// never less than `length`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("skip progress {completed} is not less than length {length}"))]
pub struct InvalidSkipProgressError {
    length: u64,
    completed: u64,
}

impl InvalidSkipProgressError {
    /// The bytes to drop.
    pub const fn length(self) -> u64 {
        self.length
    }

    /// The completed byte count, at least `length`.
    pub const fn completed(self) -> u64 {
        self.completed
    }
}

/// The value of a capsule could not be read to the end to drop it (RFC 9297
/// §3.2).
///
/// Each variant carries a [`SkipProgress`] with `completed < length`.
#[derive(Debug, Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum SkipCapsuleValueError<E> {
    /// The stream ended after [`Self::completed`] of the [`Self::length`] bytes:
    /// the capsule is truncated (§3.3).
    #[snafu(display(
        "the stream ended after {} of {} bytes of a capsule value",
        progress.completed(),
        progress.length(),
    ))]
    Incomplete {
        /// How far skipping got before the stream ended.
        progress: SkipProgress,
    },
    /// Reading failed after [`Self::completed`] of the [`Self::length`] bytes.
    #[snafu(display(
        "reading failed after {} of {} bytes of a capsule value",
        progress.completed(),
        progress.length(),
    ))]
    Receiver {
        /// The receiver's error.
        source: E,
        /// How far skipping got before reading failed.
        progress: SkipProgress,
    },
}

impl<E> SkipCapsuleValueError<E> {
    /// How far skipping got before the failure.
    pub const fn progress(&self) -> SkipProgress {
        match self {
            Self::Incomplete { progress } | Self::Receiver { progress, .. } => *progress,
        }
    }

    /// The bytes to drop.
    pub const fn length(&self) -> u64 {
        self.progress().length()
    }

    /// The bytes dropped before the failure, fewer than `length`.
    pub const fn completed(&self) -> u64 {
        self.progress().completed()
    }
}

#[cfg(test)]
mod tests;
