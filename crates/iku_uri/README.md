# iku_uri

Target URI components used by HTTP ([RFC 3986](https://www.rfc-editor.org/rfc/rfc3986.html)), checked at construction: `Scheme`, `Authority`, `Host`, and `PathAndQuery`.

> **Early preview (`0.1.0-alpha.2`):** Experimental preview release. Public APIs may change before stability. Builds in `no_std` environments with `alloc` and forbids `unsafe` code. Also re-exported as `iku::uri` from [`iku`](https://docs.rs/iku).

## Installation

```toml
[dependencies]
iku_uri = "0.1.0-alpha.2"
```

## Quick start

**Runnable example**:

```rust
use core::net::Ipv6Addr;
use iku_uri::{Authority, Host, PathAndQuery, Scheme};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let scheme = Scheme::from_static("HtTpS")?;
    let explicit = Authority::new(b"Example.ORG:443")?;
    let implicit = Authority::new(b"example.org")?;
    let ipv6 = Authority::new(b"[::1]:8443")?;
    let target = PathAndQuery::from_static("/search?q=rust")?;

    assert_eq!(scheme.to_bytes(), b"https".as_slice());
    assert!(explicit.eq_normalized(&implicit, &scheme));
    assert_eq!(ipv6.host(), Host::Ipv6(Ipv6Addr::LOCALHOST));
    assert_eq!(ipv6.port(), Some(8443));
    assert_eq!(target.path(), b"/search");
    assert_eq!(target.query(), Some(b"q=rust".as_slice()));
    assert!(Authority::new(b"user@example.org").is_err());
    Ok(())
}
```

See [docs.rs/iku_uri](https://docs.rs/iku_uri) for API documentation.
