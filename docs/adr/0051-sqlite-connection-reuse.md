# ADR 0051 — Isolating the per-request SQLite cost; connection reuse

Status: adopted. Follows ADR 0050 (prefork concurrency), whose benchmark left a
~14k req/s plateau and pointed at a shared per-request cost. Scope: a differential
measurement that isolates the cost of opening SQLite on every request, and the
decision to reuse one connection per worker. A "show me why" exercise: answer a
concrete performance question with evidence before changing anything.

## Context

The dashboard's `/counts` opened and closed a SQLite connection on every request
(ADR 0048/0050). Opening a database is not free — `open(2)`, reading the header,
taking a lock — so the question was how much of each request that costs, versus
the statement work and versus Granite's own request path.

## Method

Rather than reach for a profiler, compare three routes that differ by **one
factor each**, all returning a byte-identical body (verified: 165 bytes incl.
headers), under the same loopback load and worker counts:

1. **fixed** — a hardcoded `/counts`-shaped response, no SQLite at all (Granite
   request path + response only).
2. **open-per-request** — the current route: open → prepare → step → finalize →
   close, every request.
3. **reuse-per-worker** — one connection opened **after fork**, then prepare →
   step → finalize per request; no per-request open/close.

Routes 2 and 3 use the **identical** statement preparation (both call
`load_counts_conn`), so the only difference between them is the per-request
open/close. The route is a server `mode` so each runs in its own process under
identical conditions.

### Build flags and commands (reproducible)

```sh
cargo build --release -p cave-cli                       # the cave compiler (release)
target/release/cave build quarry/quarry.cave -o quarry  # the Quarry tool
quarry build --compiler target/release/cave \
    --manifest packages/dashboard/app/quarry.manifest    # the app (Cave -> C -> cc)
./quarry-out store db.sqlite mail.log 1577501 8737 1131 0 0   # seed one row
# serve <db> <label> <portfile> <timeout_ms> <workers> <fork_delay> <mode(0|1|2)>
python3 wbench3.py ./quarry-out db.sqlite <tmpdir>      # modes x {1,2,4} workers
```

The load generator is multi-process (separate client processes, not GIL-bound
threads) so it has headroom. The app is built at Quarry's default optimization
(not `-O2`), so absolute throughput is conservative; the **comparison between
routes** is what the method isolates and is independent of that.

## Results

Loopback, `GET /counts`, new connection per request (2 s runs):

| route | 1 worker, 1 client | 1 worker, 8 clients | combined RSS (1/2/4 workers) |
|---|---|---|---|
| fixed (no SQLite) | ~9,900 req/s | ~13,700 req/s | 5.2 / 7.6 / 9.9 MiB |
| reuse-per-worker | ~7,900 req/s | ~13,100 req/s | 6.6 / 10.3 / 15.7 MiB |
| open-per-request | ~4,000 req/s | ~5,500 req/s | 6.6 / 10.7 / 16.1 MiB |

Single-client throughput decomposes the per-request cost cleanly:

- Granite path + response (**fixed**): ~101 µs
- + prepare/bind/step/finalize (**reuse**): ~127 µs → **~26 µs** of statement work
- + open/close (**open**): ~250 µs → **~123 µs** of SQLite open/close

**The per-request open/close is the dominant cost (~123 µs, ~5× the statement
work).** At one worker under eight clients, removing it lifts throughput from
~5,500 to ~13,100 req/s (**~2.4×**), which meets the fixed-response ceiling
(~13,700) — so with reuse, **SQLite is no longer the bottleneck**. The fixed
route does **not** plateau at the open route's point, so the open/close genuinely
was the cost (no need to profile Granite yet). Memory is within noise between the
two SQLite routes (~one connection per worker).

## Decision

**Land connection reuse** as the default serving route (`mode 1`): each worker
opens one SQLite connection after fork and reuses it, preparing a fresh statement
per request. `mode 0` (open-per-request) and `mode 2` (fixed) remain as benchmark
routes.

## Verification

- **Byte-identical** responses across all three routes.
- **A reused connection sees another process's commit**: `reuse_check` opens a
  connection, reads `sent=2`, signals ready; another process commits `sent=99`;
  the same long-lived connection then reads `99` (each request is a fresh implicit
  read transaction) and the connection **closes cleanly** (exit 0). Covered by an
  e2e test. All prior Granite/dashboard tests pass with reuse as the default.

## The "show me why" note

The question was answered by **differential measurement**, not a profiler: three
routes differing by one factor attribute the cost directly to "open/close"
without mapping any samples back to source. That is the cheap, exact tool when
the hypotheses are known. `perf` is not available in this environment
(`/proc/sys/kernel/perf_event_paranoid` unreadable, no `perf` binary), so the
**next** question — what the shared ~14k req/s ceiling is (the fixed route hits
it too: connection setup/teardown, accept, loopback) — would need a sampling
profiler we do not yet have, and then a way to map samples back to Cave source
through the generated C symbol names. That source-mapping is the tooling worth
building when a profile-shaped question first actually requires it.

## Consequences

`/counts` is ~2.4× faster at one worker and no longer SQLite-bound; the next
performance lever is the connection path (keep-alive would amortize connect/accept
/teardown across requests), not SQLite or more workers.

## Deferred

Keep-alive to amortize the per-connection cost the fixed route exposed; a prepared
statement cached per worker (the ~26 µs statement work, now the larger of the two
SQLite costs); a sampling profiler and Cave source-mapping for profile-shaped
questions; and the standing TLS / request-bodies / non-loopback items.
