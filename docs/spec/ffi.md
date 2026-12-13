# Cave FFI — C calling boundary (normative)

Status: adopted — the integer slice (ADR 0024, with `f64` added by ADR 0200),
the borrowed-buffer slice
(ADR 0025), and open-by-path / header-checked shims / extern link names
(ADR 0026). This document is normative for what is implemented; anything not
stated here is not supported.

## Declaration

A foreign C function is declared with no body:

```
extern "C" fn <name>(<param>: <ty>, ...) [-> <ty>] [= "<symbol>"]
```

- The ABI string must be exactly `"C"`. Any other ABI is rejected (`E0712`).
- `extern` declarations are module members: `pub` exports them, and the name is
  module-qualified for Cave resolution and type identity (`fs::close`). By
  default the **unqualified declared name is the C link symbol** (`close`).
- The optional **link-name clause** `= "<symbol>"` (ADR 0026) overrides the link
  symbol, decoupling it from the Cave-visible name. For example
  `pub extern "C" fn read(...) -> i64 = "cave_fs_read"` is called in Cave as
  `fs::read` but links to `cave_fs_read`. A non-string after `=` is a parse
  error.
- A declaration has no body and ends at the statement boundary (newline).

## Type mapping (ABI)

Only fixed-width integers and `f64` cross the boundary by value. The mapping is
identity — a Cave value already has the C representation, so nothing is
converted or marshalled:

| Cave      | C (`<stdint.h>`) | Notes                     |
|-----------|------------------|---------------------------|
| `i32`     | `int32_t`        | two's complement          |
| `i64`     | `int64_t`        | two's complement          |
| `u8`      | `uint8_t`        | unsigned 8-bit            |
| `f64`     | `double`         | IEEE binary64 (ADR 0200)  |

A declaration is trusted: declaring a C `double` function as returning `i64`
(or the reverse) compiles, and the caller reads the wrong register, a
nonsense value. Declare the C prototype's exact types.
| *(none)*  | `void`           | omitted return type       |

A **parameter** may additionally be a borrowed byte buffer (see below). Any
other parameter or return type — `bool`, `str`/`bytes` by value, `[T]`, arrays,
structs, enums, non-buffer references — is rejected (`E0713`). `bool` is
intentionally excluded until C `_Bool` representation is specified deliberately.
A **reference return type** is rejected as `E0412` (a reference could outlive
its referent), so a foreign function may borrow a buffer but not return one.

## Borrowed byte buffers (ADR 0025)

An `extern "C"` **parameter** may be a borrowed byte buffer. Each such parameter
expands to **two** C parameters — a data pointer and a `size_t` element (byte)
count — passed off the Cave buffer header with no copy or marshalling:

| Cave parameter | C parameters                | Access     |
|----------------|-----------------------------|------------|
| `&bytes`       | `const uint8_t *, size_t`   | read       |
| `&str`         | `const uint8_t *, size_t`   | read       |
| `&mut bytes`   | `uint8_t *, size_t`         | read/write |

`&mut str` is rejected (`E0713`): a foreign write could break the UTF-8
invariant. Non-`u8` buffers (`&[i32]`), references to aggregates, and bare
pointers are likewise rejected.

A buffer-reference argument is formed as an ordinary Cave borrow (`&buf` /
`&mut buf`), so the borrow checker applies unchanged:

- an exclusive `&mut buf` cannot coexist with any other live borrow of `buf`, so
  `f(&buf, &mut buf)` (or `f(&mut buf, &mut buf)`) is rejected (`E0401`);
