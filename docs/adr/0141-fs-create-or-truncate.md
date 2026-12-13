# ADR 0141 — `fs::create_or_truncate`: write an output file, replacing it

**Status:** Adopted (2026-12-08).

## Context

`fs` could open a file for reading (`open_file`, `open_regular_file`) and
create one exclusively (`create_file`, `create_new`: `O_CREAT|O_EXCL`,
which fails with `EEXIST`). It had no way to open an existing file for
writing.

A file-writing evaluation (`docs/ai/evaluations.md`, 2026-12) asked for
"create the output file, or truncate it if it exists", the most common
way to write output. The agent found no API, so its program fails on a
second run. `truncate_fd` needs a writable descriptor, and nothing
returns one for an existing file.

## Decision

```cave
pub fn create_or_truncate(path: &str) -> Result<File, FsError>
```

It uses a new shim function, `cave_fs_create_trunc`:

1. `open(path, O_WRONLY | O_CREAT | O_NONBLOCK | O_NOCTTY | O_CLOEXEC, 0644)`,
   with **no `O_TRUNC`**. POSIX leaves `O_TRUNC` unspecified on
   non-regular files, so truncation is deferred until the target is known
   to be regular.
2. `fstat`. If the target is not a regular file, close and return
   `-ENODEV` (`-EISDIR` for a directory, which `open` with `O_WRONLY`
   already refuses). At that point nothing has been truncated or written.
   But the open and close are not free of side effects: a reader blocked
   on a FIFO is woken and sees end of file, and opening a device can act
   (review of 5fecec3).
3. `ftruncate(fd, 0)`.
4. Clear `O_NONBLOCK`, which existed only so that opening a FIFO with no
   reader fails with `ENXIO` instead of blocking.

Then:
- **Errors** map to `FsError::Os(errno)`. An interior NUL is
  `InteriorNul`, as for every `fs` path.
- **The result is an owning `File`.**

**Symbolic links are followed,** as with the shell's `>` and with the
existing `create_file`. Refusing them (`O_NOFOLLOW`) would break ordinary
uses: a link to a log file, or a `/tmp` that is a symlink on some systems.
The check is not a confinement guarantee: a path can be replaced between
calls. SECURITY.md records this.

A new file's mode is 0644 less the process umask. The documented errors
also include `ENOENT` (a missing directory or an empty path), `EACCES`,
and `InteriorNul`.

## Alternatives

- **`O_TRUNC` at open:** truncation would happen before the regular-file
  check. Rejected.
- **A write-to-temporary-then-rename helper:** atomic and safer for
  readers, but it needs `rename`, a temporary-name policy and directory
  permissions. It is a separate slice.
- **Flags and mode parameters:** a larger, less canonical API. One
  canonical idiom per operation (§4.1).

## Consequences

- A new public `fs` item. No program changes meaning.
- Not atomic: a reader can observe the empty file.
- Test: `create_or_truncate_writes_and_refuses_non_regular` covers:
  - create, truncate, and following a symlink;
  - a directory (21), `/dev/null` (19) and a reader-less FIFO (6);
  - that no old bytes remain.
