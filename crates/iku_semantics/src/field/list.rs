//! The members of a list-based field value (RFC 9110 §5.6.1).
//!
//! A list-based field is written `#element`: members separated by commas
//! with optional whitespace, where a recipient ignores empty members
//! (§5.6.1.2). A comma inside a quoted string (§5.6.4) does not separate
//! members. Use [`FieldSection::get_all`](super::FieldSection::get_all) to
//! read all lines of a field in order (§5.3).
//!
//! Use this scanner only when the field grammar makes every comma outside
//! quoted strings a separator. For example, `Via` (§7.6.3) needs its own
//! parser because a comment (§5.6.5) can contain a comma.

use super::FieldValue;
use crate::chars::is_whitespace;
use bytes::{Buf, buf::Take};
use core::ops::Range;
use nitori_bytes::AsBuf;

/// The non-empty members of one list-based field value, without the
/// whitespace around them.
///
/// The members are not checked against the grammar of any field: a member
/// with an unterminated quoted string runs to the end of the value, and the
/// field that reads it rejects it.
pub fn members(value: &[u8]) -> Members<'_> {
    Members { rest: value }
}

/// The iterator of [`members`].
#[derive(Clone, Debug)]
pub struct Members<'a> {
    rest: &'a [u8],
}

impl<'a> Iterator for Members<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        let bytes = self.rest;
        next_member(&mut self.rest).map(|range| &bytes[range])
    }
}

/// Visit non-empty members in line order without coalescing chunks.
/// The field parser supplies the lines to interpret as a list.
pub(crate) fn try_for_each_member_buf<'a, D: AsBuf + 'a, E>(
    values: impl IntoIterator<Item = &'a FieldValue<D>>,
    mut visit: impl FnMut(Take<&mut D::Buf<'a>>) -> Result<(), E>,
) -> Result<(), E> {
    for value in values {
        // Scan and read independently. A visitor can leave bytes unread,
        // so catch up to the scanner before starting the next member.
        let mut scan = value.as_buf();
        let mut reader = value.as_buf();
        while let Some(range) = next_member(&mut scan) {
            reader.advance(range.start);
            visit((&mut reader).take(range.len()))?;
            reader.advance(reader.remaining() - scan.remaining());
        }
    }
    Ok(())
}

/// Consume through the next unquoted comma or the end of the value. Return
/// the trimmed, non-empty member's range relative to the incoming cursor.
fn next_member(buf: &mut impl Buf) -> Option<Range<usize>> {
    enum State {
        Unquoted,
        Quoted,
        Escaped,
    }
    let mut state = State::Unquoted;
    let mut start = None;
    let mut end = 0;
    let mut offset = 0;
    while buf.has_remaining() {
        let chunk = buf.chunk();
        for (index, &byte) in chunk.iter().enumerate() {
            let position = offset + index;
            if matches!(state, State::Unquoted) && byte == b',' {
                if let Some(start) = start {
                    buf.advance(index + 1);
                    return Some(start..end);
                }
                continue;
            }
            state = match (state, byte) {
                (State::Unquoted, b'"') => State::Quoted,
                (State::Quoted, b'"') => State::Unquoted,
                (State::Quoted, b'\\') => State::Escaped,
                (State::Escaped, _) => State::Quoted,
                (state, _) => state,
            };
            if !is_whitespace(byte) {
                start.get_or_insert(position);
                end = position + 1;
            }
        }
        offset += chunk.len();
        buf.advance(chunk.len());
    }
    start.map(|start| start..end)
}

#[cfg(test)]
mod tests;
