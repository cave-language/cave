# ADR 0150 — `fs::read_all` and `fs::read_to_end`

**Status:** Adopted (2026-12-08).

## Context

The last three evaluation programs (the header unfolder, the DSN
classifier and the relay-IP ranking; `docs/ai/evaluations.md`) each
wrote the same 25 lines: a loop pushing zeros
to size a buffer, a `read_file` loop ended by a flag, and
`append_byte_slice` for each chunk. One agent sized its buffer with a
65,536-iteration `push` loop and called it slow to read. None of them
retried EINTR. `fs` had no call that reads a whole file.

## Decision

```cave
pub fn read_to_end(f: &File, out: &mut bytes) -> Result<i64, FsError>
pub fn read_all(path: &str) -> Result<bytes, FsError>
```

- **Where:** both are written in Cave in `std/fs.cave`, over the existing
  `read_file_status` and `is_interrupted`. No new C shim.
- **`read_to_end`:**
  - reads the rest of a borrowed handle in 64 KiB chunks;
  - **appends** to `out` (existing bytes are kept);
  - returns the count appended;
  - retries a read that fails with EINTR;
  - on any other error returns `Err(FsError::Os(errno))`. Bytes read
    before the error stay in `out`.
- **`read_all`:** `open_file`, then `read_to_end` into a new buffer, then
  the handle closes on drop. Its errors are `open_file`'s or the read's.
- **Size bound:** a `bytes` holds at most `i32::MAX` bytes (`len` is
  `i32`, an owner ruling). `read_to_end` calls `len(out)` after each
  chunk, so a longer input traps (`length exceeds i32::MAX`) at the
  chunk that passes the bound, instead of at some later `len`. The docs
  send large inputs to the chunked loop.
- **Cost:** one 64 KiB scratch buffer per call, plus `out`'s growth.
- **Docs:** "Reading a whole file" now leads with `read_all` (a runnable
  example the suite runs). The loop moved to "Reading a file in chunks",
  whose example the suite still runs.

## Alternatives

- **A size limit parameter** (`read_all(path, max)`): bounded input is
  right for untrusted network data, but for a local file the natural
  bound is the sequence limit. A limit can be added as a separate
  function when a workload needs one, and returning it as an error would
  need an `FsError` variant (an API change to a public enum).
- **Returning an error, not trapping, past `i32::MAX`:** `FsError` has
  only `InteriorNul` and `Os(errno)`. Reporting an invented errno would
  misstate the OS's result.
- **`std::zeroed(n)`** to shorten the loop: it helps the chunked loop only.
  The whole-file call removes the loop for the common case.

## Safety and cleanup

No unsafe code, no new FFI. The handle in `read_all` is owned and closes
on every path (including the error return), by the existing drop rules.
Verified under ASan/UBSan with both placements (e2e
`fs_read_all_and_read_to_end`).
