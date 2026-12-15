# ADR 0236: `bool` to integer with `as`

- **Status:** Accepted by the owner 2026-12-14, for the next beta:
  `false` is 0 and `true` is 1, for `u8`, `i32` and `i64`. Not in
  0.1.0-beta.1.
- **Date:** 2026-12-14

## Context

`as` converts between the integer types and `f64` (ADR 0029, 0195); any
other operand is E0714. Counting the elements that satisfy a condition,
or turning a flag into a 0/1 column, then needs a statement:
`if c { n = n + 1 }` instead of `n = n + c as i32`. Rust and C programs
(and models trained on them) write the cast form, and the language
reference lists "non-integer casts (`bool`↔int)" as not yet implemented.

## Decision

- `e as T`, where `e` is a `bool` and `T` is `u8`, `i32` or `i64`, is `1`
  when `e` is true and `0` when false. It never traps.
- **No conversion to `bool`.** `n as bool` stays E0714, now with the
  note "for \"not zero\", compare instead: `n != 0`" (`x != 0.0` for an
  `f64`; the operand's own name when it is a plain name): a comparison says which values are true, where a cast would
  hide a choice C and Rust make differently (C: non-zero; Rust: no cast).
- `b as f64` stays E0714, with the note `(b as i32) as f64`: one way to
  write each conversion.
- **Lowering.** A branch on the operand stores `1` or `0` into a slot,
  joined and loaded, exactly as `&&` and `||` are lowered. The IR `Cast`
  instruction stays numeric-only (the verifier still rejects a `bool`
  operand, as the adversarial test `rejects_cast_non_integer_operand`
  checks), so the C backend and the interpreter are unchanged. Because
  the cast creates blocks, an expression containing it spills earlier
  operands to slots, as with `&&`.

No valid program changes: every `bool as T` was E0714. In a generic
function, `x as i32` with `T = bool` is now accepted at that
instantiation, as any cast is checked per instantiation. Two existing
tests encoded that rejection: `cast_rejects_non_integer_operand` now
casts a struct, and `f64_mistakes_get_certain_fixes` expects the new
`bool as f64` note.

## Consequences

- `count = count + (b[i] == '\n') as i32` and `flags as u8` work.
- `docs/spec/semantics.md` (the conversions paragraph) is owner
  territory and is updated on adoption.

## Alternatives

- **A `Cast` from `bool` in the IR.** One instruction instead of a
  diamond, but it changes the verifier's contract and both backends,
  and the optimizer turns the diamond into the same code at `-O2`.
  Rejected for now.
- **Conversion to `bool` as "non-zero" (C).** Two spellings for one
  comparison, and the rule is not obvious to a reader. Rejected.

## Verification

- e2e `bool_to_integer_casts`: every integer type; casts inside `+`,
  `*`, a call argument after a borrow, an index, a struct literal, an
  array literal, a `while` condition and a `push`; `!t as i64`;
  the native build, data-stack placement, the interpreter and ASan/UBSan
  (when a sanitizer build is available; the helper skips otherwise)
  agree; the three E0714 cases give one error each with their notes.
  The review also compared `--release` by hand.

## Review

An independent review of 84ae822 approved with fixes: the `cave explain
E0714` text and `features.json` did not mention the new conversion; the
notes used placeholder names; this ADR overstated `--release` coverage
and did not mention generics. All fixed. It found no verifier error in
any expression context, unchanged borrow checking, and the result slot
handled as `&&`'s is.
