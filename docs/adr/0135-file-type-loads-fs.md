# ADR 0135 — Naming the built-in `File` type loads the `fs` module

**Status:** Adopted (2026-12-08).

## Context

`File` is a built-in type, written without a `use` (ADR 0028, ADR 0131). Its
destructor, `cave_drop_file`, calls `cave_fs_close`. That function is
declared by the `fs` module's `extern "C"` item and defined by the `fs` shim.
The loader loads `fs`, and links its shim, only when a module references
`fs` through a `use` or an `fs::` path.

So a program that names `File` but makes no `fs::` call, such as
`fn f(x: &File) -> i32 { return 0 }`, checked with zero errors. It then
failed in the C compiler: "implicit declaration of function
`cave_fs_close`". This is a valid program that did not build. The
independent review of 4e4dbb6 found it; the bug predates this session, and
was reproduced on 12a38de.

A real program usually gets a `File` from an `fs::` call, which loads `fs`.
But the reference now says `File` needs no `use`, which makes this easier
to hit.

## Decision

- **Loading.** A module whose type expressions name `File` anywhere (a
  signature, a field, an annotation, a type argument) gets a loader edge to
  the built-in `fs` module. `fs` itself names `File`, so it gets no edge to
  itself. A module that already references `fs` is unchanged.
- **The workspace graph** (`analyze --workspace`, ADR 0096) reports this
  edge as an import `{"from": M, "alias": "fs", "to": "fs"}`, because `fs`
  is loaded on that module's behalf. A qualified `fs::` path in that module
  already resolved without a `use`, so the edge adds no new name.
- **A program's own `struct File`** still shadows the built-in, as before.
  A module that declares its own `struct File` or `enum File`, or imports
  one with `use m::File`, gets no `fs` edge, because its `File` is that
  type. (`use fs::File` is E0602, so it never names the built-in, and is
  excluded from this rule.)

## Alternatives

- **Emit the shim whenever `cave_drop_file` is generated.** Rejected: the
  `extern` prototype for `cave_fs_close` comes from the loaded `fs` module.
  Without `fs`, the codegen would need a second, hand-written declaration of
  a foreign symbol.
- **Reject naming `File` without an `fs` reference.** Rejected: the program
  is valid, and valid programs keep their meaning.

## Consequences

- Programs that named `File` with no `fs::` call now build. No program that
  built before changes meaning.
- A program that names `File` pays the `fs` module's check cost even if it
  never opens a file.
- Test: `naming_file_without_an_fs_call_loads_fs`, in `crates/cave-cli/tests/e2e.rs`.
