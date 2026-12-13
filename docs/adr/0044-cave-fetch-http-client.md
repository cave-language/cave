# ADR 0044 — Cave Fetch and the built-in `http` transport

Status: adopted. Builds on ADR 0043 (Quarry native-link requirements), ADR 0024/
0026 (the C FFI and built-in-module shims), ADR 0021 (`Result`/`Option`), and
ADR 0038/0041 (owning struct fields and sequence elements). Scope: a **synchronous**
HTTP/HTTPS client — `get` and `post`, request headers and a byte body, a response
with a status and an owned byte body, a timeout, and typed errors — as Cave's first
standalone package, built over a **narrow libcurl transport that lives in `std`**.
Async, streaming, redirects, cookies, connection reuse, response headers, and a
tunable size limit are deferred.

## Context

Cave Fetch is the first real package with a native dependency, and the first end-to-
end exercise of the Quarry workflow (a separate consumer building a package through
Quarry, ADR 0043). The project constitution requires that **every Quarry package be
implemented in native Cave**, with foreign-library bindings kept behind narrowly
scoped `std` (or runtime) interfaces — a Cave API over a foreign implementation in
the package itself does not satisfy the rule. So the libcurl binding belongs in
`std`, and the package is Cave over it. (An earlier draft put the adapter in the
package; the constitution change superseded that.)

## Decision

Two pieces, with a clean boundary:

### 1. `std/http` — the built-in transport (where libcurl is bound)

A new built-in module `http` (like `fs`/`proc`/`args`, injected by the driver when
referenced) exposes a **narrow synchronous transport** over libcurl:

```cave
pub extern "C" fn perform(method: i32, url: &bytes, hdrs: &bytes, body: &bytes,
                          out_meta: &mut bytes, timeout_ms: i64, ca: &bytes,
                          insecure: i32) -> i64 = "cave_http_perform"
pub extern "C" fn take_body(out: &mut bytes) -> i64 = "cave_http_take_body"
```

All libcurl handles, callbacks, header lists, and buffers live in the C shim
`std/http_shim.c`, appended to the generated translation unit like the other
built-in shims. The transport is intentionally minimal — method, URL, packed
headers, byte body in; status and owned body out — so HTTP *semantics* (a request/
response API, typed errors, headers as a list) live in packages, not in `std`. It
does enforce one safety invariant centrally: a **scheme allowlist** (only
`http`/`https`), rejected before any network I/O (ADR 0045), so no caller — any
entry point in any package — can drive libcurl into another protocol.

- **Two-call body handoff.** `perform` buffers the response body on the C side
  (bounded, 8 MiB) and writes the status and body length into an 8-byte `out_meta`;
  `take_body` then copies the body into a Cave buffer sized to the reported length
  and frees it. So Cave never pre-sizes a limit-sized buffer. The handoff buffer is
  a file-static, valid only because the transport is synchronous and single-
  threaded — a perform is always immediately followed by its take on the same
  thread.
- **Memory.** Every allocation in the shim is paired with its free; libcurl global
  state is initialized once with `curl_global_cleanup` via `atexit`, so a sanitized
  run ends clean. A **response-size limit** (8 MiB this release) is enforced in the
  write callback: exceeding it aborts the transfer and surfaces as `TooLarge`.

### 2. libcurl is linked only when `http` is used

The driver adds `-lcurl` to the link line **only when the program references the
`http` module** (the same gate that appends the shim). An ordinary Cave program
that never uses `http` links with no libcurl present. Depending on Cave Fetch pulls
`http` in transitively, so a consumer links `-lcurl` automatically; when libcurl is
absent the link fails with the actionable missing-library diagnostic naming `curl`
(ADR 0043).

### 3. `packages/fetch` — the client (pure Cave)

```cave
pub struct Response { status: i32, body: bytes }
pub enum FetchError { Transport, Timeout, TooLarge, BadRequest }
pub struct Options { timeout_ms: i64, ca: bytes, insecure: bool }
pub fn get(url: &str, headers: &[bytes], opts: &Options) -> Result<Response, FetchError>
pub fn post(url: &str, headers: &[bytes], body: &bytes, opts: &Options) -> Result<Response, FetchError>
```

