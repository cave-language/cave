# ADR 0028 — Owning file handles (`fs::File`)

Status: adopted. Extends ADR 0026/0027 (open-by-path, typed errors). Foreign
ownership (buffers C allocates/retains) and extra open flags stay deferred.

## Context

ADR 0027 returned raw descriptors (`i32`) that the caller must remember to
`close_fd`. That is the C contract — easy to leak, easy to double-close. Cave's
ownership model (ADR 0011) exists precisely to make such a resource *own* its
cleanup. A file descriptor is the first genuinely owning foreign resource
(CLAUDE.md §6.1), so this slice introduces one move-only handle, `File`, whose
destructor closes the descriptor exactly once.

## Decision

### 1. `File` — a built-in move-only, needs-drop type

`File` is a new primitive type (`Ty::File`), move-only and needs-drop, whose
**runtime representation is its `i32` descriptor**. Like `str`/`bytes` it is a
global built-in type name and may not sit inside a struct or array (`E0506`).
Because it is move-only and needs-drop, the *existing* ownership machinery
applies with no special cases:

- **move checking** — reusing a moved/closed handle is `E0500`;
- **drop elaboration** — a live handle is dropped (closed) on every scope exit,
  ordinary or early;
- **owning enums (ADR 0022)** — `Result<File, FsError>` is an owning enum whose
  `Ok(File)` payload is dropped if unmatched, and `?` moves the `File` out;
- **the C backend and interpreter** treat it as its descriptor.

Three low-level intrinsics bridge `File` and its descriptor (used by the `fs`
wrappers; `File` never crosses the FFI boundary):

- `file_adopt(fd: i32) -> File` — take ownership of an open descriptor;
- `file_fd(f: &File) -> i32` — borrow and read the descriptor (no consume);
- `file_release(f: File) -> i32` — consume the handle, yield its descriptor
  **without** closing (for an explicit close).

They lower to `FileAdopt`/`FileFd`/`FileIntoFd` IR ops (`file_release` is a
`Move` of the handle place — so drop elaboration does not also close it —
followed by `FileIntoFd`). All three are identity/deref at the C level, since a
`File` *is* its `int32_t`.

### 2. Close-on-drop, exactly once, no retry

A dropped `File` makes **one** `cave_fs_close` attempt and discards the result
(the generated `cave_drop_file`). It does **not** retry. On Linux a descriptor
is released even when `close` reports `EINTR`, so the descriptor number may
already be reused; a retry could close an unrelated descriptor. Exactly-once is
guaranteed at compile time: a handle is either dropped **or** explicitly closed
(which moves it), never both.

The C backend emits the foreign `extern` prototypes *before* the type
declarations so `cave_drop_file` can call `cave_fs_close`.

### 3. The `fs` surface

```cave
pub fn open_file(path: &str)   -> Result<File, FsError>   // read-only
pub fn create_file(path: &str) -> Result<File, FsError>   // O_CREAT|O_EXCL
pub fn fd(f: &File) -> i32                                 // borrow the descriptor
pub fn close(f: File) -> i32                               // consume; close; report
```

- `open_file`/`create_file` mirror `try_open`/`create_new` but yield an owning
  handle (no explicit close needed — it drops). `create_file` still fails with
  `Err(Os(EEXIST))` on an existing path, contents intact.
- **Reads/writes borrow the handle**: `fd(&f)` returns the descriptor for the
  raw `read`/`write`/`seek_fd`. The handle is not consumed and still drops.
- `close(f)` consumes the handle, closes once, and **returns** the result
  (`0`, or `-errno`) so the caller can report a failure — but must not retry.
  Because `f` is moved, it is not also dropped.

The raw descriptor APIs (`open`, `try_open`, `create_new`, `read`, `write`,
`close_fd`, …) are unchanged, for existing callers.

**Descriptor ownership, documented**: every call returning a `File`
(`open_file`/`create_file`) transfers close-responsibility to the handle;
`fd(&f)` only borrows (do not `close_fd` its result); `close(f)` consumes it.

### 4. Testing seam: weak shim symbols

