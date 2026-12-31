# iku_semantics

Checked value types of HTTP semantics ([RFC 9110](https://www.rfc-editor.org/rfc/rfc9110.html)) shared by HTTP/1.1, HTTP/2, and HTTP/3: tokens, field names/values/sections, methods, status codes, request targets, message heads, and core fields (`Content-Length`, `Host`, `TE`, `Connection`).

> **Early preview (`0.1.0-alpha.1`):** Experimental preview release. Public APIs may change before stability. Builds in `no_std` environments with `alloc` and forbids `unsafe` code. Also re-exported as `iku::semantics` from [`iku`](https://docs.rs/iku).

## Installation

```toml
[dependencies]
iku_semantics = "0.1.0-alpha.1"
```

## Quick start

**Runnable example**:

```rust
use iku_semantics::{
    content_length::{ContentLength, ContentLengthKey},
    field::{
        FieldIndexing, FieldLine, FieldName, FieldSection, FieldValue, ReadField, SetField,
    },
    host::{HostField, HostKey},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut fields: FieldSection = FieldSection::new();
    fields.append(FieldLine::with_default_indexing(
        FieldName::HOST,
        FieldValue::from_static("example.org")?,
    ));
    fields.append(FieldLine::with_default_indexing(
        FieldName::CONTENT_LENGTH,
        FieldValue::from_static("42, 42")?,
    ));
    fields.append(FieldLine::with_default_indexing(
        FieldName::AUTHORIZATION,
        FieldValue::from_static("Bearer token")?,
    ));

    assert_eq!(
        fields.read_field(ContentLengthKey)?,
        Some(ContentLength::new(42))
    );
    assert!(matches!(
        fields.read_field(HostKey)?,
        Some(HostField::Authority(_))
    ));
    assert_eq!(
        FieldIndexing::default_for(&FieldName::AUTHORIZATION),
        FieldIndexing::Never
    );

    // Replace repeated Content-Length values with one canonical line before forwarding:
    let Ok(()) = fields.set_field(ContentLengthKey, ContentLength::new(42));
    Ok(())
}
```

See [docs.rs/iku_semantics](https://docs.rs/iku_semantics) for API documentation.
