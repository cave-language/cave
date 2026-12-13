# ADR 0163 — `fs::open_append`

**Status:** Adopted (2026-12-09). Extends ADR 0141 (`create_or_truncate`).

## Context

The `pwtool` evaluation (2026-12-09) reported that `fs` has no append mode,
which is true. `fs` could create a file exclusively (`create_file`) or replace
it (`create_or_truncate`), but not add to it. To add one line, the agent
read the whole file and wrote all of it back through a temporary file and a
rename. That is right for its rehash rewrite, but it is a lot of code for an
append, and for a log or an audit file it rewrites everything on every
line.

## Decision

`fs::open_append(path: &str) -> Result<File, FsError>`:
- **Opens with `O_WRONLY | O_APPEND | O_CREAT`**, mode 0644 for a new file,
  so every write goes to the file's current end, even if another process or
  another handle appended in between.
- **Accepts only a regular file**, with `create_or_truncate`'s check: a
  directory is `Os(EISDIR)`, a device, terminal or FIFO with a reader is
  `Os(ENODEV)`, and a FIFO with no reader is `Os(ENXIO)`. Nothing is written
  before the check, and existing contents are never changed.
- **Follows symbolic links,** as the shell's `>>` does.
- **An interior NUL** in the path is `InteriorNul`.
- **Implementation:** a new shim, `cave_fs_open_append`, which is
  `cave_fs_create_trunc` with `O_APPEND` and without the `ftruncate`. No new
  dependency.

**Not promised:** that two processes' records never interleave. `O_APPEND`
places each `write` at the end, but a short write splits a record, and
`write_all` then continues it with a second `write`. Records that must stay
whole across processes need a lock, which `fs` does not offer yet. On NFS,
`O_APPEND` is not atomic at all.

## Alternatives

- **Accept devices and FIFOs,** as the shell's `>>` does: appending to
  `/dev/stdout` or a pipe can be useful. Rejected for now so that
  `open_append` and `create_or_truncate` have the same rule; it can be
  relaxed later without breaking a program.
- **An `append: bool` on `create_or_truncate`:** a boolean that changes
  whether existing data is destroyed is easy to get wrong.

## Tests

- **`open_append_appends_and_refuses_non_regular`**
  (`crates/cave-cli/tests/e2e.rs`):
  - a missing file is created, and a second open appends to it;
  - an existing file keeps its contents and gains the new line;
  - a directory, `/dev/null` and a FIFO with no reader give 21, 19 and 6,
    with nothing written;
  - a symbolic link appends to its target and stays a link;
  - two handles on one file write `1`, `2`, `3` alternately and the file
    reads `1 2 3`. Without `O_APPEND`, `b`'s write would overwrite `1` and
    the file would read `2 3`.
