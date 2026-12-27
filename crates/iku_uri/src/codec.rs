//! Allocation-free cursors for the normalized parts of a URI.

use bytes::Buf;

// Borrow lowercase chunks directly. Only a span containing an uppercase
// character needs a copy, bounded independently of the length of the URI.
pub(crate) struct Lowercase<B> {
    input: B,
    scratch: [u8; 128],
    copied: usize,
    available: usize,
}

impl<B: Buf> Lowercase<B> {
    pub(crate) fn new(input: B) -> Self {
        let mut buf = Self {
            input,
            scratch: [0; 128],
            copied: 0,
            available: 0,
        };
        buf.prepare();
        buf
    }

    fn prepare(&mut self) {
        let chunk = self.input.chunk();
        self.copied = 0;
        let n = chunk.len().min(self.scratch.len());
        self.available = n;
        if chunk[..n].iter().any(u8::is_ascii_uppercase) {
            self.scratch[..n].copy_from_slice(&chunk[..n]);
            self.scratch[..n].make_ascii_lowercase();
            self.copied = n;
        }
    }
}

impl<B: Buf> Buf for Lowercase<B> {
    fn remaining(&self) -> usize {
        self.input.remaining()
    }

    fn chunk(&self) -> &[u8] {
        if self.copied == 0 {
            let chunk = self.input.chunk();
            &chunk[..self.available.min(chunk.len())]
        } else {
            &self.scratch[self.copied - self.available..self.copied]
        }
    }

    fn advance(&mut self, count: usize) {
        self.input.advance(count);
        if count >= self.available {
            self.prepare();
        } else {
            // The rest of this span has already been checked for uppercase.
            self.available -= count;
        }
    }
}

// A colon and up to five decimal digits, owned by the cursor.
pub(crate) struct PortSuffix {
    bytes: [u8; 6],
    start: usize,
}

impl PortSuffix {
    pub(crate) fn new(port: Option<u16>) -> Self {
        let mut bytes = [0; 6];
        let mut start = bytes.len();
        if let Some(mut value) = port {
            loop {
                start -= 1;
                bytes[start] = b'0' + (value % 10) as u8;
                value /= 10;
                if value == 0 {
                    break;
                }
            }
            start -= 1;
            bytes[start] = b':';
        }
        Self { bytes, start }
    }
}

impl Buf for PortSuffix {
    fn remaining(&self) -> usize {
        self.bytes.len() - self.start
    }

    fn chunk(&self) -> &[u8] {
        &self.bytes[self.start..]
    }

    fn advance(&mut self, count: usize) {
        assert!(count <= self.remaining());
        self.start += count;
    }
}
