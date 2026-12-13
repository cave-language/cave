# ADR 0053 — Keep-alive framing boundary and per-worker cached statement

Status: adopted. Follows ADR 0052 (bounded keep-alive) and ADR 0051 (SQLite
connection reuse). Two coupled hardening steps before request bodies: pin down the
connection-reuse boundary for bodyless GETs, and remove the last per-request SQLite
cost the keep-alive benchmark re-exposed.

## Context

ADR 0052 made the connection persistent and bodyless-GET keep-alive opt-in. Two
loose ends:

1. **The framing boundary.** A persistent connection must decide, per request,
   whether the next request can be read from the same socket. Bodyless → keep;
   framed body → close (we never consume bodies). But *ambiguous* framing —
   conflicting `Content-Length`, or `Transfer-Encoding` with `Content-Length` — is
   a request-smuggling vector: if the server guesses the body length wrong, bytes
   the server treats as a "next request" are attacker-controlled body, or vice
   versa. Header-name case and comma-separated `Connection` tokens must also be
   handled exactly.
2. **The last SQLite cost.** With the connection path amortized, ADR 0052's
   `/counts` vs fixed gap was again the ~26 µs per request of preparing and
   finalizing the SELECT (reuse, ADR 0051, kept the *connection* but still prepared
   per request).

## Decision

### Framing boundary (Granite `read_request`)

A new `header_count(buf, lo, hi, name)` counts header lines whose (case-folded)
name matches. Body framing is then classified from counts, not mere presence:

- `cl_n` = number of `Content-Length` lines, `te_n` = number of
  `Transfer-Encoding` lines.
- **Ambiguous** = `(te_n>0 && cl_n>0) || cl_n>1 || te_n>1`. Ambiguous framing is
  **rejected with `400` and the connection closed WITHOUT serving the resource.**
  `carry` (any pipelined bytes) is discarded on close, so a smuggled second request
  is never parsed.
- A single, unambiguous framed body (`cl_n==1` xor a single `Transfer-Encoding`)
  is well-formed but still unkeepable (we do not read bodies): served then closed
  (`205`), unchanged from ADR 0052.

Case-insensitivity and comma-separated tokens were already handled by the existing
`header_line_has`/`ci_contains` (used for `Connection: close`): a mixed-case
`CoNnEcTiOn: CLOSE` and a `Connection: keep-alive, close` both close the
connection. This slice adds the adversarial coverage that proves it, plus the
ambiguous-framing rejection. Scope stays bodyless GET.

### Per-worker cached prepared statement (dashboard, mode 3)

`prepare_counts(db)` compiles the `/counts` SELECT once; `load_counts_stmt(st, …)`
binds the label, steps once, reads the row, and **always resets** the statement —
on a hit, a miss, or a step error alike. The reset releases the statement's
implicit read transaction, so the next request re-reads the latest committed data,
including commits from other processes. A worker opens its connection and prepares
one statement after fork, and finalizes it on shutdown.

`serve` mode `3` (reuse connection + cached statement) is the **new default**.
Modes 0 (open per request), 1 (reuse, prepare per request), and 2 (fixed/no-SQLite)
remain for benchmarking. The SQL text in `prepare_counts` is byte-identical to the
one `load_counts_conn` prepares per request, so mode 1 vs mode 3 differ only by the
per-request prepare/finalize.

## Verification

Through Quarry (gated on libsqlite3), on loopback (e2e tests):

- **Framing boundary** (`granite_keepalive_framing_boundary`): mixed-case
  `Connection: close` and `close` in a comma-separated value are each served then
  closed; conflicting `Content-Length` and `Transfer-Encoding`+`Content-Length`
  each return exactly one `400`, close the connection, and **never serve the
  pipelined second request** sent in the same write.
- **Cached statement correctness**
  (`dashboard_cached_statement_sees_external_commit_and_closes`): a worker prepares
  one statement, reads `2`, another process commits `99`, and the second read on
  the **same** cached statement returns `99` — which only holds if the statement
  was reset after the first read (an un-reset statement steps past its one row to
  `DONE` and reports no row); finalize and close are clean (exit 0).
- All earlier Granite/dashboard keep-alive tests pass unchanged (456 workspace
  tests, +2).

### Cached vs prepare-per-request (8 persistent clients, `/counts`, 2 s × 3 reps)

| workers | mode 1 prepare/req (p95) | mode 3 cached (p95) | gain | mode 2 fixed ceiling |
|---|---|---|---|---|
| 1 | 19,200 (0.066 ms) | **22,000 (0.055 ms)** | +14.7% | 29,500 |
| 2 | 37,200 (0.068 ms) | **42,600 (0.057 ms)** | +14.6% | 56,900 |
| 4 | 71,500 (0.073 ms) | **79,800 (0.061 ms)** | +11.5% | 103,200 |

Caching the statement is a **repeatable +12–15% throughput** with lower p95 across
worker counts (med ≈ best over 3 reps), closing roughly a third of the remaining
gap to the no-SQLite ceiling. The gain is repeatable, so caching is landed as the
default (per the slice's "land it if repeatable" bar). The fixed route still bounds
the ceiling without a profiler.

## Consequences

The keep-alive connection boundary is now adversarially pinned for bodyless GETs:
ambiguous framing cannot smuggle a request past the parser. `/counts` no longer
prepares a statement per request; the per-request SQLite work is now just bind /
step / reset on a cached statement.

## Deferred

Request bodies (POST) and chunked decoding — needed before a non-ambiguous body can
be *served* rather than closed on; larger routing; `SO_REUSEPORT`; TLS; non-loopback
binding. A sampling profiler + Cave source-mapping remain the tool to build when a
profile-shaped question first needs them (ADR 0051/0052).
