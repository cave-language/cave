# ADR 0021 — `?` error propagation on `std::Option` (M5)

- Status: Accepted
- Date: 2026-11-24
- Builds on: ADR 0020 (`std` module and `?` on `std::Result`).

## Context

ADR 0020 added postfix `?` for `std::Result`. This extends the same operator to
`std::Option`, so a function returning an `Option` can thread fallible optional
lookups without manual `match`. The design deliberately leaves automatic prelude
imports and `From`-style error conversion as separate decisions (name resolution
and conversion semantics, respectively).

## Decision

- **Syntax** is unchanged: postfix `expr?`, binding like `.field`/`[i]`. `?` now
  accepts an operand of canonical `std::Result<T, E>` **or** `std::Option<T>`,
  recognized by qualified base name (a user enum named `Option` in another
  module is a different nominal type and is **not** accepted).
- **Typing.** `expr?` on a `std::Option<T>` requires the enclosing function to
  return a `std::Option<U>`. Unlike `Result`, there is no error type to match:
  `None` carries no payload, so the operand payload `T` and the return payload
  `U` are **independent** (an `Option<i32>?` may appear in a function returning
  `Option<bool>`). The result of `expr?` is `T` (the `Some` payload).
- **Semantics.** Evaluate the operand **once**. On `Some(v)` the expression is
  `v`; on `None` the function **returns `Option::None`** early — rebuilt as the
  enclosing function's own return `Option` instance (payload-free).
- **Lowering (no backend changes).** `?` continues to lower in `cave-ir` to the
  existing enum/branch/return instructions, generalized so the early-return arm
  carries a payload only when the early variant has one: `Result::Err(e)`
  extracts and re-wraps `e`; `Option::None` extracts nothing and builds a
  payload-free `None`. The early exit is a real `Return`, so **drop elaboration**
  (ADR 0011/0013) already drops every still-owned needs-drop local before it —
  exactly-once cleanup on the `None` path with no new machinery. The IR, C
  backend, and interpreter are unchanged.
- **Diagnostics.** The operand/return "kind" must agree:
  - **E0708** — `?` on a `std::Result` in a function not returning `Result`
    (unchanged).
  - **E0711** (new) — `?` on a `std::Option` in a function not returning
    `Option` (e.g. `Option?` in a `Result` function).
  - **E0710** — `?` on a value that is not a canonical `std::Result`/
    `std::Option` (a non-enum, a non-generic enum, or a user enum named
    `Option`/`Result` in another module). Its explanation was broadened from the
    ADR 0020 wording; the code's identity is unchanged.
  - **E0709** (error-type mismatch) applies to `Result` only, as before.

## Restrictions (this slice)

- `?` supports canonical `std::Result` and `std::Option` only.
- No automatic prelude: `Option`/`Result` are still imported explicitly. Making
  them implicit is a name-resolution decision deferred to its own slice.
- No error conversion: `Result?` still requires equal `E` (a `From`-style
  widening needs traits). This is orthogonal to `Option?`, which has no error
  type at all.

## Consequences

`Option` and `Result` now share one propagation operator with a single lowering.
The remaining follow-ons — an automatic prelude and error conversion — are
independent and need no change to this design.

## Proof obligations

- `?` on an `Option` type-checks only when the enclosing function returns a
  `std::Option`; otherwise E0711 (or E0710 for a non-canonical operand). Positive
  and negative tests cover both, plus the symmetric `Result?`-in-`Option` case.
- The operand is evaluated exactly once and code after `?` is skipped on `None`
  (observable via a side-effecting operand and a post-`?` print).
- The lowered `None` path is a genuine `Return`, so a live owning `[T]` local is
  dropped exactly once — verified by a differential run and ASan/UBSan/LSan.
- Interpreter and C backend agree on both branches, including an
  `Option<i32>?`-in-`Option<bool>` case where the payload types differ.
