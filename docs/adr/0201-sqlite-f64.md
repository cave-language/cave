# ADR 0201: SQLite `REAL` columns as `f64`

Status: Adopted (2026-12-11), on ADR 0200 (for owner review). This is a std
addition, not a language change.

## Context

`std`'s `sqlite` module could bind and read integers, text and blobs. A
`REAL` column was readable only as text. That loses precision, because
SQLite's text form of a `REAL` has 15 significant digits. A data
application needs floats both ways.

## Decision

- **`sqlite::bind_f64(st: &Stmt, idx: i32, val: f64) -> i32`** binds a
  `REAL` through `sqlite3_bind_double` and returns SQLite's result code.
  - SQLite stores a NaN as `NULL`. This is SQLite's own behaviour, and the
    doc comment states it.
  - `inf`, `-inf` and subnormals are stored as they are.
  - `-0.0` keeps its sign only in a column without a declared type. In a
    `REAL` column SQLite stores an integral value as an integer, so it reads
    back as `0.0`. A `NUMERIC` column stores it as `INTEGER` 0 (review W).
- **`sqlite::column_f64(st: &Stmt, col: i32) -> f64`** reads through
  `sqlite3_column_double`, with SQLite's conversions:
  - an `INTEGER` widens, to the nearest `f64` (`9007199254740993` reads
    as `9007199254740992.0`);
  - text, and a BLOB read as text, converts from its longest numeric
    prefix: `'1.5abc'` is 1.5, `'1e999'` is `inf`, and `'abc'`, `'inf'`
    and `''` are `0.0`;
  - `NULL` is `0.0`.

  Like `column_int`, it returns the value directly. `column_is_null` tells
  `NULL` from zero. Nothing tells non-numeric text from `'0'`, because both
  are `TEXT`: read such a column with `column_text` and `std::parse_f64`.
- **A lost row** (after a failed `column_text`/`column_bytes` read; see
  "Recovery" in `std/sqlite.cave`) stops the program with exit 134 and
  `cave: runtime error: sqlite column_f64 on a row lost ...`.
  `column_int` already does this. Without the check, SQLite returns a value
  it may have discarded.

The shim gains `cave_sqlite_bind_double` and `cave_sqlite_column_double`,
which ADR 0200 lets std declare with `f64`.

## Alternatives

- **`Result<Option<f64>, SqlError>`, like `column_text`:** safer for `NULL`,
  but `column_int` set the convention for numbers, and agents use it
  without errors. A nullable reader can be added later without breaking
  this one.
- **Parse `column_text`:** loses digits and allocates.

## Evidence

- `f64_columns_round_trip` (`crates/cave-cli/tests/sqlite_columns.rs`),
  run normally and under ASan/UBSan:
  - `1.5`, `-0.0`, `1e300`, the smallest subnormal, `inf` and `0.1+0.2`
    round-trip exactly, with `typeof` `real`;
  - NaN reads back as `0.0` with `typeof` `null`;
  - `-0.0` in a `REAL` column reads back as `0.0`, and in a `NUMERIC`
    column as `INTEGER` 0;
  - `7`, `'2.25'`, `NULL` and `'abc'` read as `7.0`, `2.25`, `0.0` and
    `0.0`.
- `column_int_rejects_a_lost_row` now runs its fault injection for
  `column_f64` too: columns 0 and 1 of a lost row both stop the program,
  with no value printed.