- the buffer stays live, and cannot be moved/dropped/grown/reassigned, while
  borrowed (the borrow's region is the call);
- references do not escape, so the pointer cannot outlive the buffer.

An **empty** buffer is passed as `(NULL, 0)`.

The compiler checks only the Cave side. The **foreign function must**: access
only `[0, len)`; treat `&bytes`/`&str` as read-only; and **never retain the
pointer or length past return** — Cave guarantees validity for the call's
duration only and may relocate or free the buffer afterward.

## Target guarantee (LP64)

The integer ABI maps Cave `i64` onto C `off_t` (`lseek`/`ftruncate`) and
`ssize_t` (`read`/`write`), and a buffer length onto `size_t`. These are 64-bit
on the LP64 Linux targets Cave supports. Whenever a program contains any
`extern "C"` declaration, the generated C includes `<sys/types.h>` and asserts
`sizeof(size_t) == sizeof(ssize_t) == sizeof(off_t) == 8` against the platform
headers; a target where any differs **fails to compile** rather than
miscompiling the boundary. (If Cave gained such a target, a C shim compiled
against platform headers, converting and range-checking at the boundary, would
replace the direct declarations.)

## Calls

A call to a foreign function type-checks against its declared signature exactly
like a Cave call. Natively it compiles to a direct C call of the link symbol.

## Linking

`cave build` and `cave run` accept a repeatable `--link <arg>` passed straight to
the host C toolchain:

```
cave run app.cave --link fixture.c           # compile & link a C source
cave build app.cave --link libfoo.a -o app   # link an archive
cave run app.cave --link=-lm                 # a linker flag
```

libc is linked automatically, so libc wrappers (e.g. the built-in `fs` module)
need no `--link`. A link failure on a program containing `extern "C"`
declarations is reported as a clear FFI diagnostic that names `--link`, rather
than only a raw linker dump.

## Header-checked libc shims (ADR 0026)

Cave **never emits its own prototype for a libc symbol.** Equal type widths (the
assertions above) do not prove a hand-written prototype matches libc's real
declaration, and some libc functions (e.g. `open`) are variadic, where a
fixed-arity prototype is undefined behavior. Instead, a built-in module that
calls libc routes every call through a C **shim** that `#include`s the real
system headers and calls libc through its actual declaration, exposing a
fixed-width `cave_*` symbol that Cave binds to:

```c
int64_t cave_fs_read(int32_t fd, uint8_t *buf, size_t len) {
    return (int64_t)read(fd, buf, len);  /* checked against <unistd.h> */
}
```

The shim is embedded in the compiler and appended to the generated C whenever
the module is used, so the emitted translation unit links standalone (no extra
files, no `--link`). A program containing any `extern "C"` declaration emits
`#define _POSIX_C_SOURCE 200809L` as its first line so the shim's POSIX
declarations are in scope. (A user's own `--link` C is unaffected: there Cave's
emitted prototype is the contract the user's separately-compiled C must satisfy,
not a guess at a third party's declaration.)

## Reference interpreter

The reference interpreter (the executable semantic oracle, ADR 0009) has no FFI.
Reaching a foreign call traps with a message naming the symbol; it never
fabricates a result. Differential testing against the interpreter therefore
covers only programs that do not call foreign functions — the native build
defines behavior across the boundary.

## Safety and scope

A foreign call is a trust boundary. The compiler checks only the Cave side
(arity, the integer ABI, and the borrow rules for buffer references); the C
definition must honor the declared signature and the buffer obligations above.
A borrowed buffer exposes Cave-managed memory to C **for the call's duration
only**, under the borrow checker's exclusivity and liveness guarantees; nothing
Cave-owned is handed to C to keep.

Deferred to later FFI slices (each with its own rules and tests): foreign
ownership and allocator pairing (a buffer C allocates/frees or retains), buffers
of non-`u8` elements, creation flags/modes for `open` (`O_CREAT`/`O_WRONLY`/mode
bits), slice (sub-buffer) views, `bool`/enum/struct marshalling, callbacks,
varargs, and `errno`/`Result` error reporting. (Open-by-path, extern link names,
and header-checked libc shims arrived in ADR 0026.)

## Diagnostics

| Code    | Condition                                                                 |
|---------|---------------------------------------------------------------------------|
| `E0712` | `extern` names an ABI other than `"C"`.                                   |
| `E0713` | An `extern "C"` type is unsupported — not `i32`/`i64`/`u8`/`f64`, a `void` return, or a borrowed byte buffer parameter (`&bytes`/`&str`/`&mut bytes`). Includes `&mut str` and non-`u8` buffers. |
| `E0401` | A buffer-reference argument conflicts with another live borrow of the same buffer at the call. |
| `E0412` | A foreign function declares a reference (e.g. buffer) **return** type.    |

(A missing link symbol is a C-toolchain link error, surfaced with an FFI hint;
reaching a foreign call in the interpreter is a runtime trap, not a code.)
