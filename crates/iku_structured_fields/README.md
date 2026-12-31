# iku_structured_fields

Structured Field Values for HTTP ([RFC 9651](https://www.rfc-editor.org/rfc/rfc9651.html)): items, lists, dictionaries, parameters, and all bare item types parsed and serialized with checked types.

> **Early preview (`0.1.0-alpha.1`):** Experimental preview release. Public APIs may change before stability. Builds in `no_std` environments with `alloc` and forbids `unsafe` code. Also re-exported as `iku::structured_fields` from [`iku`](https://docs.rs/iku).

## Installation

Direct dependencies for the runnable example below:

```toml
[dependencies]
iku_semantics = "0.1.0-alpha.1"
iku_structured_fields = "0.1.0-alpha.1"
```

## Quick start

**Runnable example** — parse, inspect, update, and serialize a Structured Field dictionary (such as an RFC 9218 `Priority` header):

```rust
use iku_semantics::field::FieldValue;
use iku_structured_fields::{BareItem, Dictionary, Integer, Item, Key, ListMember};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let raw = FieldValue::from_static("u=3, i")?;
    let mut priority = Dictionary::from_field_value(&raw)?;

    assert!(matches!(
        priority.get("u"),
        Some(ListMember::Item(item)) if *item.bare_item() == BareItem::Integer(Integer::new(3)?)
    ));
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

See [docs.rs/iku_structured_fields](https://docs.rs/iku_structured_fields) for API documentation.
