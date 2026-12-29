# iku

iku provides the parts of HTTP shared across versions for Open Gensokyo Network, administratively supported by Starspun Works. It covers HTTP semantics (RFC 9110), the parts of a URI that HTTP uses (RFC 3986), structured fields (RFC 9651), the Capsule Protocol (RFC 9297) and the integer and Huffman codecs shared by HPACK and QPACK. The HTTP/3, HTTP/2 and HTTP/1.1 implementations of Open Gensokyo Network build on it.

The repository is at an early stage. The APIs are experimental and are not stable production APIs.

## Layout

Each package documents itself in its crate documentation; `cargo doc --workspace --no-deps --open` builds it. No package uses the standard library; all need `alloc`.

| Package | What it is | `no_std` |
| --- | --- | --- |
| [`crates/iku_semantics`](crates/iku_semantics/src/lib.rs) | The value types of HTTP semantics (RFC 9110) for the head of a message. | yes |
| [`crates/iku_semantics_extended_connect`](crates/iku_semantics_extended_connect/src/lib.rs) | The extended CONNECT request form (RFC 8441, RFC 9220). | yes |
| [`crates/iku_pseudo_headers`](crates/iku_pseudo_headers/src/lib.rs) | The typed pseudo-header fields shared by HTTP/2 and HTTP/3. | yes |
| [`crates/iku_pseudo_headers_extended_connect`](crates/iku_pseudo_headers_extended_connect/src/lib.rs) | The `:protocol` pseudo-header field of extended CONNECT. | yes |
| [`crates/iku_field_coding`](crates/iku_field_coding/src/lib.rs) | Prefixed integers and static Huffman coding for HPACK and QPACK. | yes |
| [`crates/iku_uri`](crates/iku_uri/src/lib.rs) | The parts of a target URI that HTTP uses (RFC 3986). | yes |
| [`crates/iku_structured_fields`](crates/iku_structured_fields/src/lib.rs) | Structured field values (RFC 9651), parsed and serialized. | yes |
| [`crates/iku_capsule`](crates/iku_capsule/src/lib.rs) | The Capsule Protocol (RFC 9297 §3). | yes |
| [`crates/iku_web_transport`](crates/iku_web_transport/src/lib.rs) | The parts of WebTransport that HTTP/2 and HTTP/3 share. | yes |

## Specifications

The table lists the parts of each specification implemented in iku. Each HTTP version implements the rest of its protocol.

