# ADR 0117 — A2: a note for a call result used as a place, and no `&<error>` cascade

**Status:** Adopted (2026-12-08).

## Context

An A2 evaluation (`docs/ai/evaluations.md`, 2026-12, `digest`) gave a
fresh agent on Sonnet a task: print a file's SHA-256. It succeeded, and its
output matched `sha256sum`. Its only compile errors were:

    error[E0315]: this expression is not a place; only variables, fields, elements, and dereferences can be assigned or projected
      to_bytes(digest::to_hex(&d))
    error[E0300]: expected `&[u8]` for this argument, found `&<error>`

- **The first error had no fix.** `to_bytes` needs a place (it converts an
  owned binding), and a call's result is a temporary. The message spoke of
  "assigned or projected", which did not match what the agent was doing.
  It found the fix (bind with `let` first) by analogy with an unrelated
  example.
- **The second error was a cascade.** `b` had the error type, so `&b` was
  `&<error>`, and `expect_ty` skipped only a bare error type.

The reference's `crypto` section also still said "There is no hashing or
encryption yet", directly above the `digest` section.

## Decision

1. **The note.** E0315 for a non-place that is a function call carries
   the note: "a function call's result is a temporary value, not a place;
   to borrow, project, or convert it, bind it first, e.g. `let v =
   f(...)`, then use `v`".
   - The note is on the generic non-place branch, so it covers
     `to_bytes(f())`, `&f()` and `f().field`.
   - It is a note, not a fix.
2. **No cascade.** `expect_ty` now also returns early when either type is
   *built from* the error type (`&<error>`, `[<error>]`, `[<error>; N]`).
   - A type containing an error exists only after its root error was
     reported, so a check still never reports zero errors for an invalid
     program.
   - The suite passes unchanged.
3. **Docs.** The `crypto` bullet now says that `crypto` itself has no
   hashing, that hashing is in `digest` and password hashing in
   `password`, and that there is no encryption API.

## Verification

Test `call_result_as_place_gets_a_note_and_no_cascade`:
- `to_bytes(s())` then `&b`, and `&s()`, each give exactly one error
  (E0315 with the note), with no `<error>` text;
- the bound form checks.
