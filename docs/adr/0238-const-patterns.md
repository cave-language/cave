# ADR 0238: Constants as `match` patterns

- **Status:** Accepted by the owner 2026-12-14, for the next beta. Not
  in 0.1.0-beta.1.
- **Date:** 2026-12-14

## Context

ADR 0227 added literal patterns (`match n { 250 => ... }`) and ADR 0234
top-level constants. Protocol and status codes are the typical use of
both, and together they invite `match code { OK => ... FAIL => ... }`.
Without this ADR, `OK =>` on an integer subject is E0300 ("a pattern on
`i32` is a literal or `_`"), and the program must repeat the number.

A known trap elsewhere: in Rust, an identifier pattern that is not a
constant is a new binding that matches everything. In Cave a bare name
on a literal `match` is never a binding, so there is no such trap: it is
a constant or an error.

## Decision

- On a literal `match` (an integer, `u8` or `bool` subject), a pattern
  that is a bare name naming a constant in scope (declared in the module
  or imported with `use m::NAME`) is that constant's value, exactly as if
  the literal were written. It may be one of several alternatives
  (`FAIL | 551 =>`).
- The constant's type must equal the subject's: an `i64` constant on an
  `i32` subject is E0300 "constant `A` has type `i64`, but this `match`
  is on `i32`"; an `f64` constant notes that an `f64` is not a pattern.
- Coverage, unreachable arms and duplicates use the value: two constants
  with the same value are E0703 "value `B` is already covered".
- A constant whose declaration failed is reported there only; the arm
  adds nothing.
- A local or parameter of the same name hides the constant, in a
  pattern as in an expression; since a local is never a pattern, that is
  E0300 "`OK` is a local variable here, which hides the constant `OK`",
  with the note to rename the local.
- In the arm's body the name is still the constant (it is not bound).
- On an enum `match`, a bare name is a variant, as before; a constant of
  the same name does not change it.
- `m::NAME =>` is not a pattern: it stays one E0100 ("a match pattern
  names the variant alone"). Its note "write `NAME` here, without the
  enum's name" is now given only when the qualifier is capitalized, like
  an enum's name; for `codes::OK` the fix is a `use`, which the parser
  cannot know is right. An enum with a lowercase name (`lower::a =>`)
  loses that note; the error is unchanged. The checker adds no second
  error for it.
- **Implementation.** The linker records each bare pattern name that
  resolves to a constant, keyed by its span (as for constant uses in
  expressions, ADR 0234); the checker reads the constant's computed value
  as a pattern literal. IR and backends are unchanged.

## Consequences

- `match code { OK => ... }` reads like the protocol it implements.
- Not yet: qualified constants in patterns, ranges of constants.
- `docs/spec` is owner territory and is updated with ADR 0234 on adoption.

## Alternatives

- **Accept `m::NAME` in patterns.** Needs the parser to keep the
  qualifier and the linker to decide between an enum (the existing
  E0100) and a module's constant. Deferred; `use` covers it.
- **Allow a constant of a different integer type when the value fits.**
  Cave never converts integer types implicitly. Rejected.

## Review

An independent review of ab9a7c2 found a blocker: the checker bound each
bare pattern name as a local (to keep a rejected pattern to one error),
so a constant used in its own arm's body (`OK => { print(OK) }`) reached
lowering as a local without storage and crashed the compiler. Constant
patterns are no longer bound. It also found that a local did not hide a
constant in a pattern, unlike in expressions; that is now the E0300
above. Both have tests. The lost note for lowercase enum names is
documented above.

## Verification

- e2e `const_patterns`: integer, `u8` (hex constants) and `bool`
  subjects, a constant among alternatives, natively and in the
  interpreter; the type, `f64`, duplicate, failed-constant,
  missing-`bool`-value and not-a-constant errors, one each; an enum
  `match` with a same-named constant; an imported constant; `codes::OK =>`
  as one E0100 without the enum note; the constant used in its arm's
  body (natively and in the interpreter), assigned there (E0315), and
  hidden by a local.
