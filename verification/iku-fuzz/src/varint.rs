//! Variable-length integers, as RFC 9000 §16 and Appendix A define them.

/// An integer read from the start of a byte string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Integer {
    pub value: u64,
    /// The number of bytes of the encoding: 1, 2, 4 or 8.
    pub width: usize,
}

/// The integer at the start of `bytes`; `None` if the bytes end inside it.
pub fn read(bytes: &[u8]) -> Option<Integer> {
    let first = *bytes.first()?;
    let width = 1usize << (first >> 6);
    let encoding = bytes.get(..width)?;
    let mut value = u64::from(first & 0x3f);
    for &byte in &encoding[1..] {
        value = value * 256 + u64::from(byte);
    }
    Some(Integer { value, width })
}

/// The shortest encoding of `value`, which is below 2^62.
pub fn shortest(value: u64) -> Vec<u8> {
    let (width, prefix) = match value {
        0..=63 => (1, 0u8),
        64..=16_383 => (2, 0x40),
        16_384..=1_073_741_823 => (4, 0x80),
        _ => (8, 0xc0),
    };
    let mut encoding = value.to_be_bytes()[8 - width..].to_vec();
    encoding[0] |= prefix;
    encoding
}
