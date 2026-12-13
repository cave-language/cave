# ADR 0151 — `sqlite::errmsg`

**Status:** Adopted (2026-12-08).

## Context

In the SQLite evaluation, an agent's program exited 100 with no output:
`column_text` had returned `Err(SqlError::Sql(20))`. The agent found the
failing call only by numbering every failure exit. The `sqlite` module
exposes only numeric result codes, while SQLite keeps an English message
for the last failed call on a connection (`sqlite3_errmsg`): "no such
table: t", "UNIQUE constraint failed: t.k". Without it, a program cannot
report a failure in terms a person or agent can act on.

## Decision

Add `pub fn errmsg(db: &Db) -> bytes` to `std/sqlite.cave`.

- **What it returns:** the message for the most recent failed call on
  `db`, as UTF-8 bytes. After a call that succeeded, SQLite reports `not
  an error`.
- **When to read it:** before the next call on `db`, which replaces it.
- **How:** a new shim function, `cave_sqlite_errmsg(db, out)`, uses the
  copy-out protocol the column readers already use. A probe with an empty
  buffer returns the length, then a buffer of that length receives the
  message. No SQLite call runs between the two, so both see the same
  message. The copy is bounded at 64 KiB.
- **Failure:** if the message cannot be read (a mismatched second length),
  the result is empty. It never traps.
- **Why `bytes`, not `str`:** the message can quote identifiers from the
  SQL text, and a `bytes` result never needs a UTF-8 check that could
  fail. It is written with `fs::write_all` or `std::append_bytes`.

## Alternatives

- **Carry the message in `SqlError`.** Every `Err` would allocate, and
  `SqlError::Sql(i32)` is matched by existing programs. Rejected:
  changes the meaning of valid programs.
- **A message table for result codes in Cave** (`sqlite3_errstr`). It
  says "constraint failed", not which constraint. Rejected as the only
  source; it can be added later.

## Consequences

- Additive; no program changes meaning.
- The shim is C behind the narrow `sqlite` interface, as the constitution
  allows for platform and foreign-library bindings.
- Tests: `errmsg_reports_the_last_failure` and
  `errmsg_sanitizer_clean` (ASan and UBSan with leak detection) in
  `crates/cave-cli/tests/sqlite_columns.rs`.
