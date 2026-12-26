//! Base64 (RFC 4648 §4), as byte sequences use it (RFC 9651 §3.3.5).

use crate::syntax::{
    InvalidBase64CharacterSnafu, InvalidBase64LengthSnafu, MisplacedBase64PaddingSnafu, SyntaxError,
};
use alloc::vec::Vec;
use bytes::Buf;
use snafu::OptionExt;

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Writes `input` in base64 with `=` padding.
pub(crate) fn encode(input: &[u8], out: &mut Vec<u8>) {
    for group in input.chunks(3) {
        let bits = group.iter().enumerate().fold(0u32, |bits, (index, &byte)| {
            bits | (u32::from(byte) << (16 - 8 * index))
        });
        for index in 0..4 {
            if index <= group.len() {
                // Six bits index the alphabet.
                out.push(ALPHABET[((bits >> (18 - 6 * index)) & 0x3f) as usize]);
            } else {
                out.push(b'=');
            }
        }
    }
}

/// Decodes `input`. Missing `=` padding and non-zero pad bits are accepted
/// (RFC 9651 §4.2.7). `open` is the opening colon's byte index in the line.
pub(crate) fn decode(mut input: impl Buf, open: usize) -> Result<Vec<u8>, SyntaxError> {
    let content = open + 1;
    let mut out = Vec::new();
    // At most seven unconsumed bits plus the next six-bit digit.
    let mut bits = 0u16;
    let mut width = 0;
    let mut digits = 0;
    for index in 0..input.remaining() {
        let byte = input.get_u8();
        if byte == b'=' {
            let needed = (4 - digits % 4) % 4;
            if index - digits >= needed {
                return MisplacedBase64PaddingSnafu {
                    index: content + index,
                }
                .fail();
            }
            continue;
        }
        // An invalid byte after padding is reported at that byte. A valid
        // digit after padding instead points back to the first '='.
        let digit = digit_value(byte).context(InvalidBase64CharacterSnafu {
            index: content + index,
        })?;
        if index != digits {
            return MisplacedBase64PaddingSnafu {
                index: content + digits,
            }
            .fail();
        }
        digits += 1;
        bits = (bits << 6) | u16::from(digit);
        width += 6;
        if width >= 8 {
            width -= 8;
            out.push((bits >> width) as u8);
        }
    }
    if digits % 4 == 1 {
        return InvalidBase64LengthSnafu { index: open }.fail();
    }
    Ok(out)
}

fn digit_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
