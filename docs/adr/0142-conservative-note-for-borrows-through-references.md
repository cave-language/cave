# ADR 0142 — Borrows through a reference: say the conflict may be conservative

**Status:** Adopted (2026-12-08).

## Context

The borrow checker models a borrow through a reference, such as
`&mut ix.words[0]` with `ix: &mut Ix` or a sequence-element reference
through `*ix`, as a loan on the whole reference slot `ix` (`borrow_abs`).
It drops the projection after the dereference. That is sound, and it is
coarser than for a local `var ix`, where fields are compared one by one.

`overlap_reason` sees two places on the same slot with an empty loan
path, and reports a *definite* overlap. So the diagnostic said "the two
accesses refer to the same storage …, so this conflict is inherent, not a
conservative approximation". That is false for `push(ix.is, 4)` on a
disjoint field. The reviewer found it while checking the inverted-index
evaluation (review of a036c10).

CLAUDE.md §4.2 requires the compiler to tell an invalid program apart
from a conservative analysis limit.

## Decision

- Each `Loan` records `widened`: its place had a `Deref` root *and* a
  non-empty projection.
- A conflict with a widened loan gets, instead of the "inherent" note:
  - "this rejection may be conservative: a borrow made through a reference
    (such as `&mut r.f[i]` with `r: &mut S`) is treated as covering
    everything the reference reaches, so any use of the reference while
    it is live is rejected, even of a different field";
  - "end the borrow sooner, in a smaller block `{ ... }`, or do this
    access before creating the borrow".
- A projection-free reborrow (`&mut *r`) genuinely covers all of `*r`, so
  it keeps the "inherent" note.

The acceptance of programs is unchanged; only a note's wording differs.
Making the analysis field-precise through references is a separate,
larger change: the loan would have to keep the projection relative to the
reference slot, and the dereference-skip safety argument would have to be
re-checked (ADR 0036).

## Amendment (ADR 0144)

Loans through a reference now keep their projection, and writes through
`*r` are checked against them. The "may be conservative" note applies
only when the conflicting access is a direct use of the reference slot,
the load of `r`, against an exclusive loan through `r`.

## Consequences

- No program changes meaning. The diagnostic code is unchanged.
- The note may also appear where the accesses really do overlap, such as
  `len(ix.words)` while `&mut ix.words[0]` is live. "May be" stays true
  there.
- Test: `borrow_through_reference_conflict_is_not_called_inherent`.
