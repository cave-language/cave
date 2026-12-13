# ADR 0172 — A final `_` arm in `match`

**Status:** Adopted (2026-12-10), for owner review. Part of the owner's
request on the night of 2026-12-10 to bridge the gap to the beta. It was
implemented in its own commit, so it can be reverted alone.

## Context

ADR 0018 made `match` cover every variant exactly once, with no wildcard.
The reference told users to "classify once" with a helper to avoid long
matches. Code that cares about one variant of a large enum (`Some` of an
`Option` read from a result, one error kind out of many) had to list every
other variant with an empty arm. `_ =>` was `E0702` ("no variant `_`")
plus `E0701`.

## Decision

- `_ => { ... }` is a **wildcard arm**. It matches every variant that no
  earlier arm names, binds nothing, and must be the **last** arm.
- With a `_` arm, a `match` is exhaustive (`E0701` cannot fire).
- **Errors, all reusing existing codes:**
  - an arm after the `_` arm, including a second `_`: `E0703` "this arm
    is unreachable";
  - a `_` arm when the arms above already cover every variant: `E0703`
    "covers no variant";
  - `_(x) =>`: `E0704`, since `_` takes no payload.
- `_` can no longer name an enum variant (`enum E { _, A }` is `E0100`);
  it would be ambiguous with the arm. Binders keep their existing
  meaning: `Some(_) =>` still binds the payload to an ordinary name `_`.
- **Ownership.** A `match` still consumes its subject (ADR 0022). In a `_`
  arm on a move-only enum, the subject is dropped on entry to the arm:
  the active variant's payload is destroyed before the arm's body runs.
  This differs from a named arm, where unused binders are dropped at the
  arm's end. The difference is only observable for payloads whose
  destruction has an external effect (a `File` closes earlier).

## Lowering

The tag-test chain skips the wildcard arm; its fall-through, previously
`Unreachable`, jumps to the wildcard body. That body starts with
`Drop { subj_slot }` when the subject type is move-only, so the subject
slot is unowned at the join on every path, as drop elaboration requires
(the other arms move it out).

## Not adopted

Nested patterns, literal patterns, guards, `match` as an expression.

## Tests

`a_wildcard_arm_covers_the_remaining_variants`: owning `Option<str>`,
`Result<str, str>` and a user enum with an owning variant, a `continue`
inside a `_` arm in a loop, a function returning from every arm; output
checked, and clean under ASan/UBSan with leak detection under both
placement strategies. Each error case gives exactly one error.
