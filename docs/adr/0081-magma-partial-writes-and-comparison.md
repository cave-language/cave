# ADR 0081 — Magma: partial writes, a slow-reader guarantee, and a measured comparison

Status: adopted. Extends ADR 0080. The Magma loop now carries **explicit partial
read AND write state**, so a client that reads its response slowly cannot block a
ready connection any more than a client that sends its request slowly. A
side-by-side comparison against a Granite-style single worker, over one fixed
plaintext route, measures where that helps: under slow clients the single worker's
tail latency collapses while Magma's is unaffected; under pure fast load the
blocking worker is marginally faster.

## Context

ADR 0080 proved one worker can wait on many connections and serve a ready client
while a *sender* stalls. The write side was the obvious gap: the first slice drained
the response with a blocking loop, which on a non-blocking socket would stall the
whole loop against a slow *reader*. A real server must make progress on whichever
connections are ready in **both** directions. And before widening Magma's API, the
project wanted evidence — throughput, tail latency, memory — for where a readiness
loop actually beats the existing process-worker model.

## Decision

**Partial writes with explicit per-connection state.** Each connection now has a
`phase` (reading / writing) and a `wrote` offset. On a complete request the loop
switches the connection to the writing phase and drains the response with
non-blocking `send`s; when `send` cannot take more (a slow reader, `EAGAIN`), the
connection is switched to wait for write-readiness via a new `std::net` primitive
`epoll_mod(epfd, fd, write)` (`EPOLL_CTL_MOD` between `EPOLLIN` and `EPOLLOUT`), and
the loop moves on to others. Because the connection's `phase` records what it is
waiting for, `epoll_wait1` returning a bare fd is enough to dispatch it. The
response is a single **shared** buffer; a connection needs only its scalar `wrote`
offset, so `Conn` stays copyable and the table operations from ADR 0080 are
unchanged. A connection that misses its deadline in either phase is still closed.

**A comparison harness over one fixed plaintext route** (`packages/magma/bench`).
One app serves the identical response two ways, selected by `mode`:

- `worker` — a Granite-style single worker: blocking `accept`, blocking `recv`
  (with the read deadline), blocking `send` (with a send deadline), one connection
  fully handled before the next. This is what `prefork(1)` runs.
- `magma` — the readiness loop above.

Everything else (the request read, the response bytes, the deadline, the socket
options including an optional send-buffer cap) is identical, so a head-to-head
isolates the I/O model. This is a *comparison harness*, not a flag inside
`granite.cave`: wiring Magma into Granite's real serve path needs the per-request
handler interface ADR 0080 deferred, so that integration is the next step, not this
one. The `worker` mode is a faithful reproduction of Granite's single-worker I/O
behaviour, which is what the comparison is about.

## Verification

**Slow-reader guarantee** — `magma_slow_reader_does_not_block_a_ready_connection`
(e2e): a client sends a full request then reads a ~40 KB response very slowly (the
server's send buffer capped so it cannot be handed off at once); while it drains, a
second client sends a request and reads it fully. The second completes in
< 1.5 s (≈ms in practice) while the slow reader is still reading, both are served,
and the loop reports `served=2`. This is the write-side mirror of ADR 0080's
stalled-sender test.

**Measured comparison** — `bench/magma_compare.py` against the two modes
(development machine, Gentoo Linux; representative of repeated runs — re-run on your
hardware; no superiority claim):

| Load | mode | throughput | p50 | p95 | peak RSS |
|---|---|---:|---:|---:|---:|
| **Fast** (3000 reqs, 40 conc, no stalls) | worker | ~12,000 req/s | ~3.0 ms | ~4.5 ms | ~1.35 MB |
| | magma | ~11,000 req/s | ~3.4 ms | ~6.0 ms | ~1.37 MB |
| **Stall** (4 slow readers + 200 fast, 20 conc) | worker | **~21 req/s** | ~3 ms | **~9,670 ms** | ~1.7 MB |
| | magma | **~7,200 req/s** | ~2.3 ms | **~3.3 ms** | ~1.7 MB |

The evidence is clear and two-sided. With **no** stalls the blocking single worker
is a touch faster (less per-request overhead than epoll): ~12k vs ~11k req/s, p95
4.5 vs 6.0 ms. Under **slow clients** the single worker serializes behind each slow
drain — fast-request p95 blows up to ~9.7 s and throughput falls to ~21 req/s —
while Magma is essentially unaffected (~7,200 req/s, p95 ~3.3 ms). Peak RSS is within
noise between the two in both profiles. So Magma helps exactly where an async model
should: keeping a server responsive when some connections are slow, at a small
fixed cost when none are.

Full suite: 515 tests pass (ADR 0080's fixture test and the new slow-reader test
included); fmt + clippy clean. The `std::net` readiness surface adds no linked
library.

## Consequences

Magma now makes forward progress on reads and writes independently, so no single
connection — slow to send or slow to read — can stall the worker. The measured
comparison gives the project concrete grounds to integrate Magma into Granite
(behind a flag, once the handler interface exists) for workloads with slow or
numerous connections, while knowing the blocking worker remains the simpler, slightly
faster choice for uniformly fast ones.

## Deferred

The in-Granite opt-in flag (needs the per-request handler interface — closures or a
handler object); keep-alive and request bodies; TLS; multiple Magma workers and any
thread sharing; a readiness `recv`/`send` that distinguishes `EAGAIN` from a hard
error (the loop currently treats a stuck write as bounded by the deadline). The
next concrete step is the handler interface, then the Granite integration the bench
harness already models.
