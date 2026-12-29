//! Character classes of RFC 3986, as predicates on bytes.

use bytes::{Buf, buf::IntoIter};
use core::{fmt, hash::Hasher};
use snafu::Snafu;

/// `unreserved` (RFC 3986 §2.3).
pub(crate) const fn is_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}

/// `sub-delims` (RFC 3986 §2.2).
pub(crate) const fn is_sub_delim(byte: u8) -> bool {
    matches!(
        byte,
        b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'='
    )
}

/// A `%` that is not followed by two hexadecimal digits, so it does not start
/// a `pct-encoded` (RFC 3986 §2.1).
///
/// It is constructed only when the check fails. Authorities and paths share
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("a percent sign at {index} is not followed by two hexadecimal digits"))]
#[snafu(context(suffix(false)))]
pub struct InvalidPercentEncodingError {
    index: usize,
}

impl InvalidPercentEncodingError {
    /// Where the `%` is.
    pub const fn index(self) -> usize {
        self.index
    }
}

/// Takes the byte that the two hex digits after the percent sign at `index`
/// encode.
pub(crate) fn percent_digits(
    bytes: &mut impl Iterator<Item = u8>,
    index: usize,
) -> Result<u8, InvalidPercentEncodingError> {
    let mut digit = || char::from(bytes.next()?).to_digit(16);
    match (digit(), digit()) {
        (Some(high), Some(low)) => Ok((high << 4 | low) as u8),
        _ => Err(InvalidPercentEncodingError { index }),
    }
}

pub(crate) fn octets_eq<const LOWERCASE: bool>(left: impl Buf, right: impl Buf) -> bool {
    left.remaining() == right.remaining()
        && IntoIter::new(left).zip(IntoIter::new(right)).all(|(a, b)| {
            if LOWERCASE {
                a.eq_ignore_ascii_case(&b)
            } else {
                a == b
            }
        })
}

pub(crate) fn hash_octets<const LOWERCASE: bool>(mut bytes: impl Buf, state: &mut impl Hasher) {
    // A hasher can distinguish differently sized writes of the same bytes.
    state.write_usize(bytes.remaining());
    let mut scratch = [0; 64];
    while bytes.has_remaining() {
        let len = bytes.remaining().min(scratch.len());
        let chunk = bytes.chunk();
        if !LOWERCASE && chunk.len() >= len {
            state.write(&chunk[..len]);
            bytes.advance(len);
            continue;
        }
        let first = chunk.len().min(len);
        scratch[..first].copy_from_slice(&chunk[..first]);
        bytes.advance(first);
        if first < len {
            bytes.copy_to_slice(&mut scratch[first..len]);
        }
        if LOWERCASE {
            scratch[..len].make_ascii_lowercase();
        }
        state.write(&scratch[..len]);
    }
}

pub(crate) fn display_octets<const LOWERCASE: bool>(
    bytes: impl Buf,
    writer: &mut impl fmt::Write,
) -> fmt::Result {
    IntoIter::new(bytes).try_for_each(|byte| {
        let byte = if LOWERCASE {
            byte.to_ascii_lowercase()
        } else {
            byte
        };
        writer.write_char(char::from(byte))
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use alloc::vec::Vec;
    use bytes::buf::Chain;
    use core::hash::Hash;
    use nitori_bytes::AsBuf;

    pub(crate) struct Segmented<'a>(&'a [u8], &'a [u8]);

    impl<'a> Segmented<'a> {
        pub(crate) fn split_at(bytes: &'a [u8], index: usize) -> Self {
            let (left, right) = bytes.split_at(index);
            Self(left, right)
        }
    }

    impl AsBuf for Segmented<'_> {
        type Buf<'a>
            = Chain<&'a [u8], &'a [u8]>
        where
            Self: 'a;

        fn as_buf(&self) -> Self::Buf<'_> {
            self.0.chain(self.1)
        }
    }

    #[derive(Default)]
    struct HashTrace(Vec<Vec<u8>>);

    impl Hasher for HashTrace {
        fn finish(&self) -> u64 {
            0
        }

        fn write(&mut self, bytes: &[u8]) {
            self.0.push(bytes.to_vec());
        }
    }

    pub(crate) fn hash_trace(value: &impl Hash) -> Vec<Vec<u8>> {
        let mut state = HashTrace::default();
        value.hash(&mut state);
        state.0
    }

    #[test]
    fn percent_encoding_needs_two_hex_digits() {
        assert_eq!(percent_digits(&mut IntoIter::new(&b"2Fb"[..]), 1), Ok(b'/'));
        for digits in [b"2".as_slice(), b"G0", b"2g"] {
            assert_eq!(
                percent_digits(&mut IntoIter::new(digits), 1)
                    .unwrap_err()
                    .index(),
                1,
            );
        }
    }
}
