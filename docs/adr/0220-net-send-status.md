# ADR 0220 — `net::send_status`: the cause of a failed send

**Status:** Adopted (2026-12-11).

## Context

`net::send` returns the count written or `-1` on any error. On a
non-blocking descriptor a full send buffer (`EAGAIN`) and a dead peer
(`EPIPE`, `ECONNRESET`) are both `-1`, so an epoll server cannot tell
"wait for write readiness" from "close this connection". Review BE found
that the reference's new `epoll_mod` advice ("or gives `-11`") could not
be followed with `send`, and that following it on `-1` would keep
re-arming a dead connection. ADR 0165 solved the same problem for
receiving with `recv_status`.

## Decision

```cave
pub extern "C" fn send_status(fd: i32, buf: &bytes, off: i32, n: i32) -> i64
```

The same arguments and range check as `send`. Returns the count written
(`>= 0`, possibly fewer than `n`) or `-errno`: `-11` when the buffer is
full (or a `set_send_timeout` bound passed), `-32` once the peer closed,
`-104` for a reset, `-22` (`EINVAL`) for a range outside `buf`. `send`
is unchanged. `net::is_would_block` and `net::is_reset` (ADR 0166) name
the results. Like `send`, it never raises `SIGPIPE` (`MSG_NOSIGNAL`).

## Evidence

Test `net_send_status_reports_the_cause`: on loopback, a non-blocking
server descriptor filled until `send_status` gives `-11`
(`is_would_block`), while `send` gives `-1` for the same state; a bad
range is `-22`; after the client closes with unread data, `send_status`
gives `-104` or `-32`.

The reference's epoll section now sends with `send_status`, and the
shim comments no longer say `send` returns `-EAGAIN`.

## Also: `epoll_mod` write mode no longer asks for `EPOLLRDHUP`

Review BF found that a peer which sends its request, shuts down its
sending side and then reads slowly made the documented drain loop spin:
in write mode the descriptor was reported on every wait (`EPOLLRDHUP` is
level-triggered) while `send_status` kept giving `-11` (about 1.7
million iterations against about 1,500). Write mode now watches
`EPOLLOUT` only; `EPOLLHUP` and `EPOLLERR` are always reported, so a
full close or reset still wakes the loop and the next send names it.
Read mode keeps `EPOLLIN | EPOLLRDHUP`. Magma's one use (draining a
response) is unaffected except that a half-closed client no longer
spins it. Test `epoll_write_mode_ignores_half_close_but_reports_reset`
(the previous shim reports the half-close).
