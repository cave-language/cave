# ADR 0157 — Graceful connection close: `net::shutdown_write` and Granite `close_conn_graceful`

**Status:** Adopted (2026-12-08).

## Context

The review of ADR 0156 noted that the records app ends a connection with a
plain `close()`. If the client has pipelined past the per-connection limit,
unread input is left in the socket, and closing a socket with unread input
makes the kernel send a reset (RST).

**Reproduced:** a client sent 101 requests and then 1 MiB of further input.
The records app answered 100 and closed. The client received all 100 answers
(80,195 bytes) on loopback, but its next read failed with `ECONNRESET` instead
of end-of-stream, on every run.
- Rust's `read_to_end` treats that as an error, and so do many HTTP clients.
- Over a real network, the reset can also destroy answers the client has not
  yet received.
- RFC 9112 §9.6 describes the remedy: close the sending half first, then read
  until the client closes, before fully closing.

`std::net` had no `shutdown`.

## Decision

```cave
// std::net
pub extern "C" fn shutdown_write(fd: i32) -> i32   // shutdown(fd, SHUT_WR): 0 or -errno

// granite
pub fn close_conn_graceful(fd: i32, linger_ms: i32) -> i32
```

**`close_conn_graceful`:**
1. Calls `shutdown_write`. The client then reads end-of-stream after the
   last answer.
2. Reads and discards input with a 4 KiB buffer until one of these happens:
   - the client closes (`recv` returns 0) or `recv` fails;
   - no input arrives for 100 ms (per-read `SO_RCVTIMEO`);
   - `linger_ms` elapse in total (monotonic deadline);
   - 16 MiB have been discarded.
3. Closes, and returns `close`'s result.

**Edge cases:**
- `linger_ms <= 0`, or a failing `shutdown_write`, closes at once.
- **A non-blocking descriptor:** `SO_RCVTIMEO` does not apply, so the first
  `recv` returns `EAGAIN` and the result is a plain close. The dashboard's TLS
  path leaves its socket non-blocking, so it first calls `net::set_blocking(fd)`
  after `close_tls` (added 2026-12-08, test
  `dashboard_tls_closes_gracefully_past_its_request_limit`; before that it kept
  `close_conn`, and a pipelining TLS client got a broken pipe).
- **A stop and continue (`EINTR`):** this ends the drain early, which is the
  same result as a plain close.

**Cost to the server:**
- A client that keeps the connection open but silent: about 100 ms.
- A client that keeps sending: at most `linger_ms`.
- A client that already closed: no wait.

**Scope:**
- The records app uses `close_conn_graceful(fd, 1000)` for every served
  connection.
- So do echo and the dashboard's plaintext accept loops, after the review of
  f992004.
  - The dashboard is reproduced: mode 0 got 3 answers, then `ECONNRESET`.
  - **Echo also reset the connection.** The first version of the test missed
    it because the reset surfaced on the client's 1 MiB write, whose result
    the helper ignored. Found in review: on Linux a socket error is reported
    once, so the later read was clean. Both tests now assert that the write
    succeeds, and with that echo reproduces too.
- `close_conn` is unchanged, and remains right for listening sockets and for
  connections known to have no pending input.

## Alternatives

- **`SO_LINGER` with a timeout:** it blocks `close` until data is
  acknowledged, but it does not consume unread input, so the reset still
  happens. Rejected.
- **Draining without a bound:** a client could hold a worker forever.
  Rejected, which is why both a time cap and a byte cap exist.
- **Doing it inside `send_response` after `set_close`:** this mixes the
  response writer with connection lifecycle. The caller already owns the
  close. Rejected.

## Tests

- **`records_pipelined_past_the_limit_gets_every_answer_and_a_clean_eof`**,
  three rounds: 101 pipelined requests plus 1 MiB of input. The client gets
  100 answers, exactly one `Connection: close`, and a clean end-of-stream. It
  fails on the previous app with `ECONNRESET` after all 100 answers.
- **`granite_graceful_close.rs`:**
  - an idle open client reads end-of-stream at once, and the close takes
    50..1000 ms;
  - a client sending every 20 ms is cut off at 1400..2900 ms with
    `linger_ms` 1500;
  - an already-closed client takes under 100 ms.
- **The records suite's run time is unchanged:** 12.65 s for 52 tests,
  against 12.14 s for 51 before.
