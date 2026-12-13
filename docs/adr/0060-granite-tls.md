# ADR 0060 — TLS for Granite

Status: adopted. Scope: server-side TLS for Granite, over an established library
behind a narrow `std` interface, serving the dashboard's existing `/counts` endpoint
on loopback. HTTP framing, deadlines, and connection policy stay in Granite, in Cave.
Public binding and mail protocols are later slices.

## Context

Granite served plaintext HTTP. TLS advances the dashboard and is the transport that
will later carry SMTP/IMAP. The constraints: use an established TLS library (not
hand-rolled crypto); keep it behind a narrow `std` module; keep all HTTP in Granite;
and — critically — a **plaintext** Granite program must still build with **no TLS
dependency**.

That last constraint rules out Granite importing a `tls` module: in Cave's module
system, importing a module links its library for every consumer, so a `use tls` in
Granite would force libssl onto the echo app and every other plaintext Granite
program. Cave also has no interfaces, closures, or function values, so the transport
cannot be abstracted by passing operations in.

## Decision

### `tls` std module (OpenSSL)

A new built-in `tls` module (`std/tls.cave` + `std/tls_shim.c`) wraps OpenSSL,
server-side and narrow: `server_ctx(cert, key)` builds an `SSL_CTX` from PEM files;
`accept_tls(ctx, fd)` wraps an accepted socket and performs the handshake;
`close_tls`/`free_ctx` tear down. Handles are opaque i64 tokens. `-lssl -lcrypto` are
linked only when a program references `tls`. The module does **no HTTP** — it is the
record layer only.

### Transport dispatch without a `tls` import in Granite

Granite gains a `Conn { fd, tls }` (a TCP descriptor plus an optional TLS handle, 0 =
plaintext). Its I/O functions (`read_request`, `read_request_body`, `respond`, and
the internal header/body/write loops) now take a `&Conn` and dispatch record-layer
read/write: a plaintext `Conn` uses `net::recv`/`net::send`; a TLS `Conn` calls the
C symbols **`cave_tls_recv`/`cave_tls_send`**, which Granite declares `extern "C"`
but does **not** import from `tls`. Those symbols resolve two ways:

- In a program that uses `tls`, the `tls` shim defines them (the real
  `SSL_read`/`SSL_write`).
- In a program that uses `net` but not `tls`, the driver appends a tiny **fallback
  shim** (`std/tls_fallback_shim.c`) defining them as no-ops.

The driver picks exactly one (`uses_net && !requires_tls` → fallback; `tls` used →
the real shim), so the single generated translation unit never has both. A plaintext
Granite program thus links no TLS library, while the HTTP framing, the per-phase
deadlines, and the keep-alive/close policy all stay in Granite — only the record read
and write change with the transport. Socket timeouts always act on the underlying
`fd` (the TLS handle shares it), so one receive-timeout bounds a TLS read exactly as
it bounds a plain read, and the handshake can be bounded the same way.

### Dashboard: TLS serve path

`serve` gains optional `cert` and `key` arguments. With them, each worker builds a
TLS context after fork and runs the cached-statement accept loop over TLS: accept the
socket, bound the handshake by the socket timeout, `accept_tls`; on success serve the
`Conn`, then `close_tls` before closing the `fd`; on a handshake failure (including a
stalled peer) close and move on. The plaintext modes are unchanged.

## Verification

Through Quarry on loopback (e2e tests):

- **Trusted and untrusted** (`tls_granite_serves_counts_trusted_and_untrusted`): a
  Fetch client reads the **exact** `/counts` body over TLS with the test certificate
  trusted (`200` + byte-for-byte body), and the same self-signed certificate is
  **rejected** under the default trust store (a typed `Transport` error).
- **Stalled handshake** (`tls_granite_recovers_after_stalled_handshake`): a client
  that connects but sends no handshake occupies one worker (bounded by the handshake
  timeout); with a spare worker, a healthy client still completes its handshake and
  reads `/counts`.
- **Plaintext builds without TLS** (`granite_plaintext_builds_without_tls_dependency`):
  the echo app (plaintext Granite) builds and links neither libssl nor libcrypto,
  though Granite references the TLS record-layer symbols (resolved by the fallback
  stubs).
- The full Granite/dashboard/echo/TUI suite passes unchanged after the `Conn`
  refactor (471 workspace tests).

## Consequences

Granite serves HTTPS with OpenSSL behind a narrow `std` module and all HTTP in Cave;
plaintext Granite stays TLS-free. The `Conn` transport seam generalizes beyond HTTPS
— the same dispatch will carry TLS for the mail protocols later.

## Deferred

Public (non-loopback) binding; client-certificate / mTLS; SNI and multiple
certificates; TLS for the other serve modes (only the cached path is wired); session
resumption and tuning; and SMTP/IMAP over this transport. Chunked decoding and the
other pre-TLS deferrals stand (ADRs 0054/0058).
