# ADR 0026 — C FFI: open-by-path, header-checked libc shims, and extern link names

Status: adopted. Extends ADR 0024 (integer FFI) and ADR 0025 (borrowed
buffers). Supersedes neither.

## Context

ADR 0025 gave the `fs` module `read`/`write` over existing descriptors and left
**open-by-path** for a separate slice, because a path argument is a borrowed
buffer with extra validity rules. Opening a file completes the first
filesystem primitive Quarry needs: a path in, a descriptor out, closed with the
existing `close_fd`.

Opening also forces an ABI question that was latent in ADR 0024/0025. Cave
emitted its own C prototypes for the libc symbols it called
(`extern int64_t read(int32_t, uint8_t *, size_t);`) and relied on
ABI-compatibility with libc's real declaration
(`ssize_t read(int, void *, size_t)`). The `_Static_assert`s (ADR 0025) pin the
**widths**, but equal width does not prove a hand-written prototype matches
libc's actual declaration — and for `open`, which is **variadic**
(`int open(const char *, int, ...)`), calling it through a fixed-arity prototype
is outright undefined behavior. The declaration must be honored exactly.

## Decision

### 1. Header-checked libc shims for `fs`

Every libc call the `fs` module makes is routed through a small C shim
(`std/fs_shim.c`) that `#include`s the real system headers (`<fcntl.h>`,
`<unistd.h>`, `<sys/types.h>`). Each shim function has a fixed-width signature
Cave can name unambiguously and, in its body, calls the real libc function:

```c
int64_t cave_fs_read(int32_t fd, uint8_t *buf, size_t len) {
    return (int64_t)read(fd, buf, len);      /* checked vs <unistd.h> */
}
int32_t cave_fs_open(const uint8_t *path, size_t path_len) {
    (void)path_len;
    return (int32_t)open((const char *)path, O_RDONLY);  /* real variadic open */
}
```

This converts one unchecked claim — "Cave's prototype matches libc" — into two
sound facts:

1. **Cave's prototype matches the shim's definition.** Both use only
   fixed-width types (`int32_t`/`int64_t`/`size_t`/pointers); the match is by
   construction, and the ABI widths are pinned by the ADR 0025 assertions.
2. **The shim's body matches libc's declaration.** The shim is compiled against
   the real headers, so the C compiler checks every libc call (including
   `open`'s variadic shape and the `off_t`/`ssize_t`/`void *` conversions). A
   mismatch is a compile error, not a silent ABI bug.

So Cave **never emits a prototype for a libc symbol**; it only declares the
`cave_fs_*` shim symbols. (User FFI via `--link` is unchanged: there Cave's
emitted prototype is the contract the user's own C must satisfy, compiled
separately — it is not a guess at a third party's declaration.)

**Delivery.** The shim is embedded in the compiler and **appended to the
generated C** whenever a program uses `fs`, so the single emitted translation
unit links standalone (`cave run`, `cave build`, `--emit-c`, and the sanitizer
sweep all work with no extra files or `--link`). Because POSIX declarations
require `_POSIX_C_SOURCE` before the first system header, the C backend emits
`#define _POSIX_C_SOURCE 200809L` as the first line of any program that contains
an `extern "C"` declaration.

### 2. Extern link-name clause

An `extern "C"` declaration may specify its link symbol explicitly:

```cave
pub extern "C" fn read(fd: i32, buf: &mut bytes) -> i64 = "cave_fs_read"
```

The optional `= "<symbol>"` clause sets the raw C link symbol, decoupling it
from the Cave-visible name (which stays `read`, exported as `fs::read`). Without
the clause the declared name is the link symbol (ADR 0024). The AST already
separated name from symbol (ADR 0024), so this is a parser-only addition.

This is needed because `fs::read`/`fs::write` take a caller-provided borrowed
buffer that a Cave wrapper could not forward — an exclusive `&mut` reference
cannot be reborrowed (ADR 0007) — so they must remain **public foreign
bindings** while still routing through the `cave_fs_read`/`cave_fs_write` shim
symbols. The integer-only descriptor ops (`close_fd`, `seek_fd`, …) are ordinary
Cave wrappers over privately-named `cave_fs_*` externs and need no clause.

### 3. `fs::open` — path validation in ordinary Cave

```cave
pub fn open(path: &str) -> i32
```

Read-only open (creation flags and modes deferred). The wrapper, in ordinary
Cave:

1. **Rejects an interior NUL byte** (scanning `path`): a C string is
   NUL-terminated, so an interior NUL would truncate the path. On finding one it
   returns `-2` **before any syscall**.
2. **NUL-terminates a fresh owned buffer**: copies `path`'s bytes into a new
   `bytes` buffer and appends a `0`, leaving the caller's `path` untouched.
3. **Borrows that buffer** (`&cpath`) for the shim call, which casts it to
   `const char *` and calls libc `open(path, O_RDONLY)`.

Returns a descriptor `>= 0` (closed with `close_fd`), `-1` on an OS error (e.g. a
missing file), or `-2` on an interior-NUL path.

## Alternatives considered

- **Keep direct libc prototypes; add a function-pointer header check.** A
  `static ssize_t (*p)(int, void*, size_t) = read;` would verify libc's
  declaration shape but still leaves the fixed-width↔libc ABI bridge as an
  assumption, and cannot express `open`'s variadic call safely. The shim routes
  the actual calls through checked conversions, which is strictly stronger and
  what the slice requires.
- **A general `link_name` attribute.** Cave has no attribute syntax; the inline
  `= "symbol"` clause is minimal and reuses the existing `symbol` field.
- **Pass `(ptr, len)` to `open` and have the shim honor `len`.** Rejected: a C
  path is NUL-terminated by definition; the Cave wrapper owns NUL-termination
  and interior-NUL rejection, and the shim treats the buffer as a C string.
- **A separate `fs_sys` module for the shim externs.** Rejected: unnecessary; a
  private extern per libc op plus two public link-named bindings is simpler.
- **Returning `Result` from `open`.** Deferred: `fs` uses raw integer results
  with documented negative error codes until `errno`/`Result` arrive.

## Consequences

- Programs using `fs` pull in the shim and `#define _POSIX_C_SOURCE`; pure-Cave
  programs are unaffected. The emitted C stays a single self-contained unit.
- The interpreter is unchanged — it still traps on any foreign call (the shim is
  native-only). Differential testing covers only non-foreign programs.
- No new diagnostic codes. The link-name clause reuses `E0100`-class parser
  errors for a missing symbol string; `fs::open`'s validation is ordinary Cave.
- Still deferred: foreign ownership and allocator pairing, creation flags/modes
  for `open` (`O_CREAT`/`O_WRONLY`/mode bits), non-`u8` buffers, `errno`/`Result`
  error reporting, callbacks, varargs, and non-`fs` platform modules.

## Proof obligations / tests

- Opening and reading a real fixture file (content read back, descriptor
  closed), a missing path (`-1`), and an interior-NUL path (`-2`, rejected
  before the syscall) — verified through `cave run`, and the native cases are
  ASan/UBSan clean under **both** placements.
- The emitted C declares `cave_fs_*` shim symbols and embeds the header-checked
  shim; it never emits a bare libc prototype.
- The link-name clause parses (`= "symbol"` sets the symbol, keeps the name) and
  a non-string after `=` is a parse error.
- The existing `fs` descriptor ops, `fs::read`/`fs::write`, and the
  borrowed-buffer fixture remain green and sanitizer-clean.
