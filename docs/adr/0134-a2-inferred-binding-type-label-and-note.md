# ADR 0134 — A2: point an integer mismatch at the initializer that fixed a binding's type

**Status:** Adopted (2026-12-08).

## Context

An A2 evaluation (`docs/ai/evaluations.md`, 2026-12, SQLite aggregate on
Haiku) wrote `var total = 0 - 1`, then `total = sqlite::column_int(&st, 0)`
and `return total` in a function returning `i64`. It got:
- E0300, "expected `i32` for the assigned value, found `i64`";
- E0305, "expected `i64` for the return value, found `i32`".

Neither error had a note, and both pointed away from the cause: the
unannotated initializer that made `total` an `i32`. The agent rated both
"misleading". It fixed them by guessing at `var total: i64`.

## Decision

1. **Record the initializer.** A `let`/`var` with no type annotation
   records its initializer's span. It also records whether the initializer
   is built only from integer literals and arithmetic (`0`, `-1`, `0 - 1`).
2. **When it applies.** The mismatch must be between two integer types,
   and must involve such a local named directly in one of two places:
   - as the target of a plain assignment (`total = e`);
   - as the operand of a `return`.
3. **What the error gets:**
   - a label on the initializer: "`total` got type `i32` here";
   - a note: "`total` has no type annotation, so it took `i32` from its
     initializer".
4. **The note's advice.**
   - **Certain:** if the initializer is literal-only and the needed type is
     `i64`, the note says "declare it with the type: `var total: i64 =
     ...`". This is certain to work, since every literal that typed as
     `i32` or `u8` fits `i64`. For an assignment, the note always says
     `var`, because assigning to a `let` is also E0202 and the combined fix
     is `var x: i64` (review nit).
   - **Otherwise** it suggests `as <type>`, or declaring the type and
     converting the initializer. It is a note, not a fix.
5. **Unchanged:**
   - the error code;
   - the message wording;
   - the expected/found order;
   - non-integer mismatches.

**Reference:**
- the Bindings section says an unannotated binding takes its initializer's
  type for good, with the `column_int` example;
- the SQLite recipe says `column_int` needs an `i64` variable, and covers
  `bind_int` and a one-row aggregate.

## Verification

Test `inferred_binding_mismatch_points_at_the_initializer` covers:
- the literal case: label plus annotation note, for both the assignment and
  the return;
- a call initializer: the `as` note;
- the corrected program runs.
