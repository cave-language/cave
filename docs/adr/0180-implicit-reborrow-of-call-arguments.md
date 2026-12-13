# ADR 0180 — Implicit reborrow of a `&mut` call argument

**Status:** Adopted (2026-12-10), for owner review. A language change made
on the night of 2026-12-10 at the owner's request to bridge the gap to the
beta; one revertible commit. It only accepts programs that were rejected
(E0405); no valid program changes meaning.

## Context

ADR 0036 made `&mut *r` a reborrow: a loan on the reference slot `r` that
ends with the call or binding, after which `r` is usable again. ADR 0137
added notes and certified edits telling the user to write it. Every
evaluation since has paid for it: in journey 5 both Sonnet and Haiku hit
E0405 on `add(c)` (per their reports), and the reference's own examples
spell `&mut *buf` in every helper that forwards a buffer. The note is
always the same mechanical edit, which is a cost the compiler can take.

## Decision

At a call to a **non-generic** function (including a foreign function and a
module-qualified one), an argument that is a **bare name** whose binding has
type `&mut T`, where the parameter type is `&mut T` or `&T` with the same
`T`, is checked as the reborrow `&mut *name` or `&*name`.

Everything after that is the existing reborrow: the loan, its end at the
call, the conflicts (`f(c, c)` with a `&mut` parameter, or a live borrow of
part of `*c`) and the IR are exactly those of the written form.

Not changed:
- **Generic calls** (ADR 0127: a type parameter cannot be `&mut`): E0405,
  with its existing note.
- **Bindings** `let d: &mut T = c`: E0405, with the note and certified
  edit; a binding's loan lasts to the end of its scope, so making it
  implicit would hide a long borrow.
- **Builtins** (`push`, `len`, ...) already accept `&mut` sequences.
- **Other expressions** (a field, `*r`, a call): only a local can hold a
  reference (no reference-bearing aggregates), so nothing else has type
  `&mut T` at a call.

## Safety argument

The rewrite is purely syntactic and runs before checking, so the safety
argument is ADR 0036's for the written reborrow. No new IR form exists. The
dereference-skip argument (ADR 0007, 0036) is unchanged because the
reborrow is a loan on the reference slot.

## Alternatives

- **Keep E0405 with the certified edit (status quo):** the edit is always
  the same, and agents and users pay a repair round for it.
- **Implicit reborrow everywhere a `&mut` is used by value:** a binding
  would become a scope-long loan that the source does not show.

## Tests

`a_mut_reference_argument_is_reborrowed` (runs, and under ASan/UBSan; a
shared-borrow conflict E0401; `both(c, c)` E0403; a generic call and a
binding still E0405). `forwarding_mut_reference_note_says_reborrow` and
`passing_on_a_mut_ref_offers_the_reborrow_edit` now cover the binding form.
