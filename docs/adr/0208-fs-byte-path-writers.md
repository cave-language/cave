# ADR 0208: `fs` writers for raw byte paths

Status: Adopted (2026-12-11). An additive `std` API, written in Cave over
the existing shims.

## Context

`args::get` returns an argument as raw bytes, and Linux file names need
not be UTF-8. `fs` could already read such a path, through
`open_regular_file_bytes` and `read_all_bytes`. It could not create,
truncate or append to one: `create_or_truncate`, `create_file` and
`open_append` take a `&str`.

Per their reports, both models hit this in beta journey 14 (`dedup FILE
OUT`). Each had to report "cannot write" for an OUT name that is not
UTF-8. Per its report, Sonnet hit a related gap in journey 12: "`fs` and
`sqlite` take `&str`, so a non-UTF-8 argv path cannot be opened at all".

## Decision

Six functions, each with exactly the rules of its `&str` form:
- `create_or_truncate_bytes(path: &bytes) -> Result<File, FsError>`;
- `create_file_bytes(path: &bytes) -> Result<File, FsError>`;
- `open_append_bytes(path: &bytes) -> Result<File, FsError>`;
- `rename_bytes(from: &bytes, to: &bytes) -> Result<i32, FsError>` and
  `remove_bytes(path: &bytes) -> Result<i32, FsError>`, added after review
  AG, and `sync_dir_bytes(path: &bytes) -> Result<i32, FsError>`, added
  after review AH. Without them, the reference's atomic-replace idiom
  (create a temporary file, `rename` it, then `sync_dir` the directory)
  did not work for a non-UTF-8 path.

They differ only in how the path arrives: any byte other than NUL is
allowed, and a NUL byte is `Err(InteriorNul)`. A private helper,
`bytes_cpath`, builds the terminated copy, and `open_regular_file_bytes`
now uses it too. They call the same C shims as the `&str` forms, so no
new C was added.

## Alternatives

- **Change the `&str` functions to take `&bytes`.** That would break
  every caller, which passes a `&str`.
- **Accept `&str` where `&bytes` is expected, implicitly.** That is a
  language change (an implicit conversion), and it would still not let a
  `&bytes` path reach a `&str` function.

## Evidence

`fs_byte_path_writers` uses the names `o\xFF` and `n\xFE`. It checks:
- truncating an existing file;
- `EEXIST` from exclusive creation, with the contents kept;
- appending;
- exclusive creation of a new file;
- `EISDIR` for a directory;
- `InteriorNul` for a NUL byte.

It then reads the files back from Rust. It also renames a non-UTF-8 name
onto another, which replaces it, and removes one, after which it is gone.
A missing name is `ENOENT` and a NUL byte is `InteriorNul`.

Review AG compared the three writers with their `&str` forms: 14 cases,
each with 3 operations, gave 0 differences in result or resulting files.
It also ran 60,000 calls with no descriptor leak.

## Still `&str` only

These have no byte form yet: `fs::create_new`, `open_file`, `try_open`,
`open` and `read_all` (use `read_all_bytes`). The `sqlite` openers
gained byte forms in ADR 0211. To read a raw path, use
`open_regular_file_bytes` or `read_all_bytes`.
