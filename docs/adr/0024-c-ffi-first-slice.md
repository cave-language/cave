# ADR 0024 — C FFI, first slice: `extern "C"` integer calls (M5)

- Status: Accepted
- Date: 2026-11-24
- Builds on: ADR 0003 (portable C backend), ADR 0009 (reference interpreter),
  ADR 0017 (modules), ADR 0020 (built-in `std` module).

## Context

Quarry (M8) and the flagship workloads will need filesystem, process, and
network access, none of which Cave can provide from pure Cave. The native call
boundary has to exist before any of that. This ADR proves the boundary with the
smallest sound surface: calling C functions that take and return fixed-width
integers. Pointers, borrowed buffers, and foreign ownership are deliberately
**out of scope** — their lifetime and aliasing rules deserve their own slice
where they can be specified and tested.

## Decision

### Syntax

A foreign function is declared, with no Cave body, as

```cave
extern "C" fn fixture_add(a: i32, b: i32) -> i32
extern "C" fn close(fd: i32) -> i32
```

The ABI string must be `"C"`; any other ABI is `E0712`. A declaration may be
`pub` and is otherwise an ordinary module member: its name is module-qualified
for Cave name resolution and type identity (`fs::close`), while the **raw
declared name is the C link symbol** (`close`). Symbol renaming (a `link_name`
attribute) is deferred.

### Supported types (the ABI mapping)

Only the fixed-width integer types cross the boundary in this slice:

| Cave type | C type (`<stdint.h>`) |
|-----------|------------------------|
| `i32`     | `int32_t`              |
| `i64`     | `int64_t`              |
| `u8`      | `uint8_t`              |
| *(no return)* | `void`             |

These are exactly the representations the C backend already emits for Cave
values (`cty`), so no conversion, widening, or marshalling happens at the
boundary — a Cave `i32` **is** an `int32_t`. Any other parameter or return type
(`bool`, `str`, `[T]`, references, structs, enums, arrays) is `E0713`. `bool` is
excluded on purpose: C `_Bool` has width and representation subtleties that a
later slice can address deliberately.

### Calls, linking, and execution

- A call to a foreign function type-checks like any other call against the
  declared signature, and lowers to the existing `Call` IR with a new
  `CallTarget::Foreign(symbol)` that carries the raw C symbol. No new IR
  instruction is introduced.
- The **C backend** emits one `extern <ret> <symbol>(<params>);` prototype per
  declaration and calls the symbol directly (no `cv_`-mangling). The symbol is
  resolved by the host C toolchain. `cave build`/`cave run` take a repeatable
  `--link <file|flag>` that is passed straight to the C compiler/linker, so a
  C source (`.c`), object (`.o`), archive (`.a`), or `-l`/`-L` flag supplies the
  definitions. libc is always linked, so libc wrappers need no `--link`.
- The **reference interpreter** has no FFI and must not pretend to: reaching a
  foreign call traps with a clear message (`ExecResult::trap`) rather than
  producing a fabricated result. Interpreter-based differential testing
  therefore only covers programs that do not call foreign functions — the native
  build is the executable semantics across the boundary.

### Diagnostics

- `E0712` — unsupported ABI (`extern "X"` with `X != "C"`).
- `E0713` — an `extern "C"` parameter/return type that is not `i32`/`i64`/`u8`.
- A link failure on a program that has `extern "C"` declarations is recognized
  (unresolved-symbol linker output) and reported as a clear FFI message naming
  `--link`, instead of a bare linker dump.
- Reaching a foreign call in the reference interpreter is a trap whose message
  names the foreign symbol.

### Safety

A foreign call is a trust boundary: the compiler verifies only the Cave side
(arity and the integer ABI). The C definition must honor the declared signature;
if it does not, behavior is the C side's responsibility. Because only integers
cross, there is no Cave-managed memory, ownership, or reference exposed to C in
this slice, so no Cave safety invariant (ownership, borrows, drop) can be
violated through it yet. Those guarantees must be re-examined — with explicit
rules — before pointers or borrowed buffers are allowed across the boundary.

## Consequences

Cave can call C, which unblocks building ordinary-Cave stdlib wrappers over the
platform. The first such wrapper is a built-in `fs` module (ADR follow-through):
thin wrappers over libc descriptor calls (`close`, `dup`, `fsync`, `ftruncate`,
`lseek`, `isatty`), all integer-only, exercising the boundary against real libc.
Deferred to later FFI slices: pointers and borrowed buffers (and their lifetime
rules), foreign ownership/allocator pairing, `bool`/enum/struct marshalling,
symbol renaming, callbacks, varargs, and errno exposure.

## Proof obligations

- A fixture taking/returning `i32`/`i64`/`u8` links via `--link` and computes
  the expected results natively, sanitizer-clean (ASan/UBSan).
- Unsupported types (`E0713`), unsupported ABI (`E0712`), and a missing link
  symbol each produce a clear diagnostic.
- The reference interpreter refuses a foreign call with a message naming the
  symbol; a program that merely *declares* an uncalled extern still interprets.
- The `fs` wrappers link against libc with no `--link` and behave correctly
  (`dup_fd(1)` then `close_fd` twice yields `0` then `-1`), sanitizer-clean under
  both placement strategies.
