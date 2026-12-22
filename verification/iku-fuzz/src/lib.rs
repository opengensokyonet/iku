//! Reference code that the fuzz targets compare iku with. Each module is
//! written from the text of the specification it names, not from iku's code.

pub mod sf;
pub mod source;
pub mod uri;
pub mod varint;

use bytes::{Bytes, buf::Chain};

/// A field's bytes held in three chunks.
pub type Segmented = Chain<Chain<Bytes, Bytes>, Bytes>;

/// Splits `bytes` into three chunks, some possibly empty, at two places that
/// the input chooses.
pub fn segmented(bytes: &[u8], first: u8, second: u8) -> Segmented {
    use bytes::Buf as _;
    let at = |seed: u8| usize::from(seed) % (bytes.len() + 1);
    let (a, b) = (at(first).min(at(second)), at(first).max(at(second)));
    Bytes::copy_from_slice(&bytes[..a])
        .chain(Bytes::copy_from_slice(&bytes[a..b]))
        .chain(Bytes::copy_from_slice(&bytes[b..]))
}
