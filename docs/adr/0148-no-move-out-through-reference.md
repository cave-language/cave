# ADR 0148 — No move out through a reference (E0510)

**Status:** Adopted (2026-12-08).

## Context

**The bug.** `check` accepted every program that moved a move-only value
out through a dereference, then `run` and `build` failed with an internal
compiler error. The IR verifier refuses a `Move` whose source is not a
whole slot. Three forms reached it:
- `let y = *r` with `r: &bytes`;
- passing `*r` to a by-value parameter;
- `match *c` on an owning enum, with or without binding its payload.

An evaluation found it. The SMTP command classifier needed to match a
borrowed `Cmd`. `match c` gave a bare E0700, and `match *c` passed
`check`.

**Why it matters.** Nothing unsafe ran, because the verifier caught it.
But `check` reported zero errors for a program that cannot build, which
breaks the owner's rule. An agent that trusts `check` hits an ICE with no
guidance.

Moving a field out was already rejected (E0503). A move whose place
starts at a dereference had no check.

## Decision

- **The rule.** Moving a move-only value out of a place whose root is
  `*r`, for a reference `r`, is `E0510`, a new code. Codes are never
  recycled.
  - It applies to `&` and `&mut` references alike. A move out through
    `&mut` would leave the referent owned twice too, and Cave has no
    replace/take primitive.
  - **The message:** "cannot move `T` out through a reference", with a
    note to pass the reference on, borrow what is needed, or move the
    owner.
- **For `match *r` on an owning enum,** E0510 says it in `match` terms:
  "cannot match `K` through a reference: it owns data". The note says to
  match in the function that owns it and pass on what the arms compute.
- **`match r` on a reference to an enum (E0700)** gets a note that fits
  the enum:
  - copyable: write `match *r`;
  - owning: the same advice as above.
- **Copyable values are unaffected.** `match *r` on a copyable enum, and
  `*r` reads of copyable values, keep working.

## Meaning of valid programs

**Unchanged.** Every program now rejected used to fail at build time with
an ICE.

**Checked against existing programs:**
- the whole suite;
- 127 `.cave` files across the repo and the evaluation workspaces, none
  of which gets E0510.

## Alternatives

**A non-consuming `match` through a reference.** For example, binders
that borrow the payload, as Rust's default binding modes do. This would
let a borrowed owning enum be inspected, which the evaluation wanted. It
is a language change, recorded as an owner question, not adopted here.
Until then, the reference states the rule and the workaround.

## Tests

`move_out_through_reference_is_e0510` covers:
- `let y = *r`;
- `take(*r)`;
- `match *c` through `&` and `&mut`;
- the E0700 notes for owning and copyable enums;
- the copyable `match *c` running.
