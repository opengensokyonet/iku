# iku_field_coding

Prefixed integers and static Huffman coding shared by HPACK ([RFC 7541](https://www.rfc-editor.org/rfc/rfc7541.html) §5, Appendix B) and QPACK ([RFC 9204](https://www.rfc-editor.org/rfc/rfc9204.html) §4.1).

> **Early preview (`0.1.0-alpha.1`):** Experimental preview release. Public APIs may change before stability. Builds in `no_std` environments (linking `alloc` via `bytes`) and forbids `unsafe` code. Also re-exported as `iku::field_coding` from [`iku`](https://docs.rs/iku).

## Modules

- `integer`: prefixed integers (`1..=8`-bit prefixes) that retain original continuation padding so re-encoding with the same prefix width and leading flags reproduces the original wire bytes.
- `huffman`: static Huffman payload encoding and decoding. The enclosing format (HPACK or QPACK) supplies the Huffman flag bit, length prefix, and maximum decoded byte limit.
- `InsufficientCapacityError`: returned before writing any bytes when a destination buffer cannot hold the complete encoding.

## Installation

```toml
[dependencies]
iku_field_coding = "0.1.0-alpha.1"
```

## Quick start

**Runnable example** — encode and decode a 5-bit prefixed integer with leading flag bits, followed by a static Huffman payload round-trip:

```rust
use iku_field_coding::{
    huffman,
    integer::{self, PrefixedField, PrefixedInt},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Prefixed integer with a 5-bit prefix and leading flag bits 0b1010_0000.
    let mut buf = Vec::new();
    let field = PrefixedField::shortest(PrefixedInt::from(1337u64));
    integer::write::<5, _>(&mut buf, 0b1010_0000, field)?;
    let mut slice = buf.as_slice();
    let first = slice[0];
    slice = &slice[1..];
    let decoded = integer::read::<5>(first, &mut slice)?;
    assert_eq!(u64::from(decoded.value()), 1337);

    // Static Huffman payload round-trip.
    let mut encoded = Vec::new();
    huffman::encode(&mut encoded, b"www.example.com".as_slice())?;
    let plain: Vec<u8> = huffman::decode(encoded.as_slice(), 64)?;
    assert_eq!(plain, b"www.example.com");
    Ok(())
}
```

The Huffman code table carries the [IETF notice for RFC 7541](LICENSE-RFC7541).

See [docs.rs/iku_field_coding](https://docs.rs/iku_field_coding) for API documentation.