The `fs` shim functions are now **weak** default definitions, so a program may
override one by linking a strong symbol of the same name. A test fixture
overrides `cave_fs_close` to count close calls while still really closing — a
direct runtime check that cleanup is exactly-once (complementing the
compile-time move/drop guarantee and the sanitizers, which cover memory, not
descriptors).

## Alternatives considered

- **A library struct with a drop.** Cave structs are copyable and cannot hold
  owning values; a drop-bearing struct would mean reworking the struct
  machinery. A dedicated primitive reuses the sequence/enum owning paths.
- **Carry a closer function pointer in the handle.** Over-general for one
  resource; `File` closes via `cave_fs_close` (weak, overridable) directly.
- **Represent `File` as a distinct C struct.** Unnecessary — the descriptor is
  the whole state; `int32_t` plus Cave-level ownership suffices.
- **Close-retry on `EINTR`.** Rejected as unsafe on Linux (the descriptor is
  already released); close once, never retry.
- **Model the descriptor as borrowed during `read`/`write`.** `fd(&f)` borrows
  only to read the number; the raw call then takes an `i32`. The handle stays
  live (and unmovable while borrowed), which is the needed guarantee.

## Consequences

- First owning foreign resource; the pattern (a primitive owning type +
  intrinsics + a `cave_drop_*` helper calling a foreign closer) generalizes to
  future handles (sockets, dirs, pools).
- No new diagnostic codes (reuses `E0500` move-after-use and `E0506`
  owning-in-aggregate).
- The reference interpreter still traps on the foreign calls a `File` program
  makes (open/close), so such programs are native-only; its `File` drop is the
  usual no-op (the descriptor was never really opened under the interpreter).
- Still deferred: foreign ownership / allocator pairing, extra open flags/modes,
  a borrowed-sub-buffer slice, and symbolic `errno`.

## Close-out: tightening the boundary

The first cut exposed the descriptor through `fd(&f) -> i32`, a *copyable* number
that outlives the borrow: a caller could `close_fd` it while `f` was still live,
and `f` would later close whatever descriptor the OS had reused for that number.
The exactly-once guarantee held for Cave's own cleanup paths but not for raw
misuse. The close-out tightens it:

- **Normal I/O borrows the handle.** `fs::read_file(&f, &mut buf)` and
  `fs::write_file(&f, &buf)` are the ordinary read/write path — direct foreign
  bindings where `&File` crosses as a pointer to the descriptor (ADR 0025's
  buffer-ref ABI plus a `&File` pointer), so no raw descriptor is ever handed to
  Cave. The common case never touches a bare `i32`.
- **The primitive intrinsics are module-private.** `file_adopt` (fabricate
  ownership), `file_fd` (peek), and `file_release` (extract a live descriptor)
  are callable only from the built-in `fs` module; ordinary code gets `E0200`
  pointing at the safe operations. So a caller cannot forge a handle or pull a
  live handle's descriptor out from under it.
- **Ownership transfer is explicit and consuming.** `fs::into_fd(f) -> i32`
  *consumes* the handle and returns its descriptor, moving the close duty to the
  caller (the handle will not close it). This is the sanctioned way to leave the
  owning world.
- **Raw extraction remains, documented as an escape hatch.** `fs::fd(&f) -> i32`
  still borrows the descriptor for an operation `fs` does not wrap over `File`
  (e.g. `seek_fd`); its contract is explicit — the handle keeps ownership, so do
  **not** `close_fd` the result; use `into_fd` to take ownership instead.

The standalone raw descriptor APIs (`open`/`read(fd,…)`/`close_fd`/…) are
unchanged for callers who manage their own descriptors.

## Proof obligations / tests

- A native **create → write → close → reopen → read** round trip over owning
  handles returns the written bytes; the counting fixture shows **exactly one**
  close per handle (explicit close, and scope-exit drop). ASan/UBSan clean under
  **both** placements.
- `?` moves a `File` out of a `Result` and it drops once; an error path returns
  early with no handle opened (count unchanged).
- `E0500` after a move and after an explicit `close`; `E0506` for `File` in a
  struct.
