# iku

The parts of HTTP that every HTTP version shares, for Open Gensokyo Network, administratively supported by Starspun Works: the semantics of RFC 9110, the parts of a URI that HTTP uses (RFC 3986), structured fields (RFC 9651) and the Capsule Protocol (RFC 9297), each in a package of its own. The HTTP/3, HTTP/2 and HTTP/1.1 implementations of Open Gensokyo Network build on it.

The repository is at an early stage. The APIs are experimental and are not stable production APIs.

## Layout

Each package has its own documentation in its `src/lib.rs`; `cargo doc --workspace --no-deps --open` builds it.

- `crates/iku_pseudo_headers`: the typed pseudo-header fields shared by HTTP/2 and HTTP/3, with one slot for each field in the selection.
- `crates/iku_pseudo_headers_extended_connect`: the `:protocol` pseudo-header field of extended CONNECT (RFC 8441, RFC 9220).
- `crates/iku_semantics`: the value types of HTTP semantics (RFC 9110) for the head of a message, checked when they are constructed: tokens, field names, field values and field sections, methods, status codes, request targets, the protocol of an extended CONNECT (RFC 8441, RFC 9220), request and response heads, and the `Content-Length`, `Host`, `TE` and `Connection` fields.
- `crates/iku_semantics_extended_connect`: the extended CONNECT request form (RFC 8441, RFC 9220) for HTTP/2 and HTTP/3.
- `crates/iku_uri`: the parts of a target URI that HTTP uses (RFC 3986), checked when they are constructed: the scheme, the authority, and the path with the query.
- `crates/iku_structured_fields`: structured field values (RFC 9651): items, lists and dictionaries with their parameters and bare items, parsed from the lines of a field and serialized back; lists and dictionaries can also be read one member at a time.
- `crates/iku_capsule`: the Capsule Protocol (RFC 9297 §3): capsule headers and values read and written as `nitori_call` operations on a `nitori_io` byte stream, and the fields that the protocol reads and forbids.
- `crates/iku_web_transport`: the parts of WebTransport that HTTP/2 and HTTP/3 share (draft-ietf-webtrans-http3-17): the capsule types that WebTransport registers, the values of the WT_CLOSE_SESSION and WT_DRAIN_SESSION capsules, and the `WT-Available-Protocols` and `WT-Protocol` fields of application protocol negotiation (§3.3), read and set with `ReadField` and `SetField`.

No package uses the standard library; all need `alloc`.

## Request and response heads

`HeadTypes` selects the request control data, response control data and ordinary field line for a pair of heads. The HTTP request forms are alternatives in one flat sum. For example, a selection with extended CONNECT uses `Sum![Standard, Connect, Asterisk, ExtendedConnect]` for plain requests and `Sum![IndexedStandard, IndexedConnect, IndexedAsterisk, IndexedExtendedConnect]` for requests with compression policies. Extended CONNECT adds no response form. The corresponding status values are `StatusCode` and `WithIndexing<StatusCode>`.

Import the constructor trait for the form you need, such as `StandardRequests` for `standard`. The `HttpRequests::new` constructor accepts a method and a request target when all the ordinary HTTP forms are available. Constructing indexed control data from plain values allows indexing by default. To supply policies explicitly, use the corresponding indexed trait, such as `IndexedStandardRequests` for `standard_with_indexing_policy`.

`IndexedHttpRequestControl<M, S, A, P>` selects storage for the method, scheme, authority and path with query. Each defaults to `Bytes`. The URI target uses just `S, A, P`. The alternatives share `M` so that a generic reader can borrow a `Method<M>` from any of them. CONNECT and OPTIONS for the asterisk target borrow fixed method tokens. Extended CONNECT selects protocol storage separately. Use the constructor traits for fixed-method requests, with a result type when the method storage cannot be inferred.

On indexed control data, `indexing_ref()` borrows the policies, `indexing_mut()` lets you change them individually, and `indexing()` copies them. Both borrowed views support `IntoOwnedIndexing::into_owned`. Keep the indexed head when forwarding with compression. Converting an entire head with `try_into_plain()` drops the policies and joins repeated Cookie lines.

A reader can take a whole request or response through `RequestControl` or `ResponseControl`. With indexed control data, the corresponding indexed traits give access to its policies independently of the ordinary field lines.

Use `FieldView` to read a line that supplies checked names and values on demand. A reference to any `Field` implements this trait. The returned `FieldName` and `FieldValue` borrow the original storage without rereading it, even for segmented input. Use `Field` directly when you need references to the stored wrappers.

