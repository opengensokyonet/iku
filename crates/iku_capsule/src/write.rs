//! Writing capsules to a data stream (RFC 9297 §3.2).

use crate::capsule_type::CapsuleHeader;
use bytes::BufMut;
use nitori_call::{ReceiverAccess, call};
use nitori_io::{Combine, calls::WriteAllError, prelude::*};
use sakuya_var_int::{VarInt, codec::write_var_int_field};
use snafu::{ResultExt, Snafu};

/// Writes the header of a capsule: its type and length, each in the width
/// that the header holds, so a header that was read is written back as it
/// was. The value follows, written by the caller. Returns the sink's merged
/// report of the bytes written. Each field uses its own write options.
/// On failure, progress counts bytes from the start of the header.
#[call(sync)]
pub async fn write_capsule_header<
    F: Write<O, Report: Combine>,
    A: ReceiverAccess<Family = F>,
    O,
>(
    io: &mut A,
    header: CapsuleHeader<O>,
) -> Result<F::Report, WriteCapsuleHeaderError<F::Error>> {
    encode_header(io, header).await
}

/// The single header encoder used both by the header call and by
/// `EncodeOn` for headers with an application-chosen type representation.
pub(crate) async fn encode_header<
    F: Write<O, Report: Combine>,
    A: ReceiverAccess<Family = F>,
    O,
    T: Copy + Into<VarInt> + TryFrom<VarInt>,
>(
    io: &mut A,
    header: CapsuleHeader<O, T>,
) -> Result<F::Report, WriteCapsuleHeaderError<F::Error>> {
    let mut bytes = [0u8; 2 * VarInt::MAX_ENCODED_LEN];
    let capacity = bytes.len();
    let mut rest = &mut bytes[..];
    // invariant: each encoding takes at most `VarInt::MAX_ENCODED_LEN`
    // bytes, so both fit.
    write_var_int_field(&mut rest, header.capsule_type_field());
    let type_len = capacity - rest.remaining_mut();
    write_var_int_field(&mut rest, header.length_field());
    let encoded_len = capacity - rest.remaining_mut();
    let (kind, length) = bytes[..encoded_len].split_at(type_len);
    let first = io
        .write_all(kind, header.capsule_type.metadata)
        .await
        .context(WriteCapsuleHeaderSnafu)?;
    let second = io
        .write_all(length, header.length.metadata)
        .await
        .map_err(|mut error| {
            match &mut error {
                WriteAllError::WriteZero { source } => source.completed += type_len,
                WriteAllError::Receiver { completed, .. } => *completed += type_len,
            }
            error
        })
        .context(WriteCapsuleHeaderSnafu)?;
    Ok(first.combine(second))
}

/// The header of a capsule could not be written.
#[derive(Debug, Snafu)]
#[snafu(display("could not write the capsule header"))]
pub struct WriteCapsuleHeaderError<E> {
    source: WriteAllError<E>,
}

impl<E> WriteCapsuleHeaderError<E> {
    /// Why.
    pub fn write_error(&self) -> &WriteAllError<E> {
        &self.source
    }
}

#[cfg(test)]
mod tests;
