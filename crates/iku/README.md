# iku

Version-independent HTTP building blocks for [Open Gensokyo Network](https://github.com/opengensokyonet), administratively supported by Starspun Works.

`iku` is a thin `no_std` (with `alloc`) umbrella crate re-exporting nine protocol subcrates behind Cargo features.

> **Early preview (`0.1.0-alpha.1`):** Experimental preview release. Public APIs may change before stability. Enabling `capsule`, `web-transport`, or `full` requires nightly Rust (`nightly-2026-12-22`).

## Feature flags

| Feature | Default | Re-exported module | Underlying crate |
| --- | --- | --- | --- |
| `uri` | yes | `iku::uri` | [`iku_uri`](https://docs.rs/iku_uri) |
| `semantics` | yes | `iku::semantics` | [`iku_semantics`](https://docs.rs/iku_semantics) |
| `pseudo-headers` | yes | `iku::pseudo_headers` | [`iku_pseudo_headers`](https://docs.rs/iku_pseudo_headers) |
| `field-coding` | yes | `iku::field_coding` | [`iku_field_coding`](https://docs.rs/iku_field_coding) |
| `structured-fields` | yes | `iku::structured_fields` | [`iku_structured_fields`](https://docs.rs/iku_structured_fields) |
| `semantics-extended-connect` | no | `iku::semantics_extended_connect` | [`iku_semantics_extended_connect`](https://docs.rs/iku_semantics_extended_connect) |
| `pseudo-headers-extended-connect` | no | `iku::pseudo_headers_extended_connect` | [`iku_pseudo_headers_extended_connect`](https://docs.rs/iku_pseudo_headers_extended_connect) |
| `extended-connect` | no | *(enables both Extended CONNECT crates)* | — |
| `capsule` | no | `iku::capsule` | [`iku_capsule`](https://docs.rs/iku_capsule) |
| `web-transport` | no | `iku::web_transport` | [`iku_web_transport`](https://docs.rs/iku_web_transport) |
| `full` | no | *(enables all nine protocol subcrates)* | — |

## Installation

Default HTTP core features:

```toml
[dependencies]
iku = "0.1.0-alpha.1"
```

All features including Extended CONNECT, Capsules, and WebTransport:

```toml
[dependencies]
iku = { version = "0.1.0-alpha.1", features = ["full"] }
```

Select a minimal subset:

```toml
[dependencies]
iku = { version = "0.1.0-alpha.1", default-features = false, features = ["uri", "structured-fields"] }
```

## Choosing `iku` vs subcrates

Use `iku` when you want a single dependency with feature flags covering the nine protocol subcrates. Depend directly on individual crates such as `iku_uri`, `iku_semantics`, `iku_field_coding`, or `iku_structured_fields` if you want the smallest possible dependency graph.

## Quick start

Each example below is a **runnable example** using default `iku` features (`iku = "0.1.0-alpha.1"`).

### Target URI parsing and authority normalization (`iku::uri`)

```rust
use iku::uri::{Authority, PathAndQuery, Scheme};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let scheme = Scheme::from_static("HtTpS")?;
    let explicit = Authority::new(b"Example.ORG:443")?;
    let implicit = Authority::new(b"example.org")?;
    let target = PathAndQuery::from_static("/search?q=http")?;

    assert_eq!(scheme.to_bytes(), b"https".as_slice());
    assert!(explicit.eq_normalized(&implicit, &scheme));
    assert_eq!(target.path(), b"/search");
    assert_eq!(target.query(), Some(b"q=http".as_slice()));
    Ok(())
}
```

### RFC 9651 Structured Fields (`iku::structured_fields`)

```rust
use iku::semantics::field::FieldValue;
use iku::structured_fields::{BareItem, Dictionary, Integer, Item, Key, ListMember};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let raw = FieldValue::from_static("u=3, i")?;
    let mut priority = Dictionary::from_field_value(&raw)?;
    assert!(matches!(
        priority.get("i"),
        Some(ListMember::Item(item)) if *item.bare_item() == BareItem::Boolean(true)
    ));

    priority.insert(
        Key::from_static("u")?,
        Item::new(BareItem::Integer(Integer::new(1)?)).into(),
    );
    assert_eq!(
        priority.to_field_value().expect("non-empty").as_bytes(),
        b"u=1, i"
    );
    Ok(())
}
```

### Validating and normalizing a forwarded request (`iku::pseudo_headers` + `iku::semantics`)

Collect incoming HTTP/2 or HTTP/3 request pseudo-headers, verify that `Host` matches `:authority` under scheme normalization, and normalize repeated `Content-Length` lines to one canonical value before forwarding:

```rust
use iku::pseudo_headers::{
    Part, PseudoHeaderCollector, PseudoHeaderKind, PseudoHeadersPart, RequestPseudoHeaders,
};
use iku::semantics::{
    content_length::{ContentLength, ContentLengthKey},
    field::{
        FieldIndexing, FieldLine, FieldName, FieldSection, FieldValue, ReadField, SetField,
    },
    host::{HostField, HostKey},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    type Fields = <Part as PseudoHeadersPart>::Fields;
    let mut collector = PseudoHeaderCollector::<Fields>::new(PseudoHeaderKind::Request)?;
    for (line, (name, value, indexing)) in [
        (b":method".as_slice(), b"POST".as_slice(), FieldIndexing::Allow),
        (b":scheme", b"https", FieldIndexing::Allow),
        (b":authority", b"example.org:443", FieldIndexing::Never),
        (b":path", b"/api?item=1", FieldIndexing::NoInsert),
    ]
    .into_iter()
    .enumerate()
    {
        collector.read_field(line, name, value.to_vec(), indexing)?;
    }

    let RequestPseudoHeaders::Standard {
        method,
        scheme,
        authority: Some(authority),
        ..
    } = Part::request(collector)?
    else {
        unreachable!("standard request");
    };
    assert_eq!(method.value.as_bytes(), b"POST");

    let mut fields: FieldSection = FieldSection::new();
    fields.append(FieldLine::with_default_indexing(
        FieldName::HOST,
        FieldValue::from_static("Example.ORG")?,
    ));
    fields.append(FieldLine::with_default_indexing(
        FieldName::CONTENT_LENGTH,
        FieldValue::from_static("42, 42")?,
    ));

    let Some(HostField::Authority(host)) = fields.read_field(HostKey)? else {
        unreachable!("present Host authority");
    };
    assert!(host.eq_normalized(&authority.value, &scheme.value));
    assert_eq!(
        fields.read_field(ContentLengthKey)?,
        Some(ContentLength::new(42))
    );
    let Ok(()) = fields.set_field(ContentLengthKey, ContentLength::new(42));
    Ok(())
}
```

## Links

- Documentation: [docs.rs/iku](https://docs.rs/iku)
- Repository: [opengensokyonet/iku](https://github.com/opengensokyonet/iku)

## License

Licensed under either [Apache-2.0](https://github.com/opengensokyonet/iku/blob/main/LICENSE-APACHE) or [MIT](https://github.com/opengensokyonet/iku/blob/main/LICENSE-MIT), at your option. The Huffman code table carries the [IETF notice for RFC 7541](https://github.com/opengensokyonet/iku/blob/main/crates/iku_field_coding/LICENSE-RFC7541). Explanatory documentation is licensed under [CC BY 4.0](https://github.com/opengensokyonet/iku/blob/main/LICENSE-CC-BY).