Use `FieldsView::rows` for all ordinary lines and `FieldsView::matching` to select one name. Each occurrence stays in section order. A line returned by `FieldRows::next` can borrow the iterator's scratch space. Use the line before advancing again. For a section or head that retains indexing policies, `indexed_rows` and `matching_indexed` provide `IndexedFieldRows`. Call `next_indexed` to get the name, value and policy together. Alternating `next` and `next_indexed` advances the same cursor.

Custom iterators can implement `nitori_iter::LendNext` on a mutable reference or adapt a regular iterator with `nitori_iter::FromIter`. A field collection can implement lookup with its own index or use `Matching::new` to scan its rows.

Use `ReadField` on a section or an entire head to read a field by its key. For example, `head.read_field(ContentLengthKey)` checks all lengths for agreement. A missing `Host` gives `Ok(None)`, an empty one gives `Ok(Some(HostField::Empty))` on the built-in heads, and repeated lines give an error. A custom head can lend an already checked value. A generic reader can call `Borrow::borrow` on either an owned or a borrowed result.

Use `ParseField<D>` when you already have the values of one field in section order. For example, `HostKey::parse_field(values)` consumes an iterator of `FieldValue<D>` and keeps the original storage in `HostField<D>`. A parser that joins byte sequences can require `Join` on its own storage type. The `Content-Length` parser compares numbers across lines without joining them.

Heads can implement `SetField<F, D>` to accept a complete typed value for a field key `F`. The input storage `D` defaults to `Bytes`. For fields that support appending one member at a time, `MemberField` describes the member type and `AppendMember` lets the head add it after the existing members. Adding a member need not add a line. Use `FieldSection::append` to append a complete line. A field definition in another package replaces a whole group by the same rules as the `ContentLengthKey` and `HostKey` setters described below: use `FieldSection::replace_group` on a section of lines without indexing policies and `FieldSection::replace_indexed_group` on a section of indexed lines.

`RequestHead` and `ResponseHead` forward each supported operation to the field section and return its result unchanged. These edits leave control data intact. For example, setting `Host` leaves the request target and its indexing policies unchanged even if the original `Host` supplied the target authority. The HTTP version is responsible for consistency between the target and the fields it writes.

On `FieldSection<FieldLine>` and `FieldSection<FieldLineWithoutIndexing>`, setting `ContentLengthKey` or `HostKey` replaces all occurrences with one line at the first occurrence's position, or appends it if the field was absent. The new line uses the field's serialized spelling. Other lines keep their relative order and policies.

For indexed lines, the new group inherits the strictest policy of all old lines of that name. Any `Never` takes precedence over `NoInsert`, which takes precedence over `Allow`. Only a field with no previous occurrence uses `FieldIndexing::default_for`.

If `set_field` or `append_member` returns an error, the head must still expose the same control data, field lines in the same order, indexing policies and typed read results. This includes any errors returned when reading the original fields.

## Pseudo-header values

Select a flat list of pseudo-header markers for `PseudoHeaderCollector`. The base part declares the HTTP fields. The extended CONNECT part contributes only `:protocol`. Each occupied slot holds a checked value and its indexing policy. The collector checks the name, direction, repetition and syntax of each field. Once the section is complete, pass the collector to `Part::request` in the selected package. With extended CONNECT enabled the result is a sum of the base request forms and extended CONNECT. An absent `:protocol` delegates to the base rules. For a response, use the base part's `Part::response` with either selection.

`into_control` moves the selected storage into indexed request control data. The HTTP version checks `Host` against `:authority` before the conversion. `HostField::from_indexed_fields` retains the policy of the actual line. Pass the checked host authority with its policy as a fallback in the storage selected for `:authority`. An explicit `:authority` always keeps its own policy. An ordinary CONNECT must supply `:authority` with a port.

Converting a control reference back to pseudo-headers clones the stored components. Specify the destination scheme, for example `RequestPseudoHeaders::<Uniform<Bytes>>::from(&control)`, because multiple storage selections can produce the same control type. Removing indexing policies moves the components and preserves borrowed inputs.

The default storage is `Uniform<Bytes>`. Implement `StorageFor<F>` to choose the storage of each marker `F` separately. For each call to `read_field`, every slot must be able to construct its storage from the same input type `V` via `From<V>`. Only the matching slot performs the conversion. The caller supplies one complete value.

The built-in decoders take the value from a direct in-memory receiver and replace it with its default even on a syntax error. This requires `AsBuf + Default + Unpin` on the selected storage. A raw `bytes::buf::Chain` works as input but lacks `Default` for use as this storage. The [segmented request test](crates/iku_pseudo_headers/tests/segmented.rs) shows how to keep both borrowed slices in the head without copying them. Constructing a checked value directly and encoding it do not require `Default`.

