# ADR 0050 — Granite bounded concurrency (prefork workers)

Status: adopted. First concurrency slice for Granite (ADR 0049), the webserver
Quarry. Scope: a fixed pool of process workers that share the listening socket,
each with its own SQLite connection, so requests are handled in parallel on
loopback without committing Cave to a thread-sharing model.

## Context

The single-worker baseline (ADR 0049) saturates near ~5,600 req/s with latency
rising linearly under load — one serial worker. Before any thread-sharing model,
the cheapest way to get real parallelism is **prefork**: fork N copies of the
server that all `accept` on the same inherited listening descriptor. Each worker
is an isolated process with no shared mutable state, so there is nothing to
synchronize; the only shared kernel object is the listening socket, which the
kernel already hands to one idle worker per connection.

Closeout from ADR 0049, verified here: `respond` computes one deadline and passes
that **same** deadline to both the header write and the body write, so the whole
response is bounded by one `timeout_ms`, not two.

## Decision

### Platform pieces in `std` (`proc`)

- `proc::fork()` — `fork(2)`; child pid in the parent, `0` in the child, `-errno`
  on failure. The program is single-threaded and does no `exec`, so the child
  keeps running Cave code directly (a `fork` with no `exec` is safe without the
  async-signal-safe restriction that a multithreaded fork would impose).
- `proc::set_pdeathsig_term()` — `prctl(PR_SET_PDEATHSIG, SIGTERM)`.
- `proc::self_pid()` / `parent_pid()` — for the fork/arm race guard below.
- `proc::wait_any()` — blocking `waitpid(-1)`, for the supervisor to reap.
- `proc::exit_now()` / `sleep_ms()` — worker self-exit and a test-only delay.

### Granite `prefork` + `supervise`

`prefork(n, arm_delay_ms) -> i32`, called once after listening, returns a **role**:
`1..n` in a worker (run the accept loop on the shared listening descriptor) and
`0` in the **supervisor** (run `supervise(lfd)`). `n <= 1` returns `1` with no
fork — a single process is its own worker, exactly the ADR 0049 baseline. So for
`n >= 2` the shape is one supervisor plus `n` workers; the kernel hands each
connection to one idle worker, and there is no shared state across the fork except
the inherited socket.

Two lifecycle gaps are closed:

- **The fork/arm race.** `PR_SET_PDEATHSIG` only fires on a *future* parent death,
  so a worker that is killed-parent'd in the window between `fork` and arming the
  signal would be orphaned. Each worker, right after arming, compares
  `parent_pid()` to the server pid captured before the fork; if they differ the
  parent already died, so the worker calls `exit_now`. Either the signal armed in
  time (kernel kills it) or the guard catches it (it exits itself). `arm_delay_ms`
  only widens this window for the test and is `0` in production.
- **Reaping a live worker.** `supervise` loops on `wait_any()`, so a worker that
  dies while the server runs is collected by the supervisor (no zombie); the other
  workers keep serving. On shutdown the workers die with the server
  (`PR_SET_PDEATHSIG`, even under SIGKILL of the supervisor) and are reaped by the
  supervisor or, once it too is gone, the init subreaper. Automatic respawn is
  deferred.

### Dashboard

`serve <db> <label> <portfile> [timeout_ms] [workers] [fork_delay_ms]` gains an
optional `workers` count (default 1; `fork_delay_ms` is the test knob). Each
worker opens its own SQLite connection **per request** inside `load_counts`
(open → read → close), so concurrent workers are just concurrent SQLite readers
(shared-lock reads; no writer on the serving path). No handle crosses the fork.

## Verification

Through Quarry (gated on libsqlite3), on loopback:

- **Spare worker during a stall**: with 2 workers and a 2000 ms header deadline,
  one client sends half a header and holds it (occupying a worker); a `/counts`
  request is still served `200` with the exact body in **< 1 s** (≈0.8 ms) — far
  inside the stalled client's 2000 ms deadline (one worker would wait ~2000 ms).
- **Fork/arm race leaves no orphans**: a 4-worker server with a 500 ms pre-arm
  delay is killed inside that window; every worker still exits (the race guard
  notices the parent is gone), none orphaned.
- **Supervisor reaps a killed worker**: with 4 workers, killing one leaves it
  fully gone from `/proc` (reaped by the live supervisor, not a zombie), 3 workers
  remain, and the endpoint still serves the exact `/counts` body.
- **Shutdown reaps every worker**: a 4-worker server has exactly 4 children under
  the supervisor; after the supervisor is killed, all four worker pids disappear.
- **Throughput / p95 / memory** (loopback `GET /counts`, new connection per
  request, multi-**process** load generator with headroom, two 2 s runs):

  | workers | combined RSS | 1-client req/s | 8-client req/s | 8-client p95 | 16-client req/s |
  |---|---|---|---|---|---|
  | 1 | 6.7 MiB | ~4,100 | ~5,600 | 1.57 ms | ~5,500 |
  | 2 | 10.6 MiB | ~4,000 | ~11,200 | 0.80 ms | ~11,200 |
  | 4 | 15.8 MiB | ~3,940 | ~14,000 | 2.1 ms | ~14,300 |
  | 8 | 26.9 MiB | ~3,850 | ~14,000 | 2.7 ms | ~14,400 |

  With a load generator that has headroom (separate client processes, not GIL-
  bound threads), the earlier ~10k plateau is gone: **2 workers ≈ double the
  single-worker rate** (5.6k → 11.2k) and halve p95, **4 workers reach ~14k**
  (~2.5×), then throughput **plateaus near ~14k** from 4 workers up and 8-client
  p95 *grows* past 2 workers (0.80 → 2.1 → 2.7 ms). The knee at ~4 workers and the
  rising tail point at a shared per-request cost — most likely the SQLite
  open/close on one file plus connection setup/teardown — as the next bottleneck,
  not worker count. Memory grows ~linearly (supervisor + ~2.7 MiB/worker).
  Indicative single-machine loopback, not a cross-language benchmark.

## Consequences

Granite handles requests in parallel with a trivially-correct isolation model
(independent processes, per-request SQLite) and a complete lifecycle: workers die
with the server, the supervisor reaps a worker that dies mid-run, and the
fork/arm race cannot leak an orphan. The benchmark now shows real scaling to ~14k
req/s (≈2.5× the single worker) and names the next target: the per-request
open/teardown cost, not more workers.

## Deferred

Automatic worker respawn on crash (the supervisor reaps today, it does not
replace); the per-request bottleneck the benchmark exposed (persistent per-worker
SQLite handles and/or connection reuse); dynamic sizing; a shared accept mutex or
`SO_REUSEPORT` if accept contention appears; and the still-deferred keep-alive,
TLS, request bodies, and non-loopback binding (ADR 0049). A general Cave
thread-sharing model remains out of scope — the point of prefork is concurrency
without it.
