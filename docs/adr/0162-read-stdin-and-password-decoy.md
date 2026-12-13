# ADR 0162 — `fs::read_stdin`, and the unknown-user decoy for `password`

**Status:** Adopted (2026-12-09). Extends ADR 0150 (`read_all`,
`read_to_end`) and documents a use of ADR 0102 (`password`).

## Context

The `pwtool` evaluation (2026-12-09, `docs/ai/evaluations.md`) had a Haiku
agent write a password file tool with the built-in `password` module. It met
every requirement, and reported two gaps, both checked:
- **Reading all of standard input took a hand-written loop.** `read_to_end`
  needs a `File`, and Cave has no handle for descriptor 0, so programs loop
  over `fs::read(0, …)` with a sized buffer and a done flag. The agent did,
  and so did the maintainer-written tools of the Quarry package evaluation
  (each carried a copied `read_stdin`) and the maintainer's own reference for
  this task.
- **The `password` docs didn't say how to stop an unknown user being cheaper
  than a wrong password.** Skipping `verify` for a missing account makes it
  answer in microseconds instead of tens of milliseconds, which reveals which
  accounts exist. The agent and the reference both used a fixed decoy hash.

## Decision

- **`fs::read_stdin(out: &mut bytes) -> Result<i64, FsError>`** reads
  descriptor 0 to the end and appends it to `out`, returning the count.
  - It behaves as `read_to_end` does: 64 KiB chunks, EINTR retried, any
    other error returned as `FsError::Os(errno)` with the bytes read so far
    kept, and the `i32::MAX` trap.
  - Descriptor 0 is not closed. Nothing is trimmed, so a trailing newline
    stays.
  - It uses a new shim, `cave_fs_read_stdin_status`, which returns the count
    or `-errno`, like `cave_fs_read_file_status`. No new dependency.
- **The `password` reference describes the decoy:** verify against a fixed
  hash made once by `password::hash`, ignore its result, and answer as for a
  wrong password. `needs_rehash(&decoy)` turns true when the defaults change,
  so a test can catch a stale decoy; it is also true for a malformed one,
  which `verify` would reject without deriving anything.
- **A known limit:** an account whose stored hash has older parameters still
  costs a different time from the decoy. Rehashing at sign-in shrinks that
  window.

## Alternatives

- **A `File` for standard input** (`fs::stdin() -> File`): dropping it would
  close descriptor 0, so it would need a non-owning handle kind. Larger than
  the need.
- **A byte limit parameter:** useful for untrusted input, but it needs a way to
  say "too long" that `FsError` doesn't have. A caller who needs a tight bound
  can still read in chunks.
- **A `password::verify_or_decoy` function:** it would hide the decoy, but it
  is an API decision for the module's owner; the documented pattern needs no
  new API.

## Tests

- **`fs_read_stdin_reads_all_of_standard_input`**
  (`crates/cave-cli/tests/e2e.rs`):
  - 200,001 piped bytes are appended after an existing byte, with the
    trailing newline kept and the byte sum checked;
  - empty input returns 0;
  - a directory as stdin returns `Os(21)` (EISDIR);
  - the 200,001-byte case is also run from ASan+UBSan builds under both
    placements.
