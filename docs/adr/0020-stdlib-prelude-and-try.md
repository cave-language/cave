# ADR 0020 — The `std` module and `?` error propagation (M5)

- Status: Accepted
- Date: 2026-11-24
- Builds on: ADR 0017 (modules), ADR 0018 (tagged unions), ADR 0019 (generics).

## Context

Generics (ADR 0019) made `Option<T>` and `Result<T, E>` expressible as ordinary
library enums, but every program still had to declare them in-tree. This ADR
lands them in a canonical standard-library module and adds `?` error
propagation. Two deliberately small slices:

1. **`std` as a canonical module.** `Option`/`Result` as ordinary `pub` generic
   enums in a built-in module `std`, imported explicitly (`use std::Option`).
2. **`?` on `Result`.** Postfix propagation sugar, `Result` first.

Move-only payloads and trait bounds remain out of scope (separate slices), so
propagation has a small, fixed set of semantics to verify before it must handle
ownership transfer or error conversion.

## Decision

### Slice 1 — the `std` module

- `std` is a **built-in module shipped with the compiler** (its source,
  `std/std.cave`, is embedded via `include_str!` and exposed as
  `cave_sema::STD_SOURCE`). When a program references module `std`, the loader
  supplies the embedded source instead of looking for `std.cave` on disk, so
  `use std::Option` resolves anywhere, with no source root or `--dep` wiring. A
  user file literally named `std.cave` does not shadow it.
- Its contents are **ordinary Cave**: `pub enum Option<T> { None, Some(T) }` and
  `pub enum Result<T, E> { Ok(T), Err(E) }`. Nothing about them is special-cased
  in the type system; they are generic enums under ADR 0019.
- **Explicit imports only** in this slice (`use std::Option`), so the module
  path and nominal type identity are exercised before an automatic prelude is
  added. Type identity includes the defining module (ADR 0017), so
  `std::Option<i32>` named in two different modules is the **same** type and a
  value of it passes across their boundary.
- **Return-type inference is pinned down, not changed.** A generic *function*
  call still infers its type arguments from its value arguments only (ADR 0019);
  the expected/return type never drives a function's type parameters. A call
  whose type parameter appears only in the return type (e.g. `fn none<T>() ->
  Option<T>`) is therefore **E0705 (ambiguous)** and must use turbofish
  (`none::<i32>()`). (Enum *construction* still takes a payload-free variant's
  type argument from the expected type — that is a construction rule, not call
  inference.)

### Slice 2 — `?` on `Result`

- **Syntax.** Postfix `expr?`, binding like `.field`/`[i]` (tighter than unary),
  lexed as a new `?` token.
- **Typing.** `expr?` requires `expr : std::Result<T, E>` and an enclosing
  function returning `std::Result<U, E>` with the **same** error type `E`. The
  result type of `expr?` is `T` (the operand's `Ok` payload). `Result` is
  recognized by canonical qualified name `std::Result`; a user enum of another
  module that happens to be called `Result` does not participate.
- **Semantics.** Evaluate the operand **once**. On `Ok(v)` the expression is
  `v`; on `Err(e)` the function **returns** `Result::Err(e)` early, re-wrapped
  into the enclosing function's own return instance (same `E`).
- **Lowering (no backend changes).** `?` lowers in `cave-ir` to the existing
  enum/branch/return instructions: route the operand through a slot, read its
  tag, branch; the `Err` arm extracts the payload, builds the return
  `Result::Err`, and emits a real `Return`; the `Ok` arm extracts the payload as
  the expression's value and continues. Because the early exit is an ordinary
  `Return` terminator, **drop elaboration** (ADR 0011/0013) already inserts the
  destructor calls for every still-owned needs-drop local before it, so live
  owning locals are dropped exactly once on the error path. The IR, C backend,
  and interpreter are unchanged.
- **Diagnostics.**
  - **E0708** — `?` in a function whose return type is not `std::Result<_, _>`.
  - **E0709** — the operand's error type does not match the function's error
    type.
  - **E0710** — `?` applied to something that is not a `std::Result` (a non-enum,
    or `Option`/another enum; `Option` propagation is a later slice).

### Restrictions (this slice)

- `?` supports `std::Result` only; `Option` is deferred.
- No error conversion: the operand's `E` must equal the function's `E` (no
  `From`-style widening — that needs traits).
- Payloads stay copyable (ADR 0018/0019); the exactly-once-drop guarantee this
  slice verifies concerns *other* live owning locals, not the (copyable) `Result`
  operand or its payloads.

## Consequences

`Option`/`Result` are available without boilerplate, and `?` makes the common
`Result` plumbing concise while keeping deterministic cleanup. An automatic
prelude (implicit `use std::{Option, Result}`), `?` on `Option`, `From`-style
error conversion, and move-only payloads can each follow as separate slices
without revisiting this design.

## Proof obligations

- `?` only type-checks when operand and enclosing return are both `std::Result`
  with equal `E`; otherwise one of E0708–E0710 fires (positive + negative
  tests).
- The lowered error path is a genuine `Return`, so drop elaboration drops every
  still-owned needs-drop local exactly once — verified by a differential run and
  by ASan/UBSan/LeakSanitizer over a program with a live `[T]` local that exits
  via `?`.
- Interpreter and C backend produce identical observable behavior on the success
  and error paths (differential test).
