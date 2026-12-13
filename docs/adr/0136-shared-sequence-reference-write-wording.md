# ADR 0136 — A write through a shared sequence reference asks for `&mut [T]`

**Status:** Adopted (2026-12-08).

## Context

Three diagnostics advised making the sequence `var`:
- E0202, "cannot write to an element of an immutable sequence (declare it
  `var`)";
- E0402, "`push` requires a mutable sequence (declare it with `var`)";
- E0402, the same for `pop`.

The independent review of f380788 noted that the advice is wrong when the
sequence is reached through a shared reference, such as a `c: &[T]`
parameter or a `let r = &v` binding. A parameter cannot be declared `var`,
and a `var` reference binding still points at an immutable sequence. The
fix there is a `&mut [T]` reference. E0404, for a struct field written
through `&`, already says this. This predates the session.

## Decision

When the sequence place's root is a dereference of a shared reference
(auto-dereferenced, or written `*r`), the message names that reference's
type and its `&mut` form. The root may be projected, so a field
`p.items` with `p: &S` names `&S`/`&mut S`, module-qualified like other messages (`&prog::S`) (review AL1). For `c: &[i32]`
the messages are:
- E0202: "cannot write to an element through a shared reference `&[i32]`;
  a `&mut [i32]` reference is required";
- E0402: "`push` requires a mutable sequence, but this is reached through
  a shared reference `&[i32]`; a `&mut [i32]` reference is required", and
  the same for `pop`.

Codes and spans are unchanged. Every other case keeps the existing
wording.

## Consequences

- No program changes meaning. Only messages change.
- Test: `shared_sequence_reference_write_says_mut_reference`.
