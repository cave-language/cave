# ADR 0052 — Granite bounded HTTP/1.1 keep-alive

Status: adopted. Follows ADR 0051, whose benchmark showed a ~14k req/s ceiling
that was connection setup/teardown, not SQLite. Scope: bounded, opt-in HTTP/1.1
keep-alive for bodyless GETs on loopback, and the persistent-vs-new-connection
comparison that confirms the connection path was the ceiling.

## Context

Every `/counts` request used a fresh TCP connection — connect, accept, serve,
close. ADR 0051 isolated SQLite's cost (reuse landed) and left the remaining
ceiling at the connection path: the fixed (no-SQLite) route plateaued at the same
~14k as `/counts`. Keep-alive amortizes connect/accept/teardown across many
requests on one socket — the obvious next lever.

## Decision

### Reader and responder (Granite)

`read_request` now works on a persistent per-connection `carry` buffer and reports
keep-alive eligibility:

- `carry` **retains bytes already received past the previous request**, so a
  pipelined request that arrives in the same read is served without another
  `recv`. The consumed request is removed from `carry` after parsing.
- An **idle timeout** bounds the wait for the *next* request's first byte
  (`idle_ms`); once bytes arrive the existing whole-header deadline (`timeout_ms`)
  applies. A continuation that idles past `idle_ms`, or a peer close, returns `0`
  (close, no response); on the first request a no-data timeout is still `408`.
- Return codes: `200` a bodyless HTTP/1.1 GET the connection MAY keep alive; `205`
  well-formed but must **close** after responding — a framed body
  (`Content-Length`/`Transfer-Encoding`), HTTP/1.0, or `Connection: close`;
  `431`/`408`/`400` as before; `0` idle/closed.

`respond` gained a `keep` flag emitting `Connection: keep-alive` vs
`Connection: close`.

`accept_conn` sets **`TCP_NODELAY`** (new `net::set_nodelay`) on every accepted
connection. Without it, a kept-alive connection hits the ~40 ms Nagle/delayed-ACK
stall per request (measured: keep-alive collapsed to ~27 req/s); with it, small
request/response exchanges go out immediately. It is correct for all HTTP, not
just keep-alive.

### Policy (dashboard)

Keep-alive is **opt-in and bounded**: `serve`'s `max_reqs` (default 1 = one
request then close, the prior behavior) caps requests per connection, and
`idle_ms` (default 5000) caps idle between them — so one client cannot hold a
worker indefinitely. The connection loop keeps the socket alive only for a clean,
keepable `200` under the request budget; an error, a `205`, a 404, `/bulk`, or
reaching `max_reqs` closes it. Bodies are never consumed, so a framed body closes
the connection (we could not otherwise find where the next request starts).

## Verification

Through Quarry (gated on libsqlite3), on loopback (e2e tests):

- **Two requests on one socket**, sequential, the first advertising
  `Connection: keep-alive`, both bodies correct.
- **Two requests in a single write** (the second arrives in the same read) — both
  served correctly from the retained `carry`.
- **Idle expiry and recovery**: an idle connection is closed after `idle_ms`
  (400 ms in the test), and the next client is still served.
- **Body framing closes**: a GET with `Content-Length` is answered with
  `Connection: close` and the connection is closed.
- Default `max_reqs=1` preserves the exact prior single-request behavior (all
  earlier Granite/dashboard tests pass unchanged).

### Persistent vs new connection (8 clients, 2 s runs)

| route | workers | new-conn req/s (p95) | persistent req/s (p95) | speedup |
|---|---|---|---|---|
| fixed | 1 | 13,600 (0.60 ms) | 25,600 (0.04 ms) | 1.9× |
| fixed | 4 | 15,200 (3.83 ms) | **95,700 (0.05 ms)** | 6.3× |
| counts (reuse) | 1 | 11,000 (0.78 ms) | 17,300 (0.06 ms) | 1.6× |
| counts (reuse) | 4 | 15,000 (4.28 ms) | **63,900 (0.08 ms)** | 4.3× |

Persistent connections give **1.6–6.3× the throughput and ~10–50× lower p95**:
the ~14k ceiling ADR 0051 pointed at was indeed the connection path, and
keep-alive blows past it (to ~96k fixed / ~64k `/counts` at 4 workers). Prepared-
statement caching is deliberately left out so this isolates connection reuse at
the HTTP layer — and with the connection cost removed, the `counts` vs `fixed` gap
(64k vs 96k) is once more the ~26 µs SQLite statement work from ADR 0051, naming
the next lever.

## Consequences

Granite serves many requests per connection with a correct, bounded lifecycle
(idle and request caps, framed-body and `Connection: close` handling, pipelined
reads). Throughput on the dashboard workload is now connection-path-bound no more;
the next per-request cost is the SQLite statement preparation.

## Deferred

A per-worker cached/reset prepared statement (now the top per-request cost on
`/counts`); request bodies (POST) and larger routing; `SO_REUSEPORT`; TLS; and
non-loopback binding. A sampling profiler + Cave source-mapping remain the tool to
build when a profile-shaped question first needs them (ADR 0051).
