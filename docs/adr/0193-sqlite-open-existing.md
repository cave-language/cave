# ADR 0193 — SQLite opens that never create a database

**Status:** Adopted (2026-12-11). This is a std-only addition with no
language change.

## Context

`sqlite::open` calls `sqlite3_open`, which creates a missing file. A tool
that reads an existing database, such as a report or export, must not
leave an empty database behind when given a mistyped path. In beta journey
7 (2026-12-11), both models adding `records export` had to check the path
with `fs::open_regular_file` before opening it (per their reports). That
check is racy and repeats work that SQLite can do itself.

## Decision

```cave
pub fn open_existing(path: &str) -> Result<Db, SqlError>   // read-write
pub fn open_read_only(path: &str) -> Result<Db, SqlError>
```

- Both call `sqlite3_open_v2`, without `SQLITE_OPEN_CREATE`, through the new
  shim `cave_sqlite_open_existing(path, mode)`:
  - `open_existing` uses `SQLITE_OPEN_READWRITE`;
  - `open_read_only` uses `SQLITE_OPEN_READONLY`.
- A missing file is `Err(SqlError::Open(14))` (`SQLITE_CANTOPEN`), and
  nothing is created.
- A write on a read-only connection returns `SQLITE_READONLY` (8).
- An interior NUL is `Err(SqlError::InteriorNul)`, as with `open`.
- The handle is released with `close`, exactly as one from `open`.
- `open` is unchanged.

## Limits (review L)

- `open_existing` on a file without write permission opens read-only,
  silently: writes then return 8. This is SQLite's fallback.
- `:memory:` and `""` open a private database; nothing is a file, so
  nothing is "missing".
- A path starting with `file:` is a URI when the system library is built
  with URI support (3.53.4 here is). `mode=rwc` cannot widen the flags
  (SQLITE_PERM), so nothing is created; but `mode=memory` opens a writable
  in-memory database even through `open_read_only`. `open` has the same
  URI behaviour.

## Alternatives

- **A flags parameter on `open`.** That would break every caller, and raw
  SQLite flags are easy to get wrong.
- **Document an existence check.** It races with the open, and it is what
  the journey agents had to write.

## Tests

`open_existing_and_read_only_never_create` (in `sqlite_columns.rs`) checks:
- a missing path gives `Open(14)` from both functions and creates no file;
- `open_existing` writes;
- `open_read_only` reads, and its write returns 8.
