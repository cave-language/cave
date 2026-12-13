# ADR 0120 — A2: one E0402 per conflicting `push`; E0701 shows the arms to add

**Status:** Adopted (2026-12-08).

## Context

A second A2 *repair* evaluation (`docs/ai/evaluations.md`, 2026-12,
repair 2) gave a fresh agent on Haiku a program with errors in five
classes:
- assigning to a `let`;
- a non-exhaustive `match`;
- an `i32`/`i64` mismatch;
- growing a borrowed sequence;
- using a moved value.

It succeeded in three `check` runs with no reference lookups, and reported
the following.
- **One `push` while the sequence was borrowed gave two E0402s:** "cannot
  grow `values`" and "cannot modify `values`", with the same span, the
  same loan and the same notes. `push` lowers to a `MayInvalidate` and a
  `SeqPush`, and the borrow checker reported each as a write.
- **E0701 named the missing variant, but did not show the arm to add.**

## Decision

1. **One E0402 per conflicting statement.** `check_write` skips a conflict
   when an E0402 with the same primary span and the same loan (first
   label) is already reported.
   - It keeps the first, "cannot grow", which is the more specific
     reason.
   - Two conflicting statements are still two errors.
   - `place_operands_preserve_borrow_rejections` pinned the duplicate pair
     in three cases. Each now expects one E0402. I checked against the
     previous build that each old pair was one `push` and one loan.
2. **The E0701 arm note.** E0701 carries the note "add an arm for each
   missing variant: `A(_, _) => { ... }`, `C(_) => { ... }`". It gives one
   `_` per payload value; `_` binders are accepted.
   - It is a note, not a fix: what each arm does is the author's decision.

## Not changed

**E0402 does not say the borrow is unused.** In this program the fix was
to delete `let first = &values[0]`, which was never used. A note saying
so would need a use analysis, and is a separate change.

## Verification

Test `push_conflict_reported_once_and_match_arm_note` covers:
- one `push` conflict is one error ("cannot grow", no "cannot modify");
- two conflicting `push`es are two errors;
- the E0701 note for payload and payload-free variants.
