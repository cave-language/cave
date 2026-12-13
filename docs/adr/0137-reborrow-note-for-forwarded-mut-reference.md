# ADR 0137 — E0405 names the reborrow where a `&mut` reference is expected

**Status:** Adopted (2026-12-08).

## Context

A function with a `c: &mut bytes` parameter that calls `add(c)`, where
`add` also takes `&mut bytes`, gets E0405: "an exclusive reference
`&mut _` cannot be copied or moved; dereference it with `*`". Following
that literally gives `add(*c)`. That is E0300, "expected `&mut [u8]` …,
found `[u8]`", with a note to write `&mut` before it. Only after a second
attempt does an agent reach `add(&mut *c)`. That is the reborrow (ADR
0036), and it is the actual fix.

This was found while checking a CIDR evaluation's remark that forwarding
a reference parameter is undocumented. Forwarding a shared `&` works
directly.

## Decision

When E0405 is reported where a `&mut` reference type is expected (a
`&mut` parameter, or an annotated `let r2: &mut T = r`), it gets a note:
"to pass it on where a `&mut` reference is expected, reborrow it: write
`&mut *c`; the reborrow ends when the call or binding does".
- For a plain name, the note uses that name. Otherwise it says
  `&mut *r`.
- With no expected `&mut` type, such as an unannotated `let r3 = r`, there
  is no note. The certain fix is unknown there.

In a generic call's argument the reborrow would fail too: a generic
function cannot take `&mut` (ADR 0127), and `&mut *c` written there is
E0409. So the note there says "a generic function cannot take an
exclusive reference `&mut`, even reborrowed; make it a non-generic
function (no type parameters)" (review AM1). The generic case is tracked
by a one-shot flag that the argument check clears on entry, so a
non-generic call nested inside the argument keeps the reborrow note.

Extended (2026-12-08, inverted-index evaluation): where a *shared* `&T`
is expected and the argument is a `&mut T` with the same `T`, the note is
"to pass it where a shared `&` reference is expected, reborrow it shared:
write `&*c`". The E0300 that follows, "expected `&T`, found `&mut T`",
is unchanged.

The message and the code are unchanged.

Extended (2026-12-08, suppression-list evaluation): for a plain name, the
reborrow is also offered as an edit, `&mut *c` or `&*c` replacing `c`.
As with every edit, the CLI keeps it only when the edited program then
checks clean, alone or together with the other edits offered (ADR 0086).
With another error left, it is withheld. In a generic call's argument
there is no edit. Test: `passing_on_a_mut_ref_offers_the_reborrow_edit`.

## Consequences

- No program changes meaning.
- The reference documents forwarding: pass a `&` parameter on as it is,
  and a `&mut` parameter as `&mut *c`.
- Test: `forwarding_mut_reference_note_says_reborrow`.
