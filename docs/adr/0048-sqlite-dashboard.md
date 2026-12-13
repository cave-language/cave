# ADR 0048 — SQLite binding and the dashboard storage connector

Status: adopted. First storage slice of the dashboard pilot (CLAUDE.md §8 FFI,
§11 email workloads, §12 Quarry). Scope: a narrow built-in `sqlite` module in
`std` that links libsqlite3 on demand, and a native-Cave Quarry connector
(`packages/dashboard`) that persists Maillog's aggregate counts and reads them
back.

## Context

The dashboard needs a real data source: store the aggregate counts for a
completed log, then reopen the database and read them back, so a web server and
TUI can build on persisted data rather than recomputing. SQLite is the natural
embedded store. Per CLAUDE.md §8/§12 the foreign-library binding must live behind
a narrow `std` interface while the connector stays in Cave; per §8 the library is
linked only when used.

## Decision

### The built-in `sqlite` module (`std/sqlite.cave`, `std/sqlite_shim.c`)

Mirrors the `http` transport (ADR 0044): an embedded Cave module plus a
header-checked C shim, injected by the driver when a program references `sqlite`.
Using it makes the driver append the shim and add `-lsqlite3` to the link line —
and only then, so an ordinary program builds with no SQLite present.

The binding is deliberately narrow and synchronous:

- `open(path) -> Result<Db, SqlError>` / `close(Db) -> i32`.
- `exec(&Db, sql) -> i32` for SQL with no result rows: DDL, `BEGIN`/`COMMIT`/
  `ROLLBACK`, simple writes.
- `prepare(&Db, sql) -> Result<Stmt, SqlError>`, then `bind_int`/`bind_text` on
  1-based parameter indexes, `step`, `column_int` on 0-based columns, `reset`,
  and `finalize(Stmt)`.
- `changes(&Db)`, and the result-code helpers `ok()`/`row()`/`done()`.

**FFI shape.** Every shim function takes/returns fixed-width scalars and `&bytes`
(which the backend marshals as `(const uint8_t*, size_t)`); **no Cave struct
crosses the boundary**. A database/statement handle crosses as an `int64_t`
token — the `sqlite3 *` / `sqlite3_stmt *` pointer cast through `intptr_t` — and
the module wraps it in an opaque `Db`/`Stmt` so package code never sees the raw
integer. `open`/`prepare` return the handle (`> 0`) or `-rc` (`< 0`); other calls
return an SQLite result code. The shim includes the real `<sqlite3.h>`, so each
call is type-checked against SQLite's actual declaration (ADR 0026), and binds
text with `SQLITE_TRANSIENT` so no borrowed Cave buffer is retained past a call.

**Ownership.** `Db`/`Stmt` are plain copyable value structs; Cave has no
user-defined destructor hook, so they do **not** close on drop. `close`/
`finalize` are explicit. (They take the handle by value, but a copyable
value is not consumed: ADR 0152 makes any later use a runtime error.) Forgetting to close leaks the connection
until process exit but is not unsafe; the connector closes on every path. A
later slice may add an owning handle that closes on drop (as `File` does, ADR
0028) if the server path needs it.

### The dashboard connector (`packages/dashboard`, native Cave)

All storage policy lives here, in Cave, over the `sqlite` binding:

- Schema: `counts(log TEXT PRIMARY KEY, sent, deferred, bounced, malformed,
  oversized INTEGER NOT NULL CHECK(>=0))`. One row per log label; the `CHECK`
  turns a negative count into a rejected write.
- `store_counts(path, label, &Counts)` — open, ensure schema, `BEGIN IMMEDIATE`,
  one `INSERT OR REPLACE` via a parameterized statement, `COMMIT`; on a rejected
  write it `ROLLBACK`s and returns the SQLite code. Idempotent re-store.
- `store_pair(...)` — two writes in one transaction, both committed or both
  rolled back (multi-write atomicity).
- `load_counts(path, label, &mut Counts)` — parameterized `SELECT`, reads the
  integer columns; returns 1 (found), 0 (none), or a negative error.

Every path closes the database. The app (`packages/dashboard/app`) is the
end-to-end driver: `end2end <log> <db> <label>` counts the log with Maillog,
stores the counts, reopens, and prints the read-back row.

## Verification

Gated on a C compiler and a linkable libsqlite3 (header + library); skipped
cleanly otherwise. Built through Quarry (the app uses `sqlite` and depends on
`maillog`).

- **End to end + persistence across runs**: `end2end` on a synthetic log stores
  and reads back `sent=2, deferred=1, bounced=1`; a **separate** `load` process
  reads the same row from disk. A missing label is exit 2 with no row.
- **Rollback after a failed write**: storing a negative count is rejected with
  `SQLITE_CONSTRAINT` (19) and rolled back — the prior committed row is intact
  (the failed `INSERT OR REPLACE` did not delete it).
- **Transaction batch rollback**: a valid write followed by a rejected one in a
  single transaction rolls back **both** — neither row persists.
- **Cleanup on error**: after a failed write the database is closed, so a new
  process opens it, writes a different row, and reads it back; `PRAGMA
  integrity_check` is `ok`.
- **Conditional linking**: a program using `sqlite` links `libsqlite3.so`; a
  plain program does not. The full workspace suite passes with the new module
  wired into the driver.

## Consequences

Cave gains an embedded persistent store behind a narrow, auditable `std`
interface, and a first storage connector written entirely in Cave. The
counts-table model and the transaction/cleanup discipline set the pattern for the
dashboard's later reads.

## Deferred

Reading TEXT/BLOB columns (needs a buffered handoff like `http`'s `take_body`, or
`&mut bytes` forwarding from a Cave wrapper); an owning `Db`/`Stmt` that closes on
drop; richer error surfacing (`sqlite3_errmsg`); concurrency and WAL; and the
HTTP endpoint that exposes the same read-back as a first server workload (gated
on a listening-socket capability Cave does not yet have).
