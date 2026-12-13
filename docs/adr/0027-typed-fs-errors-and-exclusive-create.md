# ADR 0027 — Typed filesystem errors and exclusive file creation

Status: adopted. Extends ADR 0026 (open-by-path, libc shims). Foreign ownership
remains deferred.

## Context

ADR 0026 gave `fs::open` a raw integer result (`-1` for any OS error, `-2` for
an interior-NUL path). Quarry needs to distinguish *why* an open failed — a
missing file from a permission error from a path it rejected itself — and it
needs to create a file **without clobbering an existing one** (a lockfile, a
`Quarry.lock`, an atomic write's temp target). Both call for a typed error that
carries libc's `errno`, and for an exclusive-create operation.

Cave has **no integer conversions** (`i32`/`i64`/`u8` never mix implicitly and
there is no cast). So the mechanism must carry a descriptor *and* an `errno`
back from one call without any widening/narrowing on the Cave side, and without
a second call (which could read a clobbered `errno`).

## Decision

### 1. `FsError`, in ordinary Cave

```cave
pub enum FsError {
    InteriorNul,
    Os(i32),   // the libc errno from the failed call
}
```

A copyable enum in the `fs` module (nominal identity `fs::FsError`). `Os` carries
`errno` as `i32` (e.g. `2` = `ENOENT`, `17` = `EEXIST`, `13` = `EACCES`);
`InteriorNul` is the Cave-side rejection, raised before any syscall.

### 2. Carrying `errno` back in one `i32` return

The shim captures `errno` **immediately** after a failed `open`, in the same
function, before anything can clobber it, and encodes it into the single return:

```c
int fd = open((const char *)path, O_RDONLY);
if (fd < 0) return (int32_t)-errno;   /* negative = -errno */
return (int32_t)fd;                   /* non-negative = descriptor */
```

A descriptor is `>= 0`; `errno` is a positive value on failure, so `-errno` is
`< 0`. The sign separates the two cleanly, and both fit in `int32_t` (descriptors
and `errno` are small). This needs **no cast on the Cave side**: the typed
wrapper reads the `i32`, and on `r < 0` builds `FsError::Os(0 - r)` — `0 - r`
negates a negative `i32` to the positive `errno`, all in `i32`. (This is why the
error is `i32`, matching the descriptor's type, rather than a widened `i64`.)

### 3. Typed read-only open and exclusive create

```cave
pub fn try_open(path: &str)   -> Result<i32, FsError>   // read-only
pub fn create_new(path: &str) -> Result<i32, FsError>   // O_WRONLY|O_CREAT|O_EXCL
```

Both validate the path in ordinary Cave (shared `has_interior_nul` /`to_cstr`
helpers): an interior NUL is `Err(FsError::InteriorNul)` before any syscall;
otherwise a fresh NUL-terminated buffer is borrowed for the shim call, and a
negative shim result becomes `Err(FsError::Os(0 - r))`, a non-negative one
`Ok(fd)`. `Result::Ok(fd)` infers its error type `E = FsError` from the function
return type (ADR 0019/0020 — no turbofish needed).

`create_new` uses `O_CREAT | O_EXCL` (mode `0644`), so it **fails with
`EEXIST` if the destination already exists and leaves that file's contents
untouched** — the exclusive-create guarantee. Creation flags and modes beyond
this narrow read-only/exclusive-write pair stay deferred.

The existing `fs::open` is unchanged for callers: it now shares the same shim
and helpers but collapses any OS error back to `-1` (and keeps `-2` for an
interior NUL), preserving its ADR 0026 contract.

### 4. Descriptor ownership

Every `fs` call that **returns a descriptor** — `open`, `try_open`,
`create_new`, `dup_fd` — transfers it to the caller, who is responsible for
closing it with `close_fd`. The operations that take an existing descriptor —
`read`, `write`, `seek_fd`, `truncate_fd`, `sync_fd`, `is_terminal`, `close_fd`
— do not. This is documented on each function and in the module header; Cave
does not yet model the descriptor as an owning resource (that waits for a file
handle type with a destructor — a later slice), so the obligation is by
convention, as it is in C.

## Alternatives considered

- **Encode `errno` and `fd` in a wider `i64`.** Rejected: extracting the `i32`
  descriptor would need a narrowing cast Cave does not have. A sign-split `i32`
  keeps everything in the descriptor's own type.
- **A `&mut bytes` out-parameter for `errno`.** Rejected: reconstructing an
  `i32` from the buffer's bytes needs `u8`→`i32` widening, which Cave also lacks.
- **A separate `fs::errno()` call after a failure.** Rejected: `errno` is
  thread-local and easily clobbered; the directive (and correctness) require
  capturing it in the *same* call that failed.
- **Return `FsError` by out-of-band sentinel instead of `Result`.** Rejected:
  `Result<i32, FsError>` composes with `?` and matching, and is the type Quarry
  will thread through its own error handling.
- **Model the descriptor as an owning handle now.** Deferred: that needs a type
  with a drop (closing on scope exit) and interacts with foreign ownership,
  which is a separate slice. For now the caller closes explicitly.

## Consequences

- The `fs` module now imports `std::Result`, so using `fs` also injects `std`
  (unused generic enums are not monomorphized, so no code bloat).
- No new diagnostic codes; `FsError`, the wrappers, and the encoding are
  ordinary Cave and C.
- `errno` values are libc's and thus target-specific; `fs` surfaces them as-is
  (Cave is Linux-first). Symbolic `errno` constants (an `Errno` enum or
  constants) and a `Display` are a later convenience.
- Still deferred: foreign ownership / an owning file-handle type, creation
  flags/modes beyond read-only / exclusive-write, non-`u8` buffers, and callback
  / vararg FFI.

## Proof obligations / tests

- A native **create → write → close → reopen → read** round trip returns the
  written bytes; a second `create_new` of the same path fails with `EEXIST` and
  the file's contents survive; a missing path yields `Err(Os(ENOENT))`; an
  interior-NUL path yields `Err(InteriorNul)` before any syscall. Verified
  through `cave run` and ASan/UBSan clean under **both** placements.
- `fs::open`'s `-1`/`-2` contract (ADR 0026) is unchanged.
