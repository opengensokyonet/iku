# iku_pseudo_headers_extended_connect

The `:protocol` pseudo-header field contributed by Extended CONNECT ([RFC 8441](https://www.rfc-editor.org/rfc/rfc8441.html), [RFC 9220](https://www.rfc-editor.org/rfc/rfc9220.html)) for HTTP/2 and HTTP/3.

> **Early preview (`0.1.0-alpha.2`):** Experimental preview release. Public APIs may change before stability. Builds in `no_std` environments with `alloc` and forbids `unsafe` code. Also re-exported as `iku::pseudo_headers_extended_connect` from [`iku`](https://docs.rs/iku) when `extended-connect` or `pseudo-headers-extended-connect` is enabled.

Include `ProtocolField` once in the combined field list. `PseudoHeaderCollector::new` returns the collector directly and rejects duplicate names at compile time. An invalid `:protocol` value keeps its `TokenError` in the combined parser error sum, accessible through `nitori_hetero::ErrorSum::as_error`.

See [docs.rs/iku_pseudo_headers_extended_connect](https://docs.rs/iku_pseudo_headers_extended_connect) for API documentation.
