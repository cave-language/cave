# ADR 0155 — `fs::remove`

**Status:** Adopted (2026-12-08).

## Context

The review of ADR 0154 checked its atomic-replace recipe and found two
gaps:
- the recipe created the temporary with `create_or_truncate`, which
  follows a symbolic link planted at the temporary name and lets
  concurrent writers clobber each other;
- a failure after creating the temporary could not delete it, because
  `fs` has no `unlink`.

## Decision

```cave
pub fn remove(path: &str) -> Result<i32, FsError>
```

`remove` is `unlink(2)`:
- it removes one name, and the file is freed once no other name or open
  descriptor refers to it;
- a symbolic link is removed itself, not its target;
- a directory is refused: `EISDIR` on Linux, `EPERM` on some other
  systems;
- a missing path is `ENOENT`, and an interior NUL is `InteriorNul`;
- on success it returns `Ok(0)`, the same convention as ADR 0154.

The shim, `cave_fs_remove`, refuses a buffer that is not 0-terminated,
as the ADR 0154 shims do.

The ADR 0154 recipe now reads:
1. `create_file` the temporary (exclusive: `EEXIST`, never follows a
   planted link);
2. write it, `sync_fd` it, and close it;
3. `rename` it over the target, then `sync_dir`;
4. on failure before the rename, `remove` the temporary.

`rename`'s doc comment and the reference also list the caveats found in
review:
- renaming a hard link onto the same file does nothing;
- a directory over a non-empty directory is `ENOTEMPTY`;
- the new file keeps the temporary's mode;
- on NFS, other clients may cache the old contents, and a retried rename
  can report a spurious `ENOENT`.

## Alternatives

- **A recursive remove, or a combined file-or-directory remove:** easy
  to misuse, and a directory needs `rmdir`. Deferred until something
  needs it.
- **Following a link to remove its target:** this would surprise callers
  and is unsafe with planted links. Rejected.

## Tests

`remove_unlinks_files_and_links_and_refuses_directories` checks that:
- a link is removed and its target kept;
- a file is removed, and removing it again is `ENOENT`;
- an interior NUL is refused;
- a directory is refused and kept.
