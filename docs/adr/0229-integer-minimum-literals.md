# ADR 0229: Integer minimums written directly

- **Status:** Accepted by the owner 2026-12-13 (the language rule), for
  the next beta, with the parser correction in the Review section. Not in
  0.1.0-beta.1. The specifications are updated.
- **Date:** 2026-12-13

## Context

A negative literal is unary minus applied to a positive literal, and the
positive literal must fit its type. So `-2147483648` is `E0302` for an
`i32`, and `-9223372036854775808` is the lexer's `E0003` (the magnitude
does not fit `i64`). The reference and known limitations tell users to
write `-2147483647 - 1`. Programs written from C, Rust or Go habits use
the literal, and a model that writes `i64::MIN` by value fails here.

## Decision

- **Folding:** unary `-` applied directly to an integer literal whose
  value is exactly one past the maximum of the expected type (`i32` when
  nothing else decides, or `i64`) is one literal with the negative value.
  `-2147483648` is the `i32` minimum and `-9223372036854775808` the `i64`
  minimum.
- **What "directly" covers:** the parser keeps no node for parentheses
  and ignores spaces and line breaks after a unary `-`, so
  `-(2147483648)`, `- 2147483648` and `-` then a line break then the
  literal fold the same way (Rust accepts these spellings too). A double
  negation, `--2147483648` or `-(-2147483648)`, is the outer `-` applied
  to the minimum, which wraps back to the minimum as the language
  specifies for `-(-2147483647 - 1)`.
- **The `i64` minimum where an `i32` is inferred** (`let b =
  -9223372036854775808`, `print(-9223372036854775808)`) is `E0302`
  "out of range for type `i32`", with a note to give the value the type
  `i64`. It was the lexer's "too large for `i64`", which is false of it.
- **Nothing else is folded.** `-5` is still `-` applied to `5`, so every
  expression that was valid has the same typed form, the same IR and the
  same generated C.
- **Lexer and parser:** `9223372036854775808` is no longer a lexer
  error. The parser reports it as `E0003`, with the same message,
  anywhere but directly after a unary `-` (`9223372036854775808`,
  `x - 9223372036854775808`, `-(9223372036854775808 + 1)`). The parser
  sees every function body, so this holds in a generic function that is
  never called, which the checker does not visit (owner review). A
  negated one that does not fold because another type is expected
  (`let x: u8 = -9223372036854775808`) is `E0003` from the checker.
- **C backend:** an `i32` or `i64` constant equal to the type's minimum is
  written `(INT32_C(-2147483647) - 1)` or
  `(INT64_C(-9223372036854775807) - 1)`. In C, `-9223372036854775808`
  negates a literal that fits no signed type.

## Consequences

- Programs that were rejected with `E0302` or `E0003` for exactly these
  two literals now compile. No accepted program changes.
- Diagnostics for invalid programs: a bare `9223372036854775808` is still
  `E0003`, now from the parser rather than the lexer (same message and
  span). As an array length or repeat count it is `E0003` from the
  parser plus, in checked code, `E0312` "invalid array length
  9223372036854775808" (it was `E0312` for length 0 plus `E0003`).
- **Specifications updated on adoption** (owner-approved, 2026-12-13):
  `docs/spec/semantics.md` (the minimum was "not writable"),
  `docs/spec/grammar.md` (`-2147483648` was "currently rejected") and
  ADR 0002's note on the same.
- `-2147483648` with an `f64` expected is still `E0300`, as any integer
  literal is there.

## Alternatives

- **Fold every negated literal.** Simpler to state, but it changes the
  typed tree of every negative literal in every program for no
  observable gain. Rejected.
- **Named constants (`i64::MIN`).** Cave has no associated constants or
  `const` items; this would need both.

## Review

The owner's review found that moving the magnitude check from the lexer
to the checker lost it in bodies the checker never visits:
`fn unused<T>(x: T) -> i64 { return 9223372036854775808 }` type-checked.
The check is now in the parser. Fixing that exposed an internal compiler
error for a negated literal of that magnitude where neither `i32` nor
`i64` is expected; it is now `E0003`. Both are regression cases in
`integer_minimum_literals`.

An independent review of the integration then found the same gap for an
array length or repeat count (`[0; 9223372036854775808]` in an unused
generic, a generic struct's field or an enum payload): the parser's
length reader took the value without reporting it. It now reports
`E0003` there too, restoring master's errors.

Also open, as reported by that review: where the literal's type comes
from generic inference (`idg(-9223372036854775808)` with
`fn idg<T>(a: T) -> T`, a generic struct field, `Option::Some(...)`),
it gets two errors, `E0302` and `E0003`, where master gave one `E0003`.
The program is invalid either way; annotating the type
(`let y: i64 = idg(-9223372036854775808)`) makes it valid.

One case remains open: in a generic function that is never called,
`return -9223372036854775808` where the return type is `i32`
type-checks. Before this ADR it was `E0003` (the lexer rejected the
magnitude whatever the context). Whether the negated literal is valid
depends on the type it is given, which the checker does not resolve in
such a body: the same gap as `return true` there. ADR 0226 does not
close it either, since it keeps only errors that hold whatever the type
arguments are, and `E0302` is not among them.
