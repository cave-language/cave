# ADR 0187 — Loan holders: a slice never outlives its buffer

**Status:** Adopted (2026-12-11). A soundness fix: it rejects only programs
that could read freed memory, plus the conservative cases listed below.

## Context

Review E (2026-12-11) found an old critical bug. A byte slice (ADR 0037)
is a copyable view, and unlike a reference it may live in a `var`. ADR 0007
ends a loan when its *carrier*, the slot the borrow is first stored in,
dies. Lexical nesting keeps that sound for references, which are `let` and
cannot be copied into a longer-lived binding. Slices can:

```cave
var v = b[0:0]
{
    var c: bytes = seq_new()
    push(c, 66)
    v = c[0:1]     // or `let s = c[0:1]` then `v = s`,
}                  // or `keep = O::Some(c[0:1])` with an inferred enum
print(v[0])        // heap use-after-free under ASan
```

The loan's carrier was `v` (or `s`, or no slot at all). When `c` died
nothing checked whether a loan on it was still held.

## Decision

The borrow checker tracks **holders**: which slots may hold a value
containing each loan.

- A borrow (`&`, `&mut`, a slice, an element reference) creates its loan,
  held by its carrier slot. A borrow not stored directly in a slot is held
  by its value until the end of the block, because values are block-local.
- A value whose type can contain a borrow (a reference, a slice, or an
  aggregate or enum that can hold one) carries the loans of its operands
  and of the place it reads. A load from a slot yields the loans the slot
  holds.
- Storing such a value (assignment, `push`, element set) makes the written
  slot a holder. Assigning to a whole slot first ends what it held, so
  `w = c[0:1]; …; w = b[0:1]` before `c` dies is accepted. A write through
  a reference makes the referents of that reference's loans holders, or an
  unknown holder when no referent is known (a parameter).
- A slot's `storage_dead` ends what it holds.
- A loan is live while any slot holds it. The conflict checks of ADR 0007
  are unchanged.
- **New check (E0414):** when a slot's storage ends while a *named*
  binding (or an unknown place behind a reference) still holds a loan on
  it, the buffer does not live long enough. Compiler temporaries, such as a
  `match` subject or a call argument, are never read after their construct
  and are not counted. After reporting, the loan ends, so one error does not
  cascade.

Lowering now ends the `match` subject and tag temporaries at the match's
join. They had no `storage_dead`, so a loan they held never ended.

Holders join by union at CFG merges, and the dataflow runs to a fixpoint
over a finite set of (loan, slot) pairs.

## Consequences

- A slice cannot outlive its buffer by assignment, copy, enum wrapping, or
  push into a sequence of a slice-carrying type.
- Assigning a different value to a slice `var` ends its old loan. This is
  more precise than before: the old loan used to last until the variable's
  scope ended.
- Wrapping a slice in an enum value ends that loan with its block instead of
  at the end of the function. This removes false E0402s in loops.
- Conservative cases: on a path where an arm leaves a `match` early
  (`break`/`return`), its temporaries keep their loans to the end of the
  function (for conflicts only, never E0414). A branch that does not
  reassign keeps the loan on that path.
- Cost: see the amendment.

## Tests

`a_slice_never_outlives_its_buffer`: the direct, copied and
enum-in-a-loop cases are each one E0414. A valid program reassigns before
the buffer dies, and loops with `match` and `break`; for it the C backend,
the interpreter and ASan/UBSan agree. Review E's reproducers (q1, p7, p9)
are E0414.

## Amendment (2026-12-11): review F

Review F requested changes; all fixed:

- **Critical: a call storing through `&mut`.** `set(&mut keep,
  O::Some(c[0:1]))` with `fn set<T>(r: &mut T, x: T)` (also a generic
  `push(*r, x)` and `std::map_put`) left `keep` viewing freed memory: a call
  passed its arguments' loans only to its result. Now the referent of each
  `&mut` argument whose pointee can hold a borrow becomes a holder of what
  the other arguments carry. A `&mut` parameter passed on has an unknown
  referent (`ESCAPED`), so a local's slice stored through it is E0414.
- **False E0414: reading through a reference.** `keep = *r`, a generic
  `get(&v)`, and `for t in toks { last = t }` were rejected: a value read
  through a reference carried the reference's own loan. A read through a
  reference, or a reference passed to a call, now brings the loans its
  referent holds, never the reference itself, which no value can contain.
  E0414 also ignores loans on a reference slot (a reborrow); the value
  carries the loan on the referent.
- **False E0402: `match` with `break`/`continue`/`return` in an arm.** The
  subject and tag temporaries are now in a scope for the arms, so every
  exit ends them, as it ends the arms' own slots. A case that also failed
  before this ADR (`match O::Some(b[0:1])` with `break`) now passes.
- **Check time.** Copies of slices of one buffer held every earlier loan,
  so holder pairs grew as n², and check time grew as n³ (an 800-copy chain
  took 51 s). Holders are now indexed by slot. A loan held by a slot other
  than its carrier is recorded as its *class*, the first loan of the same
  kind on the same place: it is interchangeable for every check. Its carrier
  still holds it exactly. (Review G: an E0414 label on a class loan can
  stand for a later borrow of the same place; it now says so.) Release
  build, review F's programs: chain800 0.19 s at the parent, 0.43 s now;
  perf1200 1.27 s, 2.16 s now.

Test: `loan_holders_follow_calls_and_references`.

## Amendment (2026-12-11): review G

