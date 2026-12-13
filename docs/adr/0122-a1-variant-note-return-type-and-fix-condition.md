# ADR 0122 — A1: the variant note names a non-`Result` return; capabilities state when a `fix` is kept

**Status:** Adopted (2026-12-08).

## Context

An A1 evaluation (`docs/ai/evaluations.md`, 2026-12, JSON-only repair) gave
a fresh agent on Haiku a broken program. It could use only the compiler's
machine interfaces: `capabilities --json`, `check --json`, `explain --json`
and `--inspect --json`, with no documentation. It repaired the program in
two `check --json` runs, and reported the following.
- **The `Ok` note led the wrong way here.** The program's `return Ok(0)`
  is in `fn main() -> i32`. The ADR 0111 note says to write
  `Result::Ok(...)` with `use std::Result`. Following it would only trade
  the error for a type mismatch: the fix is `return 0`.
- **`capabilities --json` contradicted `check --json`.** It lists an E0202
  let-to-var `fix` as supported, yet both E0202 diagnostics had `"fix":
  null`.
  - That is the documented policy (INTERFACE.md, ADR 0094): a fix is kept
    only when the edited program has no errors. Here the `Ok` error had no
    certified edit, so no edits were offered at all.
  - But `capabilities --json`, the only description an agent limited to
    the machine interface sees, did not say so.

## Decision

1. **The return-type note.** E0200 for a bare `Ok`/`Err`/`Some` call adds
   a second note, "this function returns `i32`, not a `std::Result`: to
   return a plain value, write `return <value>` without `Ok(...)`". All
   of these must hold:
   - the call is the whole operand of a `return`;
   - the function returns a value (not `unit`) that is not that `std`
     enum;
   - the function is not a generic instance.
   Otherwise the advice would be wrong:
   - in a function that returns nothing, `return <value>` is E0305;
   - in `let x = Some(3)` nothing is returned;
   - in a generic instance, the substituted type is not what the source
     declares.
   My first version had none of these conditions; review V1–V3 caught
   this.
2. **The capabilities condition.** `capabilities --json` gains
   `repair_candidates.condition`, an additive string field (no schema
   change): "a fix is kept only when the edited program has no errors,
   with that edit alone or with all offered edits together; so a program
   with an error that has no certified edit gets no edits at all; and no
   edit is offered inside a generic function or enum".
   - The certification policy itself is unchanged.

## Verification

Test `variant_note_names_a_non_result_return_and_caps_state_fix_condition`
covers:
- the note for `return Ok(0)` in a function returning `i32`;
- no note in functions returning `Result` or `Option`, in a function with
  no return type, for `let x = Some(3)`, or in a generic instance;
- the `condition` field.
