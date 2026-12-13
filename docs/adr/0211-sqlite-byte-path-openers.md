# ADR 0211: `sqlite` openers for raw byte paths

Status: Adopted (2026-12-11). An additive `std` API, written in Cave over
the existing shims.

## Context

`args::get` returns an argument as raw bytes. `sqlite::open`,
`open_existing` and `open_read_only` take a `&str`, so a database path
from the command line had to go through `std::try_to_str`, which moves the
buffer (a program that also prints the path must copy it first) and
refuses a name that is not UTF-8. ADR 0208 listed these three as still
`&str` only.

Per their reports, both models hit this in beta journey 18 (`hits PORTFILE
DB`): Sonnet copied the bytes so it could print the path after converting
it, and Haiku noted that a non-UTF-8 DB path is reported as "cannot open".

## Decision

Three functions, each with exactly the rules of its `&str` form:
- `open_bytes(path: &bytes) -> Result<Db, SqlError>`, creating a missing
  file;
- `open_existing_bytes(path: &bytes) -> Result<Db, SqlError>`;
- `open_read_only_bytes(path: &bytes) -> Result<Db, SqlError>`.

Any byte other than NUL is allowed, and a NUL byte is `Err(InteriorNul)`.
A private helper builds the terminated copy, and all six openers now share
one private `open_cpath`. They call the same C shims, so no new C was
added. On Unix the bytes of each path component reach the file system as
given, so a name that is not UTF-8 works; SQLite may still normalize the
path as a whole (review AN: `db.sqlite/` opens `db.sqlite`, for both
forms). The special names
(`:memory:`, `""`, and `file:` URIs where the library allows them) mean
the same as in the `&str` forms.

## Alternatives

- **Change the `&str` functions to take `&bytes`.** That would break every
  caller.
- **Leave it to `try_to_str`.** It moves the buffer and cannot name a
  non-UTF-8 file at all.

## Evidence

`sqlite_byte_path_openers` uses the names `d\xFF` and `m\xFE`:
- `open_existing_bytes` on a missing name is `Open(14)`, and the name
  does not exist afterwards;
- `open_bytes` creates the database; a table is created and a row
  inserted, and the file starts with the SQLite header;
- `open_existing_bytes` then writes to it;
- `open_read_only_bytes` refuses a write with 8;
- `open_read_only_bytes` on another missing name is `Open(14)`, and it is
  not created;
- a NUL byte is `InteriorNul` for all three.

Review AN compared each byte form with its `&str` form, and with the
`&str` form before the refactor, over 25 paths in all three modes (75
cases, including URIs, symlinks, directories, read-only files and
directories): no difference in result or files created. 250,000 opens
under `ulimit -n 256` failed none.
