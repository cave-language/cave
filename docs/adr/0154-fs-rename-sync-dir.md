# ADR 0154 — `fs::rename` and `fs::sync_dir`: atomic, durable file replacement

**Status:** Adopted (2026-12-08).

## Context

`fs` can create, truncate, write and sync a file (ADR 0141, `sync_fd`), but
it cannot replace one atomically. `create_or_truncate` empties the file
first, so a reader can see an empty or partial file.

The notes-service evaluation (`docs/ai/evaluations.md`, 2026-12-08)
wrote its port to a file that a client polls, and found no `rename`. The
spool-journal compaction evaluation has the same need: a compacted
journal should replace the old one atomically and durably.

The standard POSIX pattern is:
1. write a temporary file in the same directory;
2. `fsync` it;
3. `rename(2)` it over the final name;
4. `fsync` the directory, so the new directory entry survives a crash.

`fs` had no way to do steps 3 and 4.

## Decision

```cave
pub fn rename(from: &str, to: &str) -> Result<i32, FsError>
pub fn sync_dir(path: &str) -> Result<i32, FsError>
```

**Return value.** Both return `Ok(0)` on success, `Err(Os(errno))` on
failure, and `Err(InteriorNul)` for a path containing a 0 byte. This
matches every other `fs` path function. `Result<i32, _>` stands in for a
unit result, which Cave does not have.

**`rename`:**
- It is `rename(2)`. If `to` exists, it is replaced atomically.
- Both paths must be on one file system; otherwise `EXDEV`.
- Replacing a directory with a file, or the reverse, fails with `EISDIR`
  or `ENOTDIR`.
- Symbolic links are not followed: a link named `from` is itself renamed.

**`sync_dir`:** `open(path, O_RDONLY | O_DIRECTORY | O_CLOEXEC)`, then
`fsync`, then `close`. A non-directory is `ENOTDIR`, and a missing path
`ENOENT`.

**Shims.** The shim functions `cave_fs_rename` and `cave_fs_sync_dir`
refuse any buffer that does not end in the terminating 0 appended by
`to_cstr`, returning `-EINVAL`. So even a caller that bypasses the
wrapper cannot make C read past the buffer. This is the lesson of the
`fs::realpath` fix.

## Alternatives

- **An `atomic_write(path, bytes)` helper:** convenient, but it fixes a
  temporary-name policy and hides the sync steps and their costs. The
  two primitives compose into it, and a package can provide it. Deferred.
- **`renameat2` with `RENAME_NOREPLACE`:** Linux-specific. Exclusive
  creation is already `create_file`. Not needed now.
- **Return `bool`:** this would lose the errno, which callers need to
  tell `EXDEV` from `ENOENT`. Rejected.

## Safety and portability

- No new memory-safety obligations: both functions take borrowed paths,
  copied and terminated by `to_cstr`.
- `rename` is POSIX. `O_DIRECTORY` and directory `fsync` are POSIX on
  Linux and the BSDs.
- Durability still depends on the file system and the device honouring
  `fsync`; these functions do not promise more than the OS does.

## Tests

`rename_replaces_atomically_and_sync_dir_checks_its_path` covers:
- replacement of an existing file;
- `sync_dir` success;
- `ENOENT` for a missing source;
- `InteriorNul` in either path;
- `ENOTDIR` and `ENOENT` from `sync_dir`;
- renaming a symbolic link, which renames the link and leaves its target
  untouched;
- that the temporary name is gone afterwards.
