# ADR 0025 — C FFI, borrowed-buffer slice

Status: adopted. Extends ADR 0024 (the first C FFI slice). Supersedes none.

## Context

ADR 0024 proved the native C call boundary for fixed-width integers only, and
deferred "pointers and borrowed buffers (and their lifetime rules)" to a
separate slice. That deferral blocked the two filesystem primitives Quarry will
need first — reading and writing byte buffers over a descriptor — because libc
`read`/`write` take a `(void *, size_t)` buffer, not an integer.

This slice adds exactly that: an `extern "C"` function may take a **borrowed
byte buffer**, passed as a pointer and a length, under Cave's existing borrow
rules. It deliberately stops short of foreign *ownership* (a buffer that C
allocates or frees, or retains past the call) and of open-by-path, which have
their own rules and are parked for the next slice.

It also closes a correctness gap ADR 0024 left open: the `fs` wrappers for
`lseek`/`ftruncate` declare libc's `off_t` arguments as `i64` with no stated
guarantee that the two coincide. §4 makes that guarantee explicit and checked.

## Decision

### 1. Borrowed byte buffers as foreign parameters

An `extern "C"` parameter may now be one of three **borrowed byte buffer**
types, in addition to the integers of ADR 0024:

| Cave parameter | C ABI (two parameters)         | Access   |
|----------------|--------------------------------|----------|
| `&bytes`       | `const uint8_t *, size_t`      | read     |
| `&str`         | `const uint8_t *, size_t`      | read     |
| `&mut bytes`   | `uint8_t *, size_t`            | read/write |

Each buffer-reference parameter lowers to **two** C parameters: a data pointer
to the buffer's element storage, and a `size_t` **element (byte) count**. The
mapping is still identity — Cave's `bytes`/`str` already store a contiguous
`uint8_t` array, so the pointer and length are read straight off the buffer
header with no marshalling or copy.

`&str` is read-only (a foreign write could break the UTF-8 invariant), so
`&mut str` is **not** permitted (`E0713`). Only `u8` buffers cross: `&[i32]`,
references to structs/arrays, and bare pointers remain unsupported (`E0713`).
Return types are unchanged from ADR 0024 (integers or `void`): a foreign
function may **borrow** a buffer but may not **return** one, since a returned
buffer would be foreign-owned (deferred).

### 2. Safety: ordinary Cave borrows, no new machinery

A buffer-reference argument is formed exactly like any other Cave borrow
(`&buf` / `&mut buf`), so the whole existing safety model applies with no new
analysis:

- **Exclusivity.** `&mut buf` is an exclusive loan; the borrow checker rejects
  any overlapping borrow that is live at the same point. Forming two
  conflicting arguments to one call — `copy(&buf, &mut buf)` or
  `copy(&mut buf, &mut buf)` — is rejected (`E0401`), because the second
  `Borrow` is checked against the first argument's still-live loan (argument
  loans end only *after* the call, ADR 0007 lowering).
- **Owner stays live.** A loan keeps its referent live for the loan's region,
  which for an argument borrow is the call itself; the buffer cannot be moved,
  dropped, grown, or reassigned while borrowed.
- **No escape.** References do not escape (no reference returns/aggregates), so
  the pointer cannot outlive the buffer on the Cave side.

The compiler checks only the Cave side. The **foreign function's obligations**,
which the compiler cannot verify and which the declaration's contract must
honor, are:

1. Access only bytes in `[0, len)` — respect the supplied length.
2. Treat a `&bytes`/`&str` buffer as read-only.
3. **Never retain the pointer or length past return.** Cave guarantees the
   pointer is valid and the length accurate for the duration of the call only;
   after the call returns, Cave may relocate or free the buffer.

An **empty** buffer passes `(NULL, 0)` (a zero-length Cave buffer has a null
data pointer). A conforming foreign function performs zero accesses and must not
dereference the pointer — exercised under sanitizers in both the empty-source
and empty-destination directions.

### 3. Interpreter

Unchanged from ADR 0024: the reference interpreter has no FFI and traps on any
foreign call, including one with buffer parameters. The native build defines
behavior across the boundary.

### 4. Target guarantee for `off_t`/`ssize_t`/`size_t`

The FFI integer ABI maps Cave `i64` onto C `off_t` (`lseek`/`ftruncate`) and
`ssize_t` (`read`/`write`), and a buffer length onto `size_t`. Those are 64-bit
on the LP64 Linux targets Cave supports, but ADR 0024 stated no guarantee. This
slice makes it **explicit and compiler-checked**: whenever a program contains
any `extern "C"` declaration, the generated C includes `<sys/types.h>` and
asserts

