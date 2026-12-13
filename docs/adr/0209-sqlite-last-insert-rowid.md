# ADR 0209: `sqlite::last_insert_rowid`

Status: Adopted (2026-12-11). An additive `std` API.

## Context

A program that inserts a row usually needs the new row's id: to print it,
or to insert dependent rows. `sqlite` had `changes` but no way to read the
new id. In beta journey 15 (`todo`), Sonnet used `SELECT MAX(id)` after
each insert, per its report. That gives the wrong id with concurrent
writers, after an explicit id below the current maximum, and when it is
read after a failed insert. The other route is `SELECT
last_insert_rowid()`, which needs its own prepared statement.

## Decision

`sqlite::last_insert_rowid(db: &Db) -> i64` returns
`sqlite3_last_insert_rowid`:
- the rowid of the row most recently inserted on the connection, which
  after a successful one-row `INSERT` into a rowid table is the new row's
  rowid;
- 0 if no row has been inserted.

Review AI observed four cases where it is not the new row's id:
- an insert into a `WITHOUT ROWID` table leaves the previous value;
- so does an upsert that updates;
- `ROLLBACK` does not restore it;
- a failed multi-row `INSERT` such as `VALUES (100, 'p'), (101, 'a')`,
  where the second row violates `UNIQUE`, left 100, a row that does not
  exist.

The doc comment says to read it only after `step` returned `done()` and
lists these cases.

A closed or invented handle is the runtime error that every `Db` call
gives (ADR 0152). The C shim is three lines, in the same form as
`cave_sqlite_changes`.

The doc comment of `changes` now says what it counts. After an `UPDATE`,
it counts the rows the `WHERE` matched, even rows whose values did not
change. Sonnet relied on this, correctly, without the docs saying so.

## Evidence

`sqlite_last_insert_rowid_and_changes` checks:
- 0 before any insert;
- 1 and 2 after the first two inserts;
- 3 after deleting row 2 and inserting again (`AUTOINCREMENT`);
- 3 after a failed one-row duplicate insert (`SQLITE_CONSTRAINT`, 19);
- `changes` of 2 for an `UPDATE` that changes no value, and 0 for one
  that matches no row;
- exit 134 for a closed handle.
