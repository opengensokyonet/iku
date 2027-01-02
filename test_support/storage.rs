//! Shared helpers for testing buffer access and hashing.

use bytes::Buf;
use core::cell::Cell;
use nitori_bytes::AsBuf;
use std::hash::{Hash, Hasher};

/// A buffer whose chunks alternate between the remaining bytes and at most one byte.
pub struct AlternatingPrefix<'a> {
    bytes: &'a [u8],
    short: Cell<bool>,
}

impl<'a> AlternatingPrefix<'a> {
    /// Starts with the entire slice visible on the first call to `chunk`.
    pub fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            short: Cell::new(false),
        }
    }
}

impl AsBuf for AlternatingPrefix<'_> {
    type Buf<'a>
        = AlternatingPrefix<'a>
    where
        Self: 'a;

    fn as_buf(&self) -> Self::Buf<'_> {
        AlternatingPrefix::new(self.bytes)
    }
}

impl Buf for AlternatingPrefix<'_> {
    fn remaining(&self) -> usize {
        self.bytes.len()
    }

    fn chunk(&self) -> &[u8] {
        if self.short.replace(!self.short.get()) {
            &self.bytes[..self.bytes.len().min(1)]
        } else {
            self.bytes
        }
    }

    fn advance(&mut self, count: usize) {
        self.bytes.advance(count);
    }
}

// A different sequence of Hasher::write calls can give a different hash.
#[derive(Default)]
struct Writes(Vec<Vec<u8>>);

impl Hasher for Writes {
    fn finish(&self) -> u64 {
        0
    }

    fn write(&mut self, bytes: &[u8]) {
        self.0.push(bytes.to_vec());
    }
}

/// Records the bytes passed to each `Hasher::write` call in order.
pub fn writes(value: &impl Hash) -> Vec<Vec<u8>> {
    let mut hasher = Writes::default();
    value.hash(&mut hasher);
    hasher.0
}
