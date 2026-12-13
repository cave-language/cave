# dashboard

The SQLite-backed storage connector for the Cave mail dashboard
([ADR 0048](../../docs/adr/0048-sqlite-dashboard.md)) — the first storage slice.
It persists [Maillog](../maillog/README.md)'s aggregate counts for a completed
log and reads them back, giving a web server and TUI a real data source to build
on. The connector is native Cave over the built-in `sqlite` binding; all storage
policy (schema, parameterized statements, transactions, cleanup) lives here, and
only the narrow libsqlite3 FFI lives in `std`.

## What it stores

One row per log label in a `counts` table:

```sql
CREATE TABLE IF NOT EXISTS counts (
  log       TEXT PRIMARY KEY,
  sent      INTEGER NOT NULL CHECK(sent>=0),
  deferred  INTEGER NOT NULL CHECK(deferred>=0),
  bounced   INTEGER NOT NULL CHECK(bounced>=0),
  malformed INTEGER NOT NULL CHECK(malformed>=0),
  oversized INTEGER NOT NULL CHECK(oversized>=0)
);
```

The counts are **events, not messages** (Maillog's model). `INSERT OR REPLACE`
makes a re-store idempotent. Each write runs inside a transaction and the
database is closed on every path, so a rejected write (a negative count fails the
`CHECK`) rolls back cleanly and leaves no lingering handle. Only aggregate counts
are stored.

## Library API (`src/dashboard.cave`)

- `store_counts(path, label, &Counts) -> i32` — atomically store one row. `0` on
  success; a positive SQLite result code if the write was rejected (rolled back,
  any prior row intact); negative for open/schema failure.
- `store_pair(path, l1, &c1, l2, &c2) -> i32` — two rows in one transaction, both
  committed or both rolled back.
- `load_counts(path, label, &mut Counts) -> i32` — `1` if found (fills `out`),
  `0` if none, negative on error.
- `counts(s, d, b, m, o)` / `zero_counts()` build a `Counts`.

## Build and run

```sh
# from packages/dashboard (needs the cave compiler, quarry, and libsqlite3)
quarry build --compiler /path/to/cave --manifest app/quarry.manifest

# count a log with Maillog, store it, then reopen and read it back:
./app/quarry-out end2end /var/log/mail.log dash.db mail.log

# store/load explicitly, or exercise rollback:
./app/quarry-out store dash.db mail.log 1577501 8737 1131 0 0
./app/quarry-out load  dash.db mail.log            # prints the five counts
./app/quarry-out storeneg dash.db mail.log         # rejected write (prints 19), rolled back
./app/quarry-out pairbad  dash.db a.log b.log      # batch rollback (prints 19)

# serve one read-only HTTP endpoint (Granite) on loopback:
./app/quarry-out serve dash.db mail.log port.txt         # 1 worker (default)
./app/quarry-out serve dash.db mail.log port.txt 5000 4  # 5 s timeout, 4 workers
curl "http://127.0.0.1:$(cat port.txt)/counts"
# -> {"sent":1577501,"deferred":8737,"bounced":1131,"malformed":0,"oversized":0}
```

The `serve` verb exposes `GET /counts`, returning the five stored counts for the
configured label as JSON (`404` if there is no row), with `400`/`431`/`408` for a
malformed, oversized, or timed-out request. An optional fourth argument sets the
I/O timeout in ms (default 5000) — one deadline bounds the whole header read and
one bounds the whole response write (not just an individual send), so a slow,
stalled, or slowly-reading client cannot wedge the single worker; the next client
is still served. (A `GET /bulk` diagnostic route returns a 1 MiB body over a
small send buffer to exercise the write deadline.) An optional fifth argument
preforks that many Granite workers (default 1) for bounded concurrency — each
with its own SQLite connection — so a stalled client occupying one worker does
not delay others (ADR 0050). By default each worker **reuses one SQLite
connection** opened after fork (ADR 0051): a benchmark showed the per-request
`open`/`close` was ~123 µs — the dominant per-request cost — so reuse is ~2.4×
faster at one worker and leaves SQLite no longer the bottleneck. By default each
worker also **caches one prepared statement** (ADR 0053): prepared once after fork
and reset after every request, it drops the per-request prepare/finalize for a
repeatable **+12–15%** on `/counts`. An eighth `mode` argument selects the route:
`0` open-per-request, `1` reuse (prepare per request), `2` fixed/no-SQLite, `3`
reuse + cached statement (**default**). **Opt-in keep-alive** (ADR 0052): a ninth
`max_reqs` argument (default 1 = one request then close) serves up to that many
bodyless GETs per connection, with a tenth `idle_ms` (default 5000) bounding the
idle between them; persistent connections run **1.6–6.3× faster** with far lower
p95 (`TCP_NODELAY` is set on every connection). Ambiguous request framing
(conflicting `Content-Length`, or `Transfer-Encoding` with `Content-Length`) is
rejected with `400` and the connection closed, never parsed as a smuggled second
request (ADR 0053). **Optional TLS** (ADR 0060): an eleventh `cert` and twelfth `key`
argument (PEM paths) serve HTTPS instead of plaintext — each worker builds a TLS
context after fork and runs the cached path over TLS, the handshake bounded by the
I/O timeout so a stalled client cannot wedge a worker. The TLS record layer is
OpenSSL behind the narrow `tls` std module; the HTTP stays in Granite. It uses
[Granite](../granite/README.md) for HTTP and `net`/`tls` for the transport; loopback
only (non-loopback binding, client certs, and SNI are later slices).

```sh
# serve HTTPS with a (self-signed test) certificate on loopback:
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -keyout key.pem -out cert.pem \
  -subj "/CN=127.0.0.1" -addext "subjectAltName=IP:127.0.0.1"
./app/quarry-out serve dash.db mail.log port.txt 5000 2 0 3 1 5000 cert.pem key.pem
curl --cacert cert.pem "https://127.0.0.1:$(cat port.txt)/counts"
```

`load` prints the five counts (sent, deferred, bounced, malformed, oversized),
one per line, or exits 2 if the label has no row. Exit status: 0 success, 1
storage/read error, 2 usage (or `load` miss).

## SQLite is linked only when used

The binding lives in `std` (`sqlite`); the driver links `-lsqlite3` and appends
the C shim exactly when a program references `sqlite` (ADR 0048), so a Cave
program that never touches SQLite builds with none present.

## Verification

End to end (Maillog → SQLite → read back), persistence across separate process
runs, transaction rollback of a rejected write (single and batch), and cleanup
leaving the database usable — all checked through Quarry in
`crates/cave-cli/tests/e2e.rs`, gated on a linkable libsqlite3.

## Limits (slice 1)

Aggregate counts only; no time series, per-label history, or queries beyond
read-back; no TEXT-column reads or WAL. The HTTP endpoint serves a single
configured label; prefork concurrency and bounded keep-alive are in (ADRs
0050/0052/0053). Multiple endpoints, query/path parameters, request bodies, TLS,
and non-loopback binding are later slices.
