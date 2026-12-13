# ADR 0165 — `net::recv_status`

**Status:** Adopted (2026-12-09). Follows the opt-in status pattern of
`fs::write_status`.

## Context

The SMTP receiver evaluation (2026-12-09) reported that `net::recv` returns
`-1` for every failure, with no way to read `errno`. Checked: the shim
returns `recv(2)`'s result as it is. After `set_recv_timeout`, a timed-out
read, a reset connection and a closed descriptor all look the same. The
task needed only "timeout", so the agent treated every `-1` as one, but a
server that must answer `421` on a timeout and just close on a reset cannot
tell which happened.

## Decision

`net::recv_status(fd: i32, buf: &mut bytes) -> i64`:
- **Returns** the count read (`> 0`), `0` when the peer closed the
  connection, or `-errno` captured straight after the call.
- **Common values,** as Linux numbers them:
  - `-11` (`EAGAIN`): nothing arrived within the `set_recv_timeout` bound,
    or, on a non-blocking descriptor (`set_nonblocking`), nothing is ready
    yet;
  - `-104` (`ECONNRESET`), `-4` (`EINTR`) and `-9` (`EBADF`).
- **As with `recv`,** pre-size the buffer: on a blocking descriptor an empty
  buffer returns `0`, and on a non-blocking one with nothing ready it
  returns `-11`.
- **Opt-in:** `recv` is unchanged. Implemented by a new shim,
  `cave_net_recv_status`; no new dependency.

## Alternatives

- **Change `recv` to return `-errno`:** every existing caller that tests
  `n == -1` would silently treat other errors as data. Rejected.
- **An `errno()` accessor:** reading a global after the call is fragile, and
  any intervening call can change it.

## Tests

- **`net_recv_status_reports_the_cause`** (`crates/cave-cli/tests/e2e.rs`),
  one process over loopback:
  - `recv` gives `-1` on a timeout where `recv_status` gives `-11`;
  - then 2 bytes of data, `0` after the peer closes, and `-9` on the closed
    descriptor;
  - `-104` after the client closes with a byte it never read (the kernel
    resets the connection);
  - `-11` at once on a non-blocking descriptor with nothing ready.
- `-4` (`EINTR`) is not tested.
