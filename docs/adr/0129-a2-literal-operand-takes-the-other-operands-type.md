# ADR 0129 — A2: a literal operand is range-checked against the other operand's type

**Status:** Adopted (2026-12-08).

## Context

An A2 evaluation (`docs/ai/evaluations.md`, 2026-12, RPN calculator on
Haiku) wrote `(9223372036854775807 - d) / 10` with `d: i64`. It got
E0302, "integer literal `9223372036854775807` is out of range for type
`i32`".

The reference says literals are "typed by context, default `i32`". `3 - d`
already worked, because the literal is re-checked against the other
operand's type. But `check_operand_pair` first checked both operands with
the outer hint. So a literal that fits `i64` but not `i32` was rejected as
`i32` before it could take `d`'s type. Probes showed the same for
`d - 9223372036854775807`, comparisons, and a negated literal:
- `-5 + d` was E0300 ("no implicit conversion between `i32` and `i64`");
- `d + -9999999999` was E0302.

## Decision

1. **Check the non-literal side first.** When exactly one operand of an
   arithmetic or comparison operator is an integer literal, the other
   operand is checked first. The literal is then checked against that
   operand's type, if it is an integer type, and otherwise against the
   outer hint as before.
   - This changes only the order of **type checking**. Evaluation order is
     unchanged.
2. **A negated literal counts as a literal** (`-5`, `--5`), but it adopts
   only a signed type (`i32`, `i64`).
   - With `b: u8`, `b + -1` stays the existing E0300. It does not quietly
     become `b + 255`.
   - A plain literal adopts any integer type, as before, and is
     range-checked against it: `b - 300` is still E0302 for `u8`.

**Valid programs keep their meaning.** The literal side of a previously
accepted program was already re-checked against the other operand's
integer type, so its type does not change. The only effect is that
programs that were wrongly rejected are now accepted, and `-5 + d` now
type-checks where it was E0300.

**Also in the reference, from the same evaluation:**
- `MIN / -1` wraps to `MIN` and `MIN % -1` is `0`, as already defined
  (ADR 0002, `docs/spec/semantics.md`);
- assigning to an owning `var` drops the old value (ADR 0011).

## Verification

Test `literal_operand_takes_the_other_operands_type` covers:
- a large literal on either side of an `i64`;
- comparison;
- negated literals with `i64`;
- `b + -1` and `b - 300` with `u8` still rejected.
