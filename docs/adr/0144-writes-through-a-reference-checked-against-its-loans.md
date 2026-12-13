# ADR 0144 — Writes through a reference are checked against loans on it (soundness fix)

**Status:** Adopted (2026-12-08). It amends the borrow checker's safety
argument from ADR 0007 and ADR 0036.

## The defect

Safe Cave accepted a heap use-after-free. The reviewer found it while
probing ADR 0142, and it predates this work (cave71, 12a38de, behaves the
same):

```cave
fn f(r: &mut [i32]) -> i32 {
    let a = &r[0]       // shared loan, made through r
    push(r, 2)          // accepted: may reallocate
    return *a           // reads freed memory
}
```

Built with `-fsanitize=address`, a loop of pushes in place of the single
`push` gives "AddressSanitizer: heap-use-after-free". The same hole let
these through as well:
- a slice of `r`, then `push(r, …)`;
- `&ix.words[0]`, then `push(ix.words, …)`;
- `&r.x`, then `r.x = 5`;
- a slice of `r.buf`, then `r.buf[0] = 7`.

The local equivalents were rejected correctly.

## Cause

A borrow made through a reference (`&(*%v)…`, with `%v = load r`) is a
loan on the reference slot `r`. The checker's documented argument was:
"Access *through* a reference is the sanctioned use of a live loan and is
not re-checked". So `check_write` returned early for a place rooted at a
dereference, and the only check left was the `load` of `r`, which is a
*read*.
- **For an exclusive loan,** a read conflicts, so the argument held.
- **For a shared loan,** a read is allowed, so growth or writes through
  `r` passed.

The argument predates loans rooted at `*r`: reborrows (ADR 0036) and
element references and slices through a reference (ADR 0039, ADR 0037).

## Decision

1. **A loan through a reference keeps its projection,** relative to the
   reference slot. `&(*r).x` is a loan on `r` at `[x]`; `&(*r)[i]` is at
   `[_]`; a reborrow `&mut *r`, or an element reference or slice of `*r`,
   is at `[]`.
   - A load of `r` itself has an empty path. An empty path is a prefix of
     every path, so it still overlaps every loan on `r`: an exclusive loan
     through `r` still blocks every use of `r`.
2. **A write through a reference** (`store`, `seq_push`, `seq_set`,
   `seq_pop`, `may_invalidate` and `move` on a place rooted at
   `Deref(%v)`) is checked against live loans exactly like a direct
   write. It uses the place `%v` resolves to: the reference slot `%v` was
   loaded from, plus the projection.
   - A shared loan now blocks a write to, or growth of, any overlapping
     place through the same reference.
   - Disjoint fields stay usable, as before: with `&r.x` live,
     `r.y = 5` and `push(r.v, 1)` are accepted.
3. **One error per loan per statement.** Where the load of `r` in the
   same statement has already reported a loan (an exclusive loan), the
   write through `*r` does not report it again.
4. **The ADR 0142 "may be conservative" note** applies only to a *direct*
   use of the reference slot, the load of `r`. A borrow or write through
   `*r` is now compared field by field, so it gets the ordinary
   inherent/conservative notes.

**A read through `*r`** needs no extra check for the shapes lowering
emits: it uses a value loaded from `r`, and that load is checked against
exclusive loans. (A check was added for reused loads; see the amendment
below.)

**A load reused after a later exclusive loan:** `%v = load r`, then
`&mut (*%v).x`, then a read of `(*%v).x` through the same `%v`. Lowering
does not emit that shape.
- **Amended (2026-12-09):** a read through `*%v` is now checked against
  exclusive loans on the reference slot `%v` was loaded from, at the read's
  projection, as a write is. A disjoint field (`(*%v).y`) stays readable.
  The check runs on every read through a dereference, not only on reused
  loads. In source programs, the statement's own load of `r` has always
  reported the conflict first, so the read adds nothing: when a diagnostic
  in the same statement already names a loan through `r`, the read or
  write through `*r` reports nothing more.
- Live loans are visited in loan order, so which loan a diagnostic names
  no longer depends on hash order. Before this, `&mut r.x` and `&mut r.y`
  live, then `r.y = 9`, gave two or three errors at random (review of
  45419c3). Test: `two_loans_through_a_reference_give_stable_single_errors`.
- Before this, the borrow checker skipped every read whose place was
  rooted at a dereference, and this was recorded as an open item.

## Safety argument, as amended

A live shared loan `L` on `r` at path `p` can be invalidated only by a
write or growth of a place overlapping `(*r).p`. Such an access is one of:
- **a direct write to `r`:** assigning a new reference to `r`. That
  overlaps `L`, because `[]` is a prefix of `p`, and is rejected;
- **a write through `*r`:** checked under item 2;
- **a write through another reference `q` to the same storage:** this
  requires `q` and `r` to alias. Parameters do not alias each other
  (ADR 0007), and a reborrow of `r` is itself a loan on `r`, checked
  under item 1.

An exclusive loan is protected as before: every use of `r` begins with a
load of `r`.

## Consequences

- **Programs that were accepted and could be unsound are now rejected,**
  with `E0402`. This is the intended change of meaning: the safety
  guarantee is non-negotiable (CLAUDE.md §1).
- **Programs that were accepted soundly are unchanged,** for example
  disjoint fields through a reference.
- **Tests:**
  - `shared_borrow_through_mut_reference_blocks_writes_through_it`: eight
    reproducers, including a loop and a branch;
  - `borrows_through_reference_stay_field_precise`: an accepted program,
    run under ASan/UBSan, and a single error for an exclusive loan;
  - the adversarial IR tests
    `write_through_reused_ref_load_is_checked_against_its_loans` and
    `read_through_reused_ref_load_is_checked_against_its_loans`. The read
    test fails without the 2026-12-09 amendment.
- The soundness tests fail without the change, which was checked by
  reverting `borrowck.rs`.