```c
_Static_assert(sizeof(size_t)  == 8, "...");
_Static_assert(sizeof(ssize_t) == 8, "...");
_Static_assert(sizeof(off_t)   == 8, "...");
```

against the real platform headers. On a target where any of these differs, the
program **fails to compile** with a clear message rather than silently
miscompiling the boundary. This is the "explicit target guarantee" the slice
requires; a C shim that converts and range-checks against platform headers is
the alternative we would adopt *if* Cave gained a target where the widths
differ, which it has not. The assertion retires the implicit `i64`↔`off_t`
assumption behind the existing `fs::seek_fd`/`fs::truncate_fd` wrappers.

### 5. `fs::read` and `fs::write`

With borrowed buffers available, the built-in `fs` module gains two descriptor
primitives, declared directly as public foreign bindings so `fs::read` and
`fs::write` *are* the libc calls (no wrapper needed; libc auto-links):

```cave
pub extern "C" fn read(fd: i32, buf: &mut bytes) -> i64
pub extern "C" fn write(fd: i32, buf: &bytes) -> i64
```

- `fs::read(fd, &mut buf)` reads **up to** `len(buf)` bytes into `buf`,
  returning the count transferred: `0` at end-of-file, `-1` on error. The
  buffer's **length is the capacity offered**; the return value is how many
  leading bytes are now valid. `read` never changes `len(buf)`.
- `fs::write(fd, &buf)` writes **up to** `len(buf)` bytes, returning the count
  written (`-1` on error).
- Both may transfer **fewer** bytes than requested (a partial transfer); a
  caller that must move all the bytes loops on the return value. This is libc's
  own contract, surfaced unchanged.

Open-by-path (`open`) and the path-encoding questions it raises — NUL
termination and rejection of interior NUL bytes in a Cave `str`/`bytes` path —
are a **separate slice**, because a path argument is a borrowed buffer with
extra validity rules that the wrapper, not the raw binding, must define.

## Alternatives considered

- **A fat-pointer buffer type crossing as one C argument.** Rejected: it would
  invent a Cave-specific C struct ABI, whereas `(ptr, len)` is the universal C
  convention and maps directly onto `read`/`write`/`memcpy`-shaped functions.
- **Raw pointer + length as two ordinary integer/pointer parameters the
  programmer passes by hand.** Rejected: it would expose an unchecked pointer
  and put the length/validity burden on every call site, discarding the borrow
  checker's guarantees. Borrowing a whole buffer keeps ownership under Cave's
  rules.
- **A C shim for `off_t`/`ssize_t` now.** Rejected for this slice: Cave has no
  target where the widths differ, so a static assertion is the honest, minimal
  guarantee. The shim remains the documented path if such a target is added.
- **A hand-written `fs::read`/`fs::write` Cave wrapper over a private extern.**
  Rejected: the extern's declared name is its C link symbol, so a private
  extern named `read` already occupies `fs::read`; a direct public binding is
  simpler and its libc semantics (partial/EOF/error) are exactly what we want
  to expose.

## Consequences

- One Cave reference parameter can expand to two C parameters; the FFI spec and
  `cave analyze` output document this. Diagnostics reuse `E0401` (conflicting
  borrow) and `E0713` (unsupported FFI type, message broadened); no code is
  added or renumbered.
- The IR, verifier, borrow checker, drop elaboration, and interpreter are
  **unchanged** — a buffer-reference parameter is an ordinary `&`/`&mut`
  reference everywhere except the C backend's prototype/argument emission.
- Programs with any `extern "C"` declaration now require an LP64 target and pull
  in `<sys/types.h>`; pure-Cave programs are unaffected.
- Still deferred (next FFI slices): foreign ownership and allocator pairing,
  open-by-path with NUL rules, non-`u8` borrowed buffers (`&[i32]`), callbacks,
  varargs, symbol renaming, `errno` exposure, and slice (sub-buffer) views.

## Proof obligations / tests

- A native C fixture reads a borrowed `&bytes` and writes a borrowed
  `&mut bytes`; verified it links, runs, and is **ASan/UBSan clean**, including
  **empty** source and destination buffers, under **both** placements.
- The borrow checker rejects `copy(&buf, &mut buf)` (`E0401`); `&mut str` is
  rejected (`E0713`).
- `fs::write` to a descriptor is observable; `fs::write` to a bad descriptor
  returns `-1`; `fs::read` at EOF returns `0`; a write→seek→read round-trip over
  a scratch descriptor returns the written bytes and then `0` (partial/EOF).
- The generated target-guarantee assertions compile on the LP64 dev target.
