# ADR 0167 — Public TLS reads and writes

**Status:** Adopted (2026-12-09). Adds two functions; changes no existing
program.

## Context

The `tls` module (ADR 0060) can build contexts, run a server or client
handshake (`accept_tls`, `connect_tls`) and tear a connection down, but
it had no function to read or write over the connection. The record layer
exists: `cave_tls_recv` and `cave_tls_send` in `std/tls_shim.c`, with one
absolute deadline per call (ADR 0061) and checked tokens (ADR 0153). But
Cave code reached them only by declaring the C symbols itself. Granite,
the SMTP client and the IMAP client each do that.

So a program outside those packages had no documented way to use TLS. That
is a gap for the flagship email work: an SMTP receiver needs STARTTLS. It
was found while choosing the next evaluation; `--inspect tls` listed a
handshake but no I/O.

## Decision

Two `pub fn`s in `tls`, wrapping the existing shims unchanged:
- **`recv_tls(ssl, buf: &mut bytes, timeout_ms) -> i64`:** reads at most
  `len(buf)` bytes, as `net::recv` does. It returns the count, `0` for a
  TLS close-notify, or `-1` for an error, an unclean close or the
  deadline.
- **`send_tls(ssl, buf: &bytes, off, n, timeout_ms) -> i64`:** writes `n`
  bytes from `off`, all or nothing. It returns `n`, or `-1` for an error,
  the deadline, or an `off`/`n` outside `buf`.

The names follow `accept_tls`, `connect_tls` and `close_tls`. Token misuse
stays exit 134 (ADR 0153).

**Follow-up (same day):** smtp and imap, which already import `tls`, now
call `recv_tls` and `send_tls`. Granite keeps its own `extern`
declarations on purpose. It never imports `tls`, so a plaintext Granite
server links no libssl. There, the symbols resolve to the no-op TLS
fallback shim that the compiler appends when a program uses `net` but
not `tls` (ADR 0060). imap still declares `cave_tls_now_ms`, the record
layer's clock, which `tls` does not expose.

## Alternatives

- **Leave TLS I/O to packages:** every TLS-using program would declare
  shim internals, with no documented contract.
- **Tell `-1` causes apart, as ADR 0165 did for `net`:** worth doing, but
  it changes the shim's results that three packages depend on. It needs
  its own decision.

## Tests

`tls_recv_and_send_are_public` (`crates/cave-cli/tests/e2e.rs`) mints a
certificate with `openssl` (it skips without it). One process forks:
- the child verifies the server as `127.0.0.1`, sends `ping` and reads
  `PING` back;
- the parent reads 4 bytes, echoes them upper-cased, reads the child's
  close-notify as `0`, and gets `-1` from an out-of-range `send_tls`.
