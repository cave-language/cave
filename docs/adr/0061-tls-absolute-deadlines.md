# ADR 0061 — TLS handshake and I/O under one absolute deadline

Status: adopted. Hardens ADR 0060 before SMTP is built on this transport. ADR 0060
bounded a TLS connection with the underlying socket's receive timeout. That is a
PER-READ timeout: a client that **trickles** handshake (or request) bytes resets it
on every byte, so neither the handshake nor a TLS read had a whole-phase deadline.

## Context

ADR 0060's two-worker stall test showed a spare worker can serve another client, but
left open how long the stalled worker stays occupied. A `SO_RCVTIMEO` on a blocking
socket bounds each individual read; `SSL_accept` (and `SSL_read`) loop reads
internally, so a trickle keeps them progressing indefinitely without ever exceeding
the per-read timeout. Granite already solved exactly this for plaintext HTTP reads
with a whole-phase **absolute deadline** (recompute the remaining budget before each
read); TLS needed the same, and so did the handshake.

## Decision

TLS connections are driven **non-blocking** with a poll loop against one absolute
deadline, in the `tls` shim (readiness/deadline handling stays in `std`; the budgets
stay in Granite):

- `accept_tls(ctx, fd, timeout_ms)` sets the socket non-blocking and loops
  `SSL_accept`; on `WANT_READ`/`WANT_WRITE` it `poll`s for readiness with the time
  **remaining to `deadline = now + timeout_ms`**. The whole handshake must finish
  within the budget — a trickle cannot extend it. The socket is left non-blocking.
- `cave_tls_recv(ssl, buf, len, timeout_ms)` and
  `cave_tls_send(ssl, buf, len, off, n, timeout_ms)` do the same for `SSL_read` /
  `SSL_write`: each call is bounded by one absolute deadline of `timeout_ms`.

Granite's I/O passes its **remaining per-phase budget** as `timeout_ms` to `c_recv`/
`c_send` (which it already recomputes before each read/write for the whole-header,
whole-body, and whole-response deadlines). So a TLS read or write honors the exact
same HTTP phase deadline as a plaintext one — the dispatch differs only in that a
plaintext `Conn` sets `SO_RCVTIMEO`/`SO_SNDTIMEO` to the budget and a TLS `Conn`
carries the budget into the poll loop. The dashboard passes the serve timeout as the
handshake budget; no separate socket timeout is set for TLS.

Readiness and deadline enforcement live in `std` (`tls`); the HTTP policy — what the
budgets are, keep-alive vs close — stays in Granite.

## Verification

Through Quarry on loopback (e2e tests):

- **Handshake absolute deadline** (`tls_handshake_obeys_one_absolute_deadline`): a
  SINGLE worker whose handshake is trickled (a valid TLS record header claiming a
  4096-byte handshake record, then one byte every 100 ms, so OpenSSL genuinely waits
  on the record) closes the connection at its ~500 ms budget — measured well after an
  immediate rejection and nowhere near the 8 s trickle — and the same worker then
  serves a trusted Fetch request. Without the whole-handshake deadline the worker
  would trickle forever and the request would never be served.
- **Reads and writes honor the HTTP phase deadlines**
  (`tls_reads_and_writes_honor_http_phase_deadlines`, a Python TLS client): over a
  completed TLS connection, a stalled request-header read is cut off within the
  budget (the server answers `408` / closes), and a slow-reading client of the 1 MiB
  `/bulk` response gets only a bounded prefix before the whole-response write deadline
  closes it (the full megabyte does not get through).
- ADR 0060's trusted/untrusted, two-worker stall, and plaintext-no-TLS tests still
  pass, as do the plaintext slow-client and write-deadline tests (the `c_recv`/
  `c_send` budget change is behavior-preserving for plaintext). 473 workspace tests.

## Consequences

A TLS client cannot occupy a worker past the configured budget at any phase —
handshake, request read, or response write — just as a plaintext client cannot. The
transport is ready for request/response protocols (SMTP next) where a peer trickling
bytes is a routine liveness concern.

## Deferred

Public (non-loopback) binding remains deferred until these bounds are in place — now
they are. Still later: mTLS, SNI/multi-cert, TLS for the non-cached serve modes, and
SMTP/IMAP over this transport.
