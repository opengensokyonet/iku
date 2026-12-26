//! Byte sequences (RFC 9651 §3.3.5).

use crate::base64;
use crate::syntax::{Parser, SyntaxError, UnclosedByteSequenceSnafu};
use alloc::vec::Vec;
use bytes::Bytes;
use nitori_bytes::AsBuf;

/// Parses a byte sequence (§4.2.7); the parser is at `:`.
pub(crate) fn parse(parser: &mut Parser<'_, impl AsBuf>) -> Result<Bytes, SyntaxError> {
    let open = parser.index();
    parser.advance();
    // A missing terminator takes precedence over any base64 error.
    parser.advance_while(|byte| byte != b':');
    if parser.is_empty() {
        return UnclosedByteSequenceSnafu { index: open }.fail();
    }
    let decoded = base64::decode(parser.range(open + 1..parser.index()), open)?;
    parser.advance();
    Ok(Bytes::from(decoded))
}

/// Writes `:`, the bytes in base64 with padding, and `:` (§4.1.8).
pub(crate) fn serialize(bytes: &[u8], out: &mut Vec<u8>) {
    out.push(b':');
    base64::encode(bytes, out);
    out.push(b':');
}