Review G found a **critical** hole that predates this ADR. A generic
instance whose `T` is an enum of slices, such as `O<&[u8]>`, can build a
slice inside its body. It can return that slice (`fn mk<T>(b: &bytes) -> T
{ return O::Some(b[0:1]) }`, or the same with a local buffer) or store it
through a `&mut T` parameter. The caller never sees the borrow, so the
result was heap use-after-free. Two of the four reproducers were accepted
before this ADR. The other two became accepted after the review-F rule that
a reference argument brings only its referent's contents.

**Rule.** A borrow made in a function never leaves it. When a function
returns, it is E0414 if either of these holds a loan created in that
function:

- the returned value;
- a place behind a reference parameter (`ESCAPED`).

The diagnostic names the instance, for example "a borrow of `b` leaves
`m::mk<m::O<&[u8]>>`: the returned value holds it when the function
returns". Non-generic code cannot write a type that would trigger this. A
value parameter carries no loan inside the callee, so moving, copying and
storing a `T` are unaffected. With this rule the review-F caller rule is
sound: the result of a call, and anything stored through its `&mut`
arguments, can carry only loans the caller passed in.

Also fixed:

- **False E0414 on a read through a reborrow.** In `let r2 = &mut *r`
  followed by `x = *r2`, the read now skips the loan on the reference slot.
  The reborrow already carries the loan on the referent.
- **A store through a reborrow.** This is rejected. It was a use-after-free
  before this ADR, and the test now covers it.

**Known cost.** Some programs copy slices of N *distinct* buffers in a
cycle inside a loop. Their holder sets have N² pairs, which cannot be
coalesced, and check time grows as N³. Review G measured, in a release
build:

| N   | Parent    | Now                |
| --- | --------- | ------------------ |
| 100 | 0.012 s   | 0.65 s             |
| 200 | 0.042 s   | 5.6 s              |
| 400 | 0.146 s   | 45 s               |
| 800 | (not run) | timed out at 300 s |

Much reduced by the check-time amendment below, but not removed for every shape (review K).
Realistic parsers are unaffected (review G measured f2–f4, chain800 and
perf1200).

Test: `a_borrow_never_leaves_the_function_that_made_it`.

## Amendment (2026-12-11): review H

Review H found one more **critical** route. A reference derived from a
reference parameter `k` can be:

- a reborrow, `&mut *k`;
- a field reference, `&mut k.x`;
- an element reference, `&mut v[0]`;
- a for-each over `&mut *v`;
- a call given one of the above.

Storing through such a reference made the parameter slot `k` the holder,
because the derived loan is on `k`'s slot. Neither the escape check nor
E0414, which skips reference slots, saw it. h1 and h2 predate this ADR.

Now a write through a reference uses only the loans it carries on
non-reference slots. A local reborrow also carries the loan on the
referent. When no such loan remains, the referent is the caller's
(`ESCAPED`), so the write is E0414 at the return.

Review H found no false positives: generic swap, replace, stack and
`std::Map` of slice-holding values made by the caller are all accepted.

Test: `stores_through_derived_references_of_a_parameter_escape`.

## Amendment (2026-12-11): check time

The review-G cost (N distinct buffers copied in a cycle: O(N³)) had two
causes, both now fixed without changing any result:

- Every block copied the whole set of (holder, loan) pairs. Holders are now
  stored per holder slot in shared (`Rc`) sets. A copy is one pointer per
  slot, a slot's set is copied only when it changes, and joins skip shared
  or contained sets.
- The live-loan set was rebuilt from every pair after each store. A per-loan
  holder count is now kept, and the live set is its keys.

Release build, compared with the previous representation:

| Program | Before | Now |
| --- | --- | --- |
| cyc100 | 0.65 s | 0.02 s |
| cyc200 | 4.1 s | 0.09 s |
| cyc400 | 45 s | 0.40 s |
| cyc800 | timed out at 300 s | 2.6 s |
| chain800 | 0.33 s | 0.26 s |
| perf1200 | 1.28 s | 0.91 s |

perf1200 took 1.27 s before ADR 0187.

`cave check` output is byte-identical to the previous head on all 227
reviewer and probe programs.

**Review K.** Review K found no change in any result: 38,216 scratchpad
programs, 4,000 random programs, `analyze --borrows`, and a 6,000,000-op
model test of `Holders`. It also measured that check time is **still
about cubic** for some loop shapes:

| Shape | N=100 | N=200 | N=400 |
| --- | --- | --- | --- |
| fanrev: `s{i} = s{i+1}` in a loop | 0.11 s | 1.15 s | 14.5 s |
| matchy: N `match`es moving `O::Some(slice)` values in a loop | 0.96 s | 15 s | 167 s |

The cause is the dataflow itself. A loan moves one variable back per trip
around the loop's back edge, so the fixpoint needs about N passes over a
loop body of about N blocks. A worklist solver would skip blocks outside
the loop, but it would not remove those passes. That would need a
different algorithm, such as solving copy chains between slots directly.
This is recorded as a known limit; ordinary programs, with a few dozen
slice variables in a loop, check in milliseconds.

The sharing also has a small cost where nothing can be shared. When
every `if/else` arm in a loop reassigns all N slice variables to
different buffers, every join pays for subset tests, copy-on-write clones
and counts. That shape is about 12–14% slower than before (review K):
- wide200: 1.39 s to 1.58 s;
- w400: 9.2 s to 10.3 s.

The output was identical.
