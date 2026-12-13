# ADR 0119 — A2: a note for an unimported `std` function; no false E0409 in a failed call

**Status:** Adopted (2026-12-08).

## Context

An A2 *repair* evaluation (`docs/ai/evaluations.md`, 2026-12, repair)
gave a fresh agent on Sonnet a program with 11 errors to fix using only the
diagnostics. It succeeded in three `check` runs, and 9 of the 11
diagnostics gave the exact fix on their own. Two did not.
- **`bytes_eq(...)` without `use std::bytes_eq` was a bare E0200,** "call
  to undefined function". The agent had to search the reference to find
  where the function lives.
- **The same call's argument `&entries[i].word` got E0409,** "a reference
  may only be created in a `let` binding or as a function argument", even
  though it *was* a function argument. When a call fails (an unknown
  callee, or a wrong argument count), its arguments are still checked for
  their own errors. The recovery loops used `check_expr`, which reports
  any `&` as misplaced.

## Decision

1. **The `std` function note.** E0200 on a call to an undefined `f` that
   the built-in `std` module declares as `pub fn f` gets the note: "`f` is
   a function in module `std`: add `use std::f`, or call it as
   `std::f(...)`".
   - The check reads `std`'s embedded source, so it works whether or not
     `std` is loaded.
   - When `f` is `Ok`, `Err` or `Some`, the existing variant note is given
     instead.
   - It is a note, not a fix: two edits are equally valid.
2. **Recovery arguments.** The recovery loops of a failed call to a
   *function* now check each argument with `check_arg_for_recovery`. There
   are three: one in `check_call` and two in `check_generic_call`. A fresh
   `&x` / `&mut x` goes through the borrow check, as it would in a resolved
   call. Any other argument is checked as before.
   - The borrow check still reports the argument's own errors. For
     example, `&s[i].field` is E0315 with its note, and `&mut` of an
     immutable binding is E0408.
   - **The other recovery loops keep `check_expr`.** These are the ones in
     variant constructors and in the `print`, `push`, `pop`, `len`,
     `is_utf8`, `file_adopt`, `file_release` and `to_bytes`/`to_str`
     built-ins. None of these ever takes a reference, so a `&x` argument
     there is a real E0409.
   - My first version also changed those loops, which hid real E0409s;
     review S1 caught this.

## Verification

Test `std_function_note_and_no_e0409_in_failed_calls` covers:
- the note, and a single error, for an unimported `bytes_eq` with `&`
  arguments;
- no `std` note for an unknown non-`std` name, and no E0409 for its `&x`
  argument;
- a wrong argument count with `&x` arguments gives only E0304;
- `push(s, &x, 3)`, and `Q::V(&x, 2)` for a one-payload variant, still
  report E0409;
- a genuinely misplaced `&` is still E0409;
- the imported form checks.