Raw access preserves the input spelling. When encoded, schemes and hosts are lowercase and ports use decimal digits without leading zeros. Method, path, query and protocol spelling are preserved. Comparisons and hashing ignore ASCII case in the scheme, host and protocol name. The protocol version is case-sensitive. Use `Authority::eq_normalized` to account for default ports, IP addresses and percent-encoded unreserved characters.

## Reading and writing capsules

A [`Capsule<T, P, M>`](crates/iku_capsule/src/capsule.rs) carries its header and a payload. Use `CapsuleType` for the raw type or choose a protocol enum that converts to and from the same `VarInt`. The type can change representation without touching the payload. A failed `try_into_type` returns the original capsule.

Decode a complete payload by selecting its type, or use `CapsulePayload` to keep the source and read the value in steps. An early end with bytes remaining means the capsule was truncated. Only a fully consumed payload returns its source through `into_source`. The [reading examples](crates/iku_capsule/tests/capsule.rs) also forward the original bytes to another stream.

`Capsule::new` uses a known payload length. `Capsule::new_async` queries the exact remaining length. Both choose the shortest encodings. Encoding a received capsule keeps its original header widths, limits output to the declared payload length and checks for a short write. The [output examples](crates/iku_capsule/tests/encoding.rs) show how ordinary writes and buffer loans share the byte budget.

### Capsule metadata

On success, `read_capsule_header` yields `Some(header)` at the start of a capsule or `None` if the stream ends between capsules. In `CapsuleHeader<M>`, the `capsule_type` and `length` fields each retain their original encoding width and the metadata of their own bytes.

For WT_CLOSE_SESSION, use `CloseSessionHeader::new(header)` to check the type and length. On success, keep the checked header as `checked` and pass `checked.without_metadata()` to `read_close_session`. This keeps the original metadata in `checked` and passes on both encoding widths and the checked message length. In the returned `CloseSession<M>`, the application error code and the UTF-8 message each carry their own metadata.

On output, `write_capsule_header` takes the header by value and `write_close_session_value` borrows the close value. The metadata field of each `Value` supplies the write options for just that field. The [capsule tests](crates/iku_web_transport/tests/capsule_metadata.rs) trace the byte positions and options through both operations.

## Development

Install [rustup](https://rustup.rs/). The repository pins `nightly-2026-11-25` with rustfmt, Clippy and the `x86_64-unknown-none` target in `rust-toolchain.toml`, the toolchain that the other Open Gensokyo Network repositories use; run commands from the repository root so rustup selects this toolchain. `iku_capsule`, `iku_web_transport`, `iku_pseudo_headers`, `iku_semantics` and `iku_uri` use the nightly feature `impl_trait_in_assoc_type`, which crates that define `nitori_call` operations or implement the `nitori_codec` traits `DecodeOn` and `EncodeOn` enable. `iku_web_transport` also uses `const_precise_live_drops` so that `CloseSessionHeader::capsule_header` can move the header and its metadata out of the checked value in a const context. Packages remain unpublished (`publish = false`).

`snafu`, `nitori_bytes`, `nitori_iter`, `nitori_hetero`, `nitori_call`, `nitori_codec`, `nitori_io` and `sakuya_var_int` (the QUIC variable-length integers that the Capsule Type and Length use, from the sakuya repository) are Git dependencies pinned to specific commits in `Cargo.toml`. Cargo fetches them automatically.

`serde_json` is a development dependency of `iku_structured_fields` only, for the HTTP working group's structured-field test vectors in `crates/iku_structured_fields/tests/vectors/` (BSD 3-Clause; source commit and license in that directory's `README.md`).

From the repository root:

```sh
cargo fmt --all --check
for package in crates/*/; do cargo clippy --locked -p "$(basename "$package")" --all-targets -- -D warnings; done
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-targets
cargo test --locked --workspace --all-targets --all-features
cargo test --locked --workspace --doc
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
for package in iku_semantics iku_semantics_extended_connect iku_pseudo_headers iku_pseudo_headers_extended_connect iku_structured_fields iku_capsule iku_web_transport; do cargo build --locked -p "$package" --target x86_64-unknown-none; done
```

The last command checks that the packages, and with them `iku_uri`, build without the standard library.

For development against local checkouts of SNAFU, nitori or sakuya, an ignored `.cargo/config.toml` may patch their Git sources to local paths under `[patch."https://github.com/opengensokyonet/snafu"]`, `[patch."https://github.com/opengensokyonet/nitori"]` and `[patch."https://github.com/opengensokyonet/sakuya"]`. Keep that configuration and the resulting lockfile changes out of commits; the committed lockfile records the public sources.

## License

Software and code examples are licensed under either [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option. Explanatory documentation is licensed under [CC BY 4.0](LICENSE-CC-BY). Contributors retain copyright in their contributions. Project names and logos are not licensed as trademarks by these licenses.
