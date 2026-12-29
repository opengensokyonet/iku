//! Operations on the bytes of a field, independent of the storage's chunks.

use bytes::Buf;
use core::{cmp::Ordering, hash::Hasher};

pub(crate) fn compare(mut a: impl Buf, mut b: impl Buf) -> Ordering {
    while a.has_remaining() && b.has_remaining() {
        let left = a.chunk();
        let right = b.chunk();
        let n = left.len().min(right.len());
        let order = left[..n].cmp(&right[..n]);
        if order != Ordering::Equal {
            return order;
        }
        a.advance(n);
        b.advance(n);
    }
    a.remaining().cmp(&b.remaining())
}

pub(crate) fn hash(mut buf: impl Buf, state: &mut impl Hasher) {
    // A Hasher can distinguish one write from two. Feed it a length and
    // fixed-size writes regardless of the source's chunk boundaries.
    state.write_usize(buf.remaining());
    let mut scratch = [0; 64];
    while buf.has_remaining() {
        let n = buf.remaining().min(scratch.len());
        let chunk = buf.chunk();
        if chunk.len() >= n {
            state.write(&chunk[..n]);
            buf.advance(n);
        } else {
            let first = chunk.len();
            scratch[..first].copy_from_slice(chunk);
            buf.advance(first);
            buf.copy_to_slice(&mut scratch[first..n]);
            state.write(&scratch[..n]);
        }
    }
}

macro_rules! field_octets {
    ($field:ident) => {
        impl<D: AsBuf> AsBuf for $field<D> {
            type Buf<'a>
                = D::Buf<'a>
            where
                Self: 'a;

            fn as_buf(&self) -> Self::Buf<'_> {
                self.0.as_buf()
            }
        }

        /// Borrows the original storage without copying or revalidating it.
        impl<'a, D: AsBuf> From<&'a $field<D>> for $field<&'a D> {
            fn from(field: &'a $field<D>) -> Self {
                Self(&field.0)
            }
        }

        impl<D: AsBuf> $field<D> {
            /// Borrows the complete sequence when the cursor can yield a slice.
            /// For segmented storage, use [`AsBuf::as_buf`].
            pub fn as_bytes<'a>(&'a self) -> &'a [u8]
            where
                D::Buf<'a>: Into<&'a [u8]>,
            {
                self.0.as_buf().into()
            }

            /// Recovers the original storage without copying it.
            pub fn into_bytes(self) -> D {
                self.0
            }
        }

        impl<D: AsBuf, E: AsBuf> PartialEq<$field<E>> for $field<D> {
            fn eq(&self, other: &$field<E>) -> bool {
                let a = self.as_buf();
                let b = other.as_buf();
                a.remaining() == b.remaining() && super::octets::compare(a, b).is_eq()
            }
        }

        impl<D: AsBuf> Eq for $field<D> {}

        impl<D: AsBuf, E: AsBuf> PartialOrd<$field<E>> for $field<D> {
            fn partial_cmp(&self, other: &$field<E>) -> Option<core::cmp::Ordering> {
                Some(super::octets::compare(self.as_buf(), other.as_buf()))
            }
        }

        impl<D: AsBuf> Ord for $field<D> {
            fn cmp(&self, other: &Self) -> core::cmp::Ordering {
                super::octets::compare(self.as_buf(), other.as_buf())
            }
        }

        impl<D: AsBuf> core::hash::Hash for $field<D> {
            fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
                super::octets::hash(self.as_buf(), state);
            }
        }
    };
}

pub(super) use field_octets;
