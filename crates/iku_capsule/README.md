# iku_capsule

The Capsule Protocol ([RFC 9297](https://www.rfc-editor.org/rfc/rfc9297.html) §3) with bounded and whole-value codecs over `nitori_io`.

> **Early preview (`0.1.0-alpha.2`):** Experimental preview release. Public APIs may change before stability. Builds in `no_std` environments with `alloc`, forbids `unsafe` code, and requires nightly Rust (`nightly-2026-12-22`, `impl_trait_in_assoc_type`). Also re-exported as `iku::capsule` from [`iku`](https://docs.rs/iku) when the `capsule` feature is enabled.

## Installation

Direct dependencies for the runnable examples below:

```toml
[dependencies]
iku_capsule = "0.1.0-alpha.2"
nitori_codec = "0.1.0-alpha.3"
nitori_io = "0.1.0-alpha.3"
sakuya_var_int = "0.1.0-alpha.2"
```

(`nitori_io` and `sakuya_var_int` are needed only for the header-metadata example below.)

## Encoded lengths

`Capsule::new` and `Capsule::new_async` use the shortest type and length encodings, even if the measured length carries a wider encoding. Decoding and `Capsule::with_header` retain both widths for forwarding. `KnownLen` returns `u128` bytes for both types. A header counts just its two fields, and a capsule adds the full declared payload length.

## Quick start

### Decoding, preserving the next capsule, and forwarding verbatim vs shortest encoding

**Runnable example** — the wire input `40 05 40 02 08 09 06 00` carries a capsule whose type (`5`) and length (`2`) use wider-than-minimal QUIC VarInt encodings, followed by a second capsule header (`06 00`). Decoding one whole capsule leaves `06 00` untouched in `input`; re-encoding the decoded `Capsule` forwards the original wire widths verbatim, whereas constructing a fresh `Capsule::new(...)` writes the shortest widths:

```rust
use iku_capsule::{Capsule, CapsuleType};
use nitori_codec::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let wire: &[u8] = &[0x40, 5, 0x40, 2, 8, 9, 6, 0];
    let mut input = wire;

    let capsule = input.sync_decode_unpin::<Capsule<CapsuleType, [u8; 2]>>()?;
    assert_eq!(capsule.payload, [8, 9]);
    // The next capsule header remains unconsumed.
    assert_eq!(input, &[6, 0]);

    // Forwarding preserves the original non-shortest VarInt widths.
    let mut forwarded = Vec::new();
    forwarded.sync_encode_unpin(capsule)?;
    assert_eq!(forwarded, &wire[..6]);

    // Reconstructing a fresh capsule uses the shortest wire widths.
    let mut shortest = Vec::new();
    let fresh = Capsule::new(capsule.header.capsule_type(), capsule.payload)?;
    shortest.sync_encode_unpin(fresh)?;
    assert_eq!(shortest, [5, 2, 8, 9]);
    Ok(())
}
```

### Keeping per-field metadata when forwarding a header

**Runnable example** — `CapsuleHeader` carries per-field metadata alongside the original VarInt widths. Calling `without_metadata()` forwards the original two-byte `DATAGRAM` type width (`0x40, 0`) to a unit-options sink while leaving the caller's read metadata intact:

```rust
use iku_capsule::{CapsuleHeader, CapsuleType};
use nitori_codec::prelude::*;
use nitori_io::Value;
use sakuya_var_int::{VarInt, VarIntField, VarIntWidth};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let header = CapsuleHeader {
        capsule_type: Value {
            value: VarIntField::new(CapsuleType::DATAGRAM, VarIntWidth::Two)?,
            metadata: 0usize..2,
        },
        length: Value {
            value: VarIntField::shortest(VarInt::from_u32(3)),
            metadata: 2..3,
        },
    };
    let mut out = Vec::new();
    out.sync_encode_unpin(header.without_metadata())?;
    assert_eq!(out, [0x40, 0, 3]);
    assert_eq!(header.capsule_type.metadata, 0..2);
    assert_eq!(header.length.metadata, 2..3);
    Ok(())
}
```

## Skipping unknown capsule types and clean EOF

- **Skipping unknown types with an owned source**: decode `Capsule<CapsuleType, CapsulePayload<_>>` first, then convert with `Capsule::try_into_type` to a protocol-specific capsule type. On `TypeFieldError::Unrecognized`, recover `error.original.payload` and call `payload.finish().await` to discard its remaining bytes via `nitori_io::Skip` and return the source positioned at the next capsule header. Handle `TypeFieldError::Changed` separately (local conversion altered the code point).
- **Clean EOF between capsules**: on a `nitori_io::AtEnd` source, decode `Option<CapsuleHeader>`; otherwise, clean EOF is indicated specifically by `ReadHeaderError::Type` with `source.is_incomplete() && source.completed() == 0`.
- **HTTP message fields**: use `uses_capsule_protocol`, `response_uses_capsule_protocol`, and `check_capsule_message_fields` for RFC 9297 §3.4 header validation.

See [docs.rs/iku_capsule](https://docs.rs/iku_capsule) for API documentation.
