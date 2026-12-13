# ADR 0166 — Names for `net`'s errno results

**Status:** Adopted (2026-12-09). Follows `fs::is_interrupted`, which
compares in C for the same reason.

## Context

`net` calls report a failure as `-errno` (`accept`, `recv_status`,
`shutdown_write`, `set_nonblocking`, …), but Cave has no names for errno
values. The Sonnet run of the SMTP receiver evaluation (2026-12-09) reported
this. Its program hard-codes `-4` and `-103` to retry `accept` on `EINTR` and
`ECONNABORTED`. Those are Linux's numbers; macOS's `EAGAIN` is 35, not 11.
The reference, since ADR 0165, also tells readers to compare `recv_status`
with `-11`.

## Decision

Four `pub fn`s in `net`, each taking a call's result as `i64` and returning
`bool`:
- **`is_would_block(n)`:** `-EAGAIN` or `-EWOULDBLOCK`. That is a timeout
  after `set_recv_timeout` (including an `accept` bounded that way), or
  nothing ready on a non-blocking descriptor.
- **`is_interrupted(n)`:** `-EINTR`.
- **`is_reset(n)`:** `-ECONNRESET`.
- **`is_aborted(n)`:** `-ECONNABORTED`, an aborted connection. BSD and macOS
  return it from `accept` for a pending connection reset before it was
  accepted. Linux usually returns such a connection instead, and its first
  read is a reset (`is_reset`); Linux's `accept(2)` also advises retrying on
  pending network errors such as `ENETDOWN` and `EPROTO`, which these
  helpers do not name.

Each compares in a C shim against the platform's constants. A non-negative
`n` is never any of them. An `i32` result such as `accept`'s is converted
with `as i64`. No new dependency.

## Alternatives

- **Constants such as `net::EAGAIN()`:** they invite `n == -net::EAGAIN()`
  everywhere and still miss that `EAGAIN` and `EWOULDBLOCK` may differ on
  some platforms.
- **A typed `NetError` enum and `Result` returns:** a larger change to every
  `net` signature. It may be right later; it needs its own design.

## Tests

- **`net_errno_helpers_name_the_results`** (`crates/cave-cli/tests/e2e.rs`),
  one process over loopback:
  - an `accept` bounded by a 100 ms receive timeout is would-block;
  - a timed-out `recv_status` is would-block and not a reset;
  - the reset from a client closing with unread data is a reset and not
    would-block;
  - `-4` and `-103` are interrupted and aborted (Linux numbers, in the test
    only);
  - a count of 5 is none of them.
