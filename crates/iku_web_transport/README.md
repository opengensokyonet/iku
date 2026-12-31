# iku_web_transport

Version-independent WebTransport capsules and application protocol negotiation fields (`WT-Available-Protocols`, `WT-Protocol`) shared by HTTP/2 ([draft-ietf-webtrans-http2-16](https://datatracker.ietf.org/doc/html/draft-ietf-webtrans-http2-16)) and HTTP/3 ([draft-ietf-webtrans-http3-17](https://datatracker.ietf.org/doc/html/draft-ietf-webtrans-http3-17)).

> **Early preview (`0.1.0-alpha.1`):** Experimental preview release. Public APIs may change before stability. Builds in `no_std` environments with `alloc`, forbids `unsafe` code, and requires nightly Rust (`nightly-2026-12-22`, `impl_trait_in_assoc_type`). Also re-exported as `iku::web_transport` from [`iku`](https://docs.rs/iku) when the `web-transport` feature is enabled.

## Overview

- **Capsules**:
  - `WebTransportCapsuleType`: registered capsule type code points shared across the HTTP/2 and HTTP/3 drafts.
  - `CloseSession` / `CloseSessionHeader` (`WT_CLOSE_SESSION`): 32-bit application error code plus UTF-8 message up to 1024 bytes, read with `read_close_session` and written with `write_close_session_value`.
  - `DrainSession` (`WT_DRAIN_SESSION`): empty-payload session drain capsule.
  - Flow-control capsules: `MaxData`, `MaxStreams`, `DataBlocked`, and `StreamsBlocked` carried inside `iku_capsule::Capsule`.
- **Protocol negotiation fields**:
  - `AvailableProtocolsKey` (`WT-Available-Protocols`, client CONNECT request list) and `SelectedProtocolKey` (`WT-Protocol`, server response item), usable with `iku_semantics::field::{ReadField, SetField}`.

All six capsule values implement `KnownLen` and `EncodeOn` for the payload alone. A close value occupies four bytes plus the UTF-8 message length. A drain value writes zero bytes and returns the empty report. Use `Capsule::new(kind, value)` for a complete capsule or retain the received header to preserve its field widths.

## Installation

Direct dependencies for the runnable examples below:

```toml
[dependencies]
iku_capsule = "0.1.0-alpha.1"
iku_web_transport = "0.1.0-alpha.1"
nitori_codec = "0.1.0-alpha.2"
sakuya_var_int = "0.1.0-alpha.1"
```

## Quick start

### Reading `WT_CLOSE_SESSION` and preserving its header encoding

**Runnable example** — decode a `WT_CLOSE_SESSION` capsule whose length field uses a two-byte VarInt, inspect the error code and message, compare the original header width against a freshly built shortest header, and re-encode the original wire bytes verbatim:

```rust
use iku_capsule::CapsuleHeader;
use iku_web_transport::{
    CloseSessionHeader, ReadCloseSessionHostExt, WriteCloseSessionValueHostExt,
};
use nitori_codec::prelude::*;
use sakuya_var_int::VarIntWidth;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // A two-byte encoding of length 6, a four-byte code (7), and the message "ok".
    let wire: &[u8] = &[0x68, 0x43, 0x40, 6, 0, 0, 0, 7, b'o', b'k'];
    let mut input = wire;

    let header = input.sync_decode_unpin::<CapsuleHeader>()?;
    let checked = CloseSessionHeader::new(header)?;
    let close = input.sync_read_close_session_unpin(checked.without_metadata())?;
    assert_eq!(close.application_error_code(), 7);
    assert_eq!(close.application_error_message().as_str(), "ok");
    assert!(input.is_empty());

    let original = checked.capsule_header();
    let fresh = close.header().capsule_header();
    assert_eq!(original.length_field().width(), VarIntWidth::Two);
    assert_eq!(fresh.length_field().width(), VarIntWidth::One);

    let mut out = Vec::new();
    out.sync_encode_unpin(original)?;
    out.sync_write_close_session_value_unpin(&close)?;
    assert_eq!(out, wire);
    Ok(())
}
```

### Flow-control capsules (`WT_MAX_STREAMS`)

**Runnable example** — encode and decode a unidirectional `WT_MAX_STREAMS` capsule:

```rust
use iku_capsule::{Capsule, CapsuleType};
use iku_web_transport::{MaxStreams, StreamCount, WebTransportCapsuleType};
use nitori_codec::prelude::*;
use sakuya_var_int::VarInt;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let limit = StreamCount::try_from(VarInt::from_u32(100))?;
    let kind = WebTransportCapsuleType::MaxStreamsUnidirectional.capsule_type();
    let capsule = Capsule::new(kind, MaxStreams::new(limit))?;

    let mut wire = Vec::new();
    wire.sync_encode_unpin(capsule)?;

    let mut input = wire.as_slice();
    let read: Capsule<CapsuleType, MaxStreams> = input.sync_decode_unpin()?;
    // Decoding accepts any capsule type; the header type selects stream direction.
    assert_eq!(read.header.capsule_type(), kind);
    assert_eq!(read.payload.maximum_streams(), limit);
    Ok(())
}
```

For per-field byte-position metadata tracing through `CloseSessionHeader` and `write_close_session_value`, see `crates/iku_web_transport/tests/capsule_metadata.rs` in the repository.

See [docs.rs/iku_web_transport](https://docs.rs/iku_web_transport) for API documentation.