The package has no C and no `link:` manifest — it is Cave over `http::perform`/
`http::take_body`. An HTTP response (including a non-2xx such as `404`) is a normal
`Ok(Response)` with an owned body; only a failure to obtain a response is an `Err`
(`Transport` — DNS/connection/TLS, including an untrusted certificate; `Timeout`;
`TooLarge`; `BadRequest`). The body is read by reference (`status`, `body_len`,
`body_byte`, `copy_body`, `body_eq`): returning `&bytes` is not possible and moving
a field out of the response is a partial move, still deferred. `Options` carry a
total `timeout_ms`, a `ca` bundle path (empty = system trust store), and `insecure`
(skip verification, for testing); `default_options()` is the safe default.

### Response headers (opt-in, preview-stable API preserved)

The shipped `get`/`post`/`Response` are unchanged. Reading the final response's
headers is a **separate opt-in API** so callers that construct or match the
preview types are untouched, and no `FetchError` variant is added (the header
limit reuses `TooLarge`):

```cave
pub struct Exchange { status: i32, body: bytes, raw: bytes }
pub fn get_with_headers(url, headers, opts) -> Result<Exchange, FetchError>
pub fn post_with_headers(url, headers, body, opts) -> Result<Exchange, FetchError>
```

An `Exchange` is the status, the owned body, and the captured header block;
`ex_status`/`ex_body_*` mirror the `Response` accessors, and `header_count`,
`header_name_at`, `header_value_at`, `header_name_is`, `header_get` (first,
case-insensitive), and `has_header` read the headers. The transport captures the
**final** response's headers **in received order with repeated fields preserved**
(`Set-Cookie`): names keep their original case but lookup is case-insensitive, and
values are bytes. Interim `1xx` headers are excluded — the shim resets its header
buffer on each status line, so only the last response's headers survive. **Chunked
`Transfer-Encoding` trailers are also excluded**: the shim marks the initial
header block done at its terminating blank line and ignores later header-callback
lines (the trailers), so `Exchange` is scoped to the final response's **initial**
header block — a trailer carrying a field already in the initial headers does not
change the lookup, and the body is unaffected. (A trailer-reading API is reserved
for later.) Header storage is bounded **separately** from the body (64 KiB);
exceeding it aborts the transfer and is `TooLarge`. The transport gained a `want_headers` flag (headers
are captured only when asked) and a `take_headers` call paired with `take_body`;
`perform`'s `out_meta` now also carries the header-block length.

### The capability boundary (where a missing capability goes)

**A Quarry package is native Cave. A capability the package needs that `std` lacks
is added to `std` first, behind a narrow interface, and the package is built on
it** — it is not implemented in another language inside the package. `std/http` is
the model: the foreign (libcurl) binding is a narrow `std` transport; Cave Fetch,
the package, is pure Cave over it. The trust that used to attach to a package's own
native link inputs (ADR 0043) now attaches to the `std` shim and the libcurl it
links: that foreign code runs with the program's privileges, so it is reviewed as
part of `std`.

## Consequences

Cave Fetch exercises the ordinary Quarry workflow end to end: a separate consumer
app builds through Quarry against the package (pure Cave), the compiler injects the
`http` shim and links `-lcurl` transitively, and a missing libcurl surfaces the
actionable diagnostic — all with the package carrying no C. Verified against a local
server: GET; POST with a binary body (NUL and high bytes round-trip); a custom
request header echoed; a non-2xx (`404`) returned as a normal response; a `Timeout`;
the 8 MiB response-size limit as `TooLarge`; and TLS with a trusted test certificate
(CA pinned → `200`) and an untrusted one (default store → `Transport`). The emitted
C plus the `http` shim plus libcurl run clean under ASan+UBSan+LeakSanitizer (GET and
POST). An **ordinary program builds with no libcurl**, and an http-using build on a
libcurl-less toolchain fails naming `curl` — both confirmed with a `cc` wrapper.
Response headers verified through the local-server Quarry test: case-insensitive
lookup, duplicate `Set-Cookie` preserved in order, interim `1xx` headers excluded,
and the 64 KiB header limit as `TooLarge`; the response-ownership invariant was
rerun with headers (a held response's body and headers stay intact across a
failing request) under leak detection.

## Deferred

Async and streaming bodies, redirects, cookies, connection reuse/pooling, a
caller-tunable size limit, and registry concerns (discovery, versioning,
provenance).