| Specification | Status | Packages | Notes |
| --- | --- | --- | --- |
| [RFC 3986](https://www.rfc-editor.org/rfc/rfc3986) Uniform Resource Identifier (URI): Generic Syntax | Implemented | `iku_uri` | Only the parts of a target URI that HTTP uses: the scheme, the authority (a registered name, an IPv4 address, an IPv6 address or an IPvFuture literal, with a port) and either an absolute path with an optional query or an empty path. Fragments, relative references and reference resolution are not part of it. |
| [RFC 7541](https://www.rfc-editor.org/rfc/rfc7541) HPACK | Implemented | `iku_field_coding` | Prefixed integers (§5.1) and Huffman payloads (§5.2 and Appendix B). Integers retain any extra continuation octets. The caller sets the decoded string size limit. |
| [RFC 8441](https://www.rfc-editor.org/rfc/rfc8441) Bootstrapping WebSockets with HTTP/2 | Implemented | `iku_semantics_extended_connect`, `iku_pseudo_headers_extended_connect`, `iku_semantics` | The `:protocol` pseudo-header field and the extended CONNECT request form (§4). The SETTINGS parameter and the use for WebSockets are left to the HTTP version. |
| [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110) HTTP Semantics | In progress | `iku_semantics`, `iku_uri` | Checked value types for the head of a message: tokens, field names, field values and field sections, methods, status codes, request targets, and request and response heads, with the `Content-Length`, `Host`, `TE` and `Connection` fields. Content, content negotiation, conditional requests, range requests, caching and authentication are not covered. |
| [RFC 9113](https://www.rfc-editor.org/rfc/rfc9113) HTTP/2 | Implemented | `iku_pseudo_headers`, `iku_semantics` | Only what HTTP/2 and HTTP/3 share: field names and values (§8.2), connection-specific fields, `TE`, `Cookie` joining, and request and response pseudo-header fields (§8.3). Framing, streams and the rest belong to the HTTP/2 implementation. |
| [RFC 9114](https://www.rfc-editor.org/rfc/rfc9114) HTTP/3 | Implemented | `iku_pseudo_headers`, `iku_semantics` | As for RFC 9113, for §4.2 and §4.3. Framing, streams and the rest belong to the HTTP/3 implementation. |
| [RFC 9204](https://www.rfc-editor.org/rfc/rfc9204) QPACK | Implemented | `iku_field_coding` | The same integer and Huffman codecs as HPACK (§4.1). Each protocol handles its own string framing, tables and field representations. |
| [RFC 9220](https://www.rfc-editor.org/rfc/rfc9220) Bootstrapping WebSockets with HTTP/3 | Implemented | `iku_semantics_extended_connect`, `iku_pseudo_headers_extended_connect`, `iku_semantics` | The same request form as for RFC 8441. The SETTINGS parameter is left to the HTTP version. |
| [RFC 9297](https://www.rfc-editor.org/rfc/rfc9297) HTTP Datagrams and the Capsule Protocol | Implemented | `iku_capsule` | Section 3 only: capsule headers and values, the `Capsule-Protocol` field and the fields that the protocol forbids. HTTP Datagrams themselves are left to the HTTP version, and the value of a DATAGRAM capsule is not read. |
| [RFC 9651](https://www.rfc-editor.org/rfc/rfc9651) Structured Field Values for HTTP | Implemented | `iku_structured_fields` | Items, lists and dictionaries, with all bare item types including dates and display strings. Passes the HTTP working group's test vectors. |
| [draft-ietf-webtrans-http2-16](https://datatracker.ietf.org/doc/draft-ietf-webtrans-http2/16/) WebTransport over HTTP/2 | In progress | `iku_web_transport` | The capsule type code points, the values of WT_MAX_DATA, WT_MAX_STREAMS, WT_DATA_BLOCKED and WT_STREAMS_BLOCKED, and the application protocol negotiation fields that the draft takes from the HTTP/3 draft. The values of the capsules that only HTTP/2 uses are not read. |
| [draft-ietf-webtrans-http3-17](https://datatracker.ietf.org/doc/draft-ietf-webtrans-http3/17/) WebTransport over HTTP/3 | In progress | `iku_web_transport` | The capsule type code points, the WT_CLOSE_SESSION and WT_DRAIN_SESSION capsules, the flow control capsules (§5.6), and the `WT-Available-Protocols` and `WT-Protocol` fields (§3.3). Counting against the limits is left to the session. |

## Development

Install [rustup](https://rustup.rs/). The repository pins `nightly-2026-12-22` with rustfmt, Clippy and the `x86_64-unknown-none` target in `rust-toolchain.toml`, the toolchain that the other Open Gensokyo Network repositories use; run commands from the repository root so rustup selects this toolchain. `iku_capsule` and `iku_web_transport` use the nightly feature `impl_trait_in_assoc_type`, which crates that define `nitori_call` operations or implement the `nitori_codec` traits `DecodeOn` and `EncodeOn` enable. `iku_web_transport` also uses `const_precise_live_drops` so that `CloseSessionHeader::capsule_header` can move the header and its metadata out of the checked value in a const context. Packages remain unpublished (`publish = false`).

`snafu`, `nitori_bytes`, `nitori_iter`, `nitori_hetero`, `nitori_call`, `nitori_codec`, `nitori_io`, `nitori_tlv` and `sakuya_var_int` (the QUIC variable-length integers that the Capsule Type and Length use, from the sakuya repository) are Git dependencies pinned to specific commits in `Cargo.toml`. Cargo fetches them automatically.

`serde_json` is a development dependency of `iku_structured_fields` only, for the HTTP working group's structured-field test vectors in `crates/iku_structured_fields/tests/vectors/` (BSD 3-Clause; source commit and license in that directory's `README.md`).

From the repository root:

```sh
scripts/check.sh
```

It checks that the Git dependencies are locked at the sources `Cargo.toml` declares (it needs Python 3), formatting, Clippy on each package with default features and on the workspace with all features, the tests with default and all features, the doctests, the documentation with warnings denied, and a build on `x86_64-unknown-none` of every package whose `lib.rs` declares `no_std`. It runs every item even after a failure and exits 1 at the end if any failed. Cargo reads the usual environment variables, for example `CARGO_NET_OFFLINE=true`, `CARGO_BUILD_JOBS`, `RUST_TEST_THREADS` and `CARGO_TARGET_DIR`.

For development against local checkouts of SNAFU, nitori or sakuya, an ignored `.cargo/config.toml` may patch their Git sources to local paths under `[patch."https://github.com/opengensokyonet/snafu"]`, `[patch."https://github.com/opengensokyonet/nitori"]` and `[patch."https://github.com/opengensokyonet/sakuya"]`. Keep that configuration and the resulting lockfile changes out of commits; the committed lockfile records the public sources.

## Fuzzing

The separate [verification/iku-fuzz](verification/iku-fuzz) workspace exercises the public APIs with cargo-fuzz and libFuzzer, comparing them with reference code written from the specifications. The `capsule` target reads capsules from a segmented stream, checks headers, truncation, skipping and the bounds of values, and writes them back. The `structured_fields` target compares parsing and serialization of items, lists and dictionaries over one or several lines with a second implementation of RFC 9651. The `uri` target compares the scheme, authority and path with query with the grammar of RFC 3986. The `fields` target covers field names, values and sections, `Content-Length`, `Host`, `TE`, `Connection`, `Cookie` and the fields of the Capsule Protocol. The `pseudo_headers` target collects arbitrary lines as the pseudo-header fields of requests, extended CONNECT requests and responses, checks what is accepted and rejected against RFC 9114 and RFC 9220, and reads back what is written. The `web_transport` target covers the `WT_CLOSE_SESSION` and `WT_DRAIN_SESSION` capsules and the `WT-Available-Protocols` and `WT-Protocol` fields.

Cargo generates the lockfile of that workspace locally. With cargo-fuzz installed, run from the repository root. The writable corpus directory comes first, so the checked-in seeds stay as they are.

```sh
fuzz_dir=verification/iku-fuzz
for target in capsule structured_fields uri fields pseudo_headers web_transport; do
    mkdir -p "$fuzz_dir/corpus/$target"
    cargo fuzz run --fuzz-dir "$fuzz_dir" "$target" "$fuzz_dir/corpus/$target" "$fuzz_dir/seeds/$target" -- -max_total_time=60
done
```

To replay a saved input, pass its file path after the target, for example `cargo fuzz run --fuzz-dir verification/iku-fuzz uri verification/iku-fuzz/seeds/uri/authority-ipv6`.

## License

Software and code examples are licensed under either [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option. The Huffman code table carries the [IETF notice for RFC 7541](crates/iku_field_coding/LICENSE-RFC7541). Explanatory documentation is licensed under [CC BY 4.0](LICENSE-CC-BY). Contributors retain copyright in their contributions. Project names and logos are not licensed as trademarks by these licenses.
