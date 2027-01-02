# iku_pseudo_headers

Typed HTTP pseudo-header declarations and collection shared by HTTP/2 ([RFC 9113](https://www.rfc-editor.org/rfc/rfc9113.html) §8.3) and HTTP/3 ([RFC 9114](https://www.rfc-editor.org/rfc/rfc9114.html) §4.3).

> **Early preview (`0.1.0-alpha.2`):** Experimental preview release. Public APIs may change before stability. Builds in `no_std` environments with `alloc` and forbids `unsafe` code. Also re-exported as `iku::pseudo_headers` from [`iku`](https://docs.rs/iku).

## Installation

Direct dependencies for the runnable example below:

```toml
[dependencies]
bytes = "1"
iku_pseudo_headers = "0.1.0-alpha.2"
iku_semantics = "0.1.0-alpha.2"
```

## Quick start

`PseudoHeaderCollector::new` returns the collector directly. Two markers with the same wire name fail compilation. A duplicate received on the wire still produces `ReadPseudoHeaderError::Duplicate`. For an invalid value, `PseudoHeaderValueError::as_sum` keeps the typed parser errors in field order. Use `nitori_hetero::ErrorSum::as_error` to borrow the active error.

```rust
use bytes::Bytes;
use iku_pseudo_headers::{
    Part, PseudoHeaderCollector, PseudoHeaderKind, PseudoHeadersPart, RequestPseudoHeaders,
};
use iku_semantics::field::FieldIndexing;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    type Fields = <Part as PseudoHeadersPart>::Fields;
    let mut collector = PseudoHeaderCollector::<Fields>::new(PseudoHeaderKind::Request);
    for (line, (name, value, indexing)) in [
        (b":method".as_slice(), b"GET".as_slice(), FieldIndexing::Allow),
        (b":scheme", b"https", FieldIndexing::Allow),
        (b":authority", b"example.net", FieldIndexing::Never),
        (b":path", b"/api?item=1", FieldIndexing::NoInsert),
    ]
    .into_iter()
    .enumerate()
    {
        collector.read_field(line, name, Bytes::from_static(value), indexing)?;
    }

    let RequestPseudoHeaders::Standard {
        method,
        scheme,
        authority: Some(authority),
        path,
    } = Part::request(collector)?
    else {
        unreachable!("standard request");
    };
    assert_eq!(method.value.as_bytes(), b"GET");
    assert_eq!(scheme.value.as_bytes(), b"https");
    assert_eq!(authority.value.host_bytes(), b"example.net");
    assert_eq!(authority.indexing, FieldIndexing::Never);
    assert_eq!(path.value.as_bytes(), b"/api?item=1");
    Ok(())
}
```

See [docs.rs/iku_pseudo_headers](https://docs.rs/iku_pseudo_headers) for API documentation.
