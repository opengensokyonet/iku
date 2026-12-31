# iku

Version-independent HTTP building blocks for [Open Gensokyo Network](https://github.com/opengensokyonet), administratively supported by Starspun Works.

`iku` provides the parts of HTTP shared across HTTP/1.1, HTTP/2, and HTTP/3 as nine protocol subcrates plus the umbrella crate: checked HTTP semantics (RFC 9110), target URI components (RFC 3986), typed pseudo-headers, Extended CONNECT request forms (RFC 8441, RFC 9220), HPACK/QPACK prefixed integers and static Huffman coding (RFC 7541, RFC 9204), Structured Field Values (RFC 9651), the Capsule Protocol (RFC 9297 §3), and version-independent WebTransport capsules and negotiation fields. In the Open Gensokyo Network stack, the HTTP/1.1 (`kyouko`), HTTP/2 (`kosuzu`), and HTTP/3 implementations all build on `iku`.

> **Early preview (`0.1.0-alpha.1`):** All crates in this repository are experimental preview releases. Public APIs and feature sets may change before stability. All crates support `no_std` (with `alloc`) and forbid `unsafe` code.

Source: [opengensokyonet/iku](https://github.com/opengensokyonet/iku).

## Crates

| Crate | Purpose | `no_std` |
| --- | --- | --- |
| [`iku`](crates/iku/README.md) | Thin umbrella crate re-exporting all nine protocol subcrates behind Cargo features. | yes (`alloc`) |
| [`iku_uri`](crates/iku_uri/README.md) | Target URI components used by HTTP (RFC 3986): `Scheme`, `Authority`, `Host`, and `PathAndQuery`. | yes (`alloc`) |
| [`iku_semantics`](crates/iku_semantics/README.md) | Checked HTTP semantics (RFC 9110) for message heads: tokens, field names/values/sections, methods, status codes, request targets, and core fields. | yes (`alloc`) |
| [`iku_semantics_extended_connect`](crates/iku_semantics_extended_connect/README.md) | Extended CONNECT request control data (RFC 8441 §4, RFC 9220). | yes (`alloc`) |
| [`iku_pseudo_headers`](crates/iku_pseudo_headers/README.md) | Typed pseudo-header declarations and collection shared by HTTP/2 and HTTP/3. | yes (`alloc`) |
| [`iku_pseudo_headers_extended_connect`](crates/iku_pseudo_headers_extended_connect/README.md) | The `:protocol` pseudo-header field for Extended CONNECT. | yes (`alloc`) |
| [`iku_field_coding`](crates/iku_field_coding/README.md) | Prefixed integers and static Huffman coding shared by HPACK (RFC 7541) and QPACK (RFC 9204). | yes (`alloc`) |
| [`iku_structured_fields`](crates/iku_structured_fields/README.md) | Structured Field Values (RFC 9651): items, lists, dictionaries, parameters, and all bare item types. | yes (`alloc`) |
| [`iku_capsule`](crates/iku_capsule/README.md) | The Capsule Protocol (RFC 9297 §3) with bounded and whole-value codecs over `nitori_io`. | yes (`alloc`) |
| [`iku_web_transport`](crates/iku_web_transport/README.md) | Version-independent WebTransport capsules and protocol negotiation fields (`WT-Available-Protocols`, `WT-Protocol`). | yes (`alloc`) |

### Choosing between `iku` and individual crates

- **Use `iku`** when you want one dependency with feature flags covering HTTP semantics, URIs, pseudo-headers, field coding, structured fields, and optionally capsules or WebTransport.
- **Use fine-grained subcrates directly** when you want minimal compile times and dependency graphs—for example, `iku_structured_fields` alone for RFC 9651 parsing, or `iku_field_coding` alone for HPACK/QPACK integer and Huffman primitives without `nitori_io` or `sakuya_var_int`.

## Installation

Default features (`uri`, `semantics`, `pseudo-headers`, `field-coding`, `structured-fields`):

```toml
[dependencies]
iku = "0.1.0-alpha.1"
```

With Extended CONNECT, Capsules, and WebTransport enabled (requires nightly Rust for `iku_capsule` and `iku_web_transport`):

```toml
[dependencies]
iku = { version = "0.1.0-alpha.1", features = ["full"] }
```

Or depend on an individual crate directly:

```toml
[dependencies]
iku_uri = "0.1.0-alpha.1"
iku_semantics = "0.1.0-alpha.1"
```

## Quick start

Each example below is a **runnable example** requiring only `iku = "0.1.0-alpha.1"` with default features.

### Checking and normalizing RFC 3986 target URI components (`iku::uri`)

`iku::uri` validates `Scheme`, `Authority`, and `PathAndQuery` at construction, rejects userinfo in HTTP authorities (RFC 9110 §4.2.4), and supports RFC 3986 §6.2.2–§6.2.3 normalized authority comparison for checking `Host` against `:authority`:

```rust
use core::net::Ipv6Addr;
use iku::uri::{Authority, Host, PathAndQuery, Scheme};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let scheme = Scheme::from_static("HtTpS")?;
    let authority = Authority::new(b"Example.ORG:443")?;
    let implicit_default = Authority::new(b"example.org")?;
    let ipv6 = Authority::new(b"[::1]:8443")?;
    let target = PathAndQuery::from_static("/items?page=1")?;

    assert_eq!(scheme.to_bytes(), b"https".as_slice());
    assert!(authority.eq_normalized(&implicit_default, &scheme));
    assert_eq!(ipv6.host(), Host::Ipv6(Ipv6Addr::LOCALHOST));
    assert_eq!(ipv6.port(), Some(8443));
    assert_eq!(target.path(), b"/items");
    assert_eq!(target.query(), Some(b"page=1".as_slice()));
    assert!(Authority::new(b"user@example.org").is_err());
    Ok(())
}
```

### Parsing and serializing RFC 9651 Structured Field Values (`iku::structured_fields`)

Parse structured dictionaries, lists, and items directly from checked `FieldValue`s, inspect typed bare items, update members in place, and serialize back without failure:

```rust
use iku::semantics::field::FieldValue;
use iku::structured_fields::{BareItem, Dictionary, Integer, Item, Key, ListMember};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // RFC 9218 HTTP Priority header: urgency 3, incremental true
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

### Validating and normalizing a forwarded HTTP request (`iku::pseudo_headers` + `iku::semantics`)

A single request-forwarding pass combines pseudo-header collection with typed field checks: collect HTTP/2 or HTTP/3 request pseudo-headers into `RequestPseudoHeaders`, verify that `Host` matches `:authority` under scheme normalization, confirm sensitive headers such as `Authorization` default to `FieldIndexing::Never`, and normalize repeated `Content-Length` lines to one canonical value before forwarding:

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
    // 1. Collect incoming HTTP/2 or HTTP/3 request pseudo-headers.
    type Fields = <Part as PseudoHeadersPart>::Fields;
    let mut collector = PseudoHeaderCollector::<Fields>::new(PseudoHeaderKind::Request)?;
    for (line, (name, value, indexing)) in [
        (b":method".as_slice(), b"POST".as_slice(), FieldIndexing::Allow),
        (b":scheme", b"https", FieldIndexing::Allow),
        (b":authority", b"example.org:443", FieldIndexing::Never),
        (b":path", b"/items?page=1", FieldIndexing::NoInsert),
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
        path,
    } = Part::request(collector)?
    else {
        unreachable!("standard request");
    };
    assert_eq!(method.value.as_bytes(), b"POST");
    assert_eq!(authority.indexing, FieldIndexing::Never);
    assert_eq!(path.value.as_bytes(), b"/items?page=1");

    // 2. Check and normalize the accompanying regular header section for forwarding.
    let mut fields: FieldSection = FieldSection::new();
    fields.append(FieldLine::with_default_indexing(
        FieldName::HOST,
        FieldValue::from_static("Example.ORG")?,
    ));
    fields.append(FieldLine::with_default_indexing(
        FieldName::CONTENT_LENGTH,
        FieldValue::from_static("42, 42")?,
    ));
    fields.append(FieldLine::with_default_indexing(
        FieldName::AUTHORIZATION,
        FieldValue::from_static("Bearer token")?,
    ));

    // Verify Host agrees with :authority under RFC 3986 normalization.
    let Some(HostField::Authority(host)) = fields.read_field(HostKey)? else {
        unreachable!("present Host authority");
    };
    assert!(host.eq_normalized(&authority.value, &scheme.value));

    assert_eq!(
        fields.read_field(ContentLengthKey)?,
        Some(ContentLength::new(42))
    );
    assert_eq!(
        FieldIndexing::default_for(&FieldName::AUTHORIZATION),
        FieldIndexing::Never
    );

    // Collapse repeated identical Content-Length values into one canonical line.
    let Ok(()) = fields.set_field(ContentLengthKey, ContentLength::new(42));
    Ok(())
}
```

See the READMEs for [`iku_field_coding`](crates/iku_field_coding/README.md), [`iku_capsule`](crates/iku_capsule/README.md), and [`iku_web_transport`](crates/iku_web_transport/README.md) for runnable examples covering HPACK/QPACK integer & Huffman coding, capsule forwarding, and WebTransport session/flow-control capsules.

## Specifications

| Specification | Status | Crates | Notes |
| --- | --- | --- | --- |
| [RFC 3986](https://www.rfc-editor.org/rfc/rfc3986) URI Generic Syntax | Implemented | `iku_uri` | Target URI components used by HTTP: scheme, authority (registered name, IPv4, IPv6, or IPvFuture with optional port, without userinfo), and absolute path with optional query or empty path. Fragments, relative references, and reference resolution are out of scope. |
| [RFC 7541](https://www.rfc-editor.org/rfc/rfc7541) HPACK | Implemented | `iku_field_coding` | Prefixed integers (§5.1) and static Huffman payloads (§5.2, Appendix B). Integers retain extra continuation octets; the caller sets decoded string limits. |
| [RFC 8441](https://www.rfc-editor.org/rfc/rfc8441) Bootstrapping WebSockets with HTTP/2 | Implemented | `iku_semantics_extended_connect`, `iku_pseudo_headers_extended_connect`, `iku_semantics` | `:protocol` pseudo-header and Extended CONNECT request form (§4). SETTINGS negotiation belongs to the HTTP version. |
| [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110) HTTP Semantics | In progress | `iku_semantics`, `iku_uri` | Checked value types for message heads: tokens, field names/values/sections, methods, status codes, request targets, request/response heads, and `Content-Length`, `Host`, `TE`, and `Connection`. Content negotiation, conditional/range requests, caching, and authentication are not covered. |
| [RFC 9113](https://www.rfc-editor.org/rfc/rfc9113) HTTP/2 | Implemented | `iku_pseudo_headers`, `iku_semantics` | Parts shared with HTTP/3: field names/values (§8.2), connection-specific fields, `TE`, `Cookie` joining, and pseudo-headers (§8.3). |
| [RFC 9114](https://www.rfc-editor.org/rfc/rfc9114) HTTP/3 | Implemented | `iku_pseudo_headers`, `iku_semantics` | Shared semantics for §4.2 and §4.3. |
| [RFC 9204](https://www.rfc-editor.org/rfc/rfc9204) QPACK | Implemented | `iku_field_coding` | Prefixed integer and Huffman codecs (§4.1). |
| [RFC 9220](https://www.rfc-editor.org/rfc/rfc9220) Bootstrapping WebSockets with HTTP/3 | Implemented | `iku_semantics_extended_connect`, `iku_pseudo_headers_extended_connect`, `iku_semantics` | Extended CONNECT request form. |
| [RFC 9297](https://www.rfc-editor.org/rfc/rfc9297) HTTP Datagrams and the Capsule Protocol | Implemented | `iku_capsule` | Section 3 capsule headers/values, `Capsule-Protocol` field, and forbidden message fields. HTTP Datagrams belong to the HTTP version. |
| [RFC 9651](https://www.rfc-editor.org/rfc/rfc9651) Structured Field Values for HTTP | Implemented | `iku_structured_fields` | Items, lists, and dictionaries with all bare item types (including dates and display strings). Passes the HTTP working group test vectors. |
| [draft-ietf-webtrans-http2-16](https://datatracker.ietf.org/doc/draft-ietf-webtrans-http2/16/) WebTransport over HTTP/2 | In progress | `iku_web_transport` | Capsule type code points, `WT_MAX_DATA`, `WT_MAX_STREAMS`, `WT_DATA_BLOCKED`, `WT_STREAMS_BLOCKED`, and application protocol negotiation fields. HTTP/2-only capsule payloads are not decoded. |
| [draft-ietf-webtrans-http3-17](https://datatracker.ietf.org/doc/draft-ietf-webtrans-http3/17/) WebTransport over HTTP/3 | In progress | `iku_web_transport` | Capsule type code points, `WT_CLOSE_SESSION`, `WT_DRAIN_SESSION`, flow-control capsules (§5.6), and `WT-Available-Protocols` / `WT-Protocol` (§3.3). Limit accounting belongs to the session layer. |

## Development

Install [rustup](https://rustup.rs/) and Python 3. `rust-toolchain.toml` pins `nightly-2026-12-22` with `rustfmt`, `clippy`, and the `x86_64-unknown-none` target. Run commands from the repository root so `rustup` selects the pinned toolchain. `iku_capsule` requires the nightly feature `impl_trait_in_assoc_type`, and `iku_web_transport` additionally requires `const_precise_live_drops`.

`serde_json` is used only as a development dependency of `iku_structured_fields` to run the HTTP working group test vectors in [`crates/iku_structured_fields/tests/vectors/`](crates/iku_structured_fields/tests/vectors/README.md) (BSD 3-Clause).

Build local API documentation:

```sh
cargo doc --workspace --all-features --no-deps --open
```

Run the full repository verification script from the repository root:

```sh
scripts/check.sh
```

`scripts/check.sh` verifies dependency pins against `Cargo.toml` and `Cargo.lock`, runs `cargo fmt --all --check`, Clippy on each package and on the workspace with all features, unit/integration tests and doctests (default and all features), documentation generation with `--all-features` and `-D warnings`, and `x86_64-unknown-none` `no_std` builds for every `no_std` package (including `iku` with `--no-default-features` and `--all-features`). Cargo honors standard environment variables such as `CARGO_NET_OFFLINE`, `CARGO_BUILD_JOBS`, `RUST_TEST_THREADS`, and `CARGO_TARGET_DIR`.

## Fuzzing

The separate [`verification/iku-fuzz`](verification/iku-fuzz) workspace exercises the public APIs with `cargo-fuzz` and libFuzzer across six targets (`capsule`, `structured_fields`, `uri`, `fields`, `pseudo_headers`, and `web_transport`). With `cargo-fuzz` installed, run from the repository root using a writable corpus directory before the checked-in seeds:

```sh
fuzz_dir=verification/iku-fuzz
for target in capsule structured_fields uri fields pseudo_headers web_transport; do
    mkdir -p "$fuzz_dir/corpus/$target"
    cargo fuzz run --fuzz-dir "$fuzz_dir" "$target" "$fuzz_dir/corpus/$target" "$fuzz_dir/seeds/$target" -- -max_total_time=60
done
```

To replay a single seed input:

```sh
cargo fuzz run --fuzz-dir verification/iku-fuzz uri verification/iku-fuzz/seeds/uri/authority-ipv6
```

## License

Software and code examples are licensed under either [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option. The Huffman code table carries the [IETF notice for RFC 7541](crates/iku_field_coding/LICENSE-RFC7541). Explanatory documentation is licensed under [CC BY 4.0](LICENSE-CC-BY). Contributors retain copyright in their contributions. Project names and logos are not licensed as trademarks by these licenses.
