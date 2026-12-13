# ADR 0168 — `tls::recv_tls_status`

**Status:** Adopted (2026-12-09). Adds one function; changes no existing
program.

## Context

`tls::recv_tls` (ADR 0167) returns `-1` for an error, a closed connection
without a close-notify, and its deadline alike. Both agents in the TLS
line server evaluation (2026-12-09) reported this. ADR 0167 left it as an
open decision.

The difference matters to a server:
- **A deadline:** the peer is idle, and the program may keep waiting or
  time it out.
- **A close without a close-notify:** the peer is gone, and the last
  message may have been cut short.
- **Other errors:** a reset or a protocol error.

The IMAP client works around it with its own clock (`cave_tls_now_ms`).
`net` solved the same problem with `recv_status` (ADR 0165).

## Decision

Add `tls::recv_tls_status(ssl, &mut buf, timeout_ms) -> i64`, backed by a
new shim, `cave_tls_recv_status`. It returns:
- the byte count (> 0);
- `0` for a clean TLS close-notify;
- `-2` when nothing arrived before the deadline;
- `-3` when the peer closed the TCP connection without a close-notify;
- `-1` for any other error: an empty buffer, a reset, a protocol error.

The unclean close is recognised in two forms:
- **OpenSSL 3:** `SSL_ERROR_SSL` with reason
  `SSL_R_UNEXPECTED_EOF_WHILE_READING`. That is what this machine has
  (3.5.9).
- **OpenSSL 1.1:** `SSL_ERROR_SYSCALL` with no queued error and `errno`
  0. This branch is untested here.

The shim clears the OpenSSL error queue and `errno` before each read, so
an earlier error can't be misread.

`recv_tls` is unchanged, and so are Granite, smtp and imap. The codes are
small negative numbers, not errnos, because TLS failures are not all
system errors.

## Alternatives

- **Change `recv_tls`'s results:** three packages depend on `-1`; a new
  function keeps them as they are.
- **Return `-errno` as `net::recv_status` does:** a deadline and an
  unclean close have no errno, and a protocol error is an OpenSSL
  reason, not an errno.

## Tests

`tls_recv_status_tells_timeout_unclean_close_and_close_notify_apart`
(`crates/cave-cli/tests/e2e.rs`) forks a verifying client that connects
twice. Each time it idles 300 ms, so the server's 100 ms read is `-2`.
It then sends `hi`, which reads as `2`, and reads once with a short
timeout to drain the server's TLS 1.3 session tickets. The first time it
closes the socket without a close-notify (`-3`); the second time it sends
one (`0`).

Without that drain, the client's close comes with unread data, the kernel
sends a TCP reset, and the server reads `-1`. A first probe showed this.
The reset case is not in the test because it depends on the server
sending tickets.
