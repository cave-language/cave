# ADR 0219 — Copyable fields of a sequence element, in place (`s[i].f`)

**Status:** Option 2 chosen by the owner on 2026-12-12 and implemented
on the development branch after `v0.1.0-beta.1` (see "Implementation"
below). For a later release. Reads and plain assignments of copyable fields, with the
evaluation order below (the index, then the right-hand side, then the
bounds check against the current length, then the store). Compound
assignment, nested indexing and borrowing owning fields stay deferred.
Proposed 2026-12-11. This is decision L2 of the beta readiness assessment
(`docs/release/beta-0.1-readiness.md`), which the owner deferred; this
ADR only sets out the design and the evidence for that decision.

## Context

A sequence element cannot be projected in place: `s[i].f`, `s[i].f = v`
and `len(s[i])` are E0315. The note names the fix: borrow the element
first (`let r = &s[i]` then `r.f`, or `let w = &mut s[i]` then
`w.f = v`). ADR 0113 adopted that note; no ADR allows projecting through
`s[i]`.

Every model followed the note, but the error keeps coming back, and in
the latest journey both models restructured their programs to avoid it:

| Journey | Who | E0315 on an element in place (per its report) |
|---|---|---|
| 5 (dsum) | Haiku | 2 (a struct element's field) |
| 10 (rates) | Haiku | 1 (`s[i].f`) |
| 13 (jcsv) | Sonnet | 1 (`len(names[i])`, an owning element) |
| 15 (todo) | Haiku | 2 (`len(argv[i])`, an owning element) |
| 24 (relay) | Sonnet | many (`conns[j].field`); moved to one sequence per field |
| 24 (relay) | Haiku | many (`s[i].field`, `len(&h.outs[j])`); moved to one sequence per field |

The borrow-first pattern also fights helper functions. A helper that needs
the whole sequence (`&mut conns`) cannot be called while `let w = &mut
conns[i]` is live, so code ends up borrowing inside `{ ... }` blocks
between calls. Splitting a struct into parallel sequences avoids the
error but gives up the struct.

## Options

1. **Keep rejecting** (status quo). The note gives the fix; the cost is
   round trips and restructured programs.
2. **Copyable fields in place.** Accept reading `s[i].f` and assigning
   `s[i].f = v` when the projected field (after any further field
   projections, `s[i].a.b`) has a copyable type (integers, `bool`, `f64`,
   `u8`, and structs and fixed arrays made only of those). Owning fields
   (`bytes`, `str`, sequences) stay as today.
3. **Option 2, plus place-only reads of owning parts.** Also accept
   `len(s[i])`, `len(s[i].f)` and passing `&s[i].f` / `&mut s[i].f` as a
   call argument, where nothing is moved out. This covers journeys 13, 15
   and 24's `len` cases, but a borrow of `s[i].f` is a real loan on `s`
   for the call, so it needs the loan rules of ADR 0007/0039 to treat it
   exactly like `&s[i]` followed by a field projection.
4. **General element places** (Rust-style `IndexMut`). Out of scope:
   it needs a design for owning moves out of an element, which ADR 0041
   defers.

**Recommendation:** option 2 first; option 3 as a separate decision once
2 is in use, since it changes what a loan on a sequence can be.

## Semantics of option 2

- **Read** `s[i].f`: evaluate `i`; check `0 <= i < len(s)` (the existing
  bounds check and trap); load the field. It is a use of `s` like
  `s[i]` of a copyable element today: allowed while `s` has shared loans,
  rejected while it has a live exclusive loan. No loan outlives the
  expression.
- **Assign** `s[i].f = e`: evaluation order is `i`, then `e`, then the
  bounds check, then the store, as for `s[i] = e` today (review BF
  observed the index before the right-hand side and the bounds trap
  after it). Checking
  bounds **after** `e` matters: `e` may call a function that changes the
  sequence's length (`s[i].f = g(&mut s)`), and today's rules already
  reject that call while `s` is otherwise borrowed, but the length can
  still change, so the check must see the final length. The store is a
  write to `s`: rejected while `s` has any live loan, as any write to `s`.
- **Compound assignment stays out.** `s[i] += e` on a whole element is
  E0303 today ("use `s[i] = s[i] <op> v`"). `s[i].f += e` is E0315 today
  (like every `s[i].f`); under this proposal it becomes E0303 with
  field-shaped advice ("use `s[i].f = s[i].f <op> v`"), so the two are
  regular (review BG). Written out,
  `s[i].f = s[i].f + e` reads `s[i].f` (with its own bounds check) while
  evaluating the right-hand side, before `e`'s calls run; if `e` changes
  `s`, that is visible as two separate operations in the source.
- **Fixed arrays inside elements stay out.** `s[i].arr[j]` and `s[i][j]`
  (an element that is itself a fixed array) remain E0315; they add a
  second bounds check whose place in the order would need its own rule.
  A whole copyable fixed-array field can be read or assigned
  (`s[i].arr`, `s[i].arr = a`).
- **No relocation obligation.** Neither form can grow or shrink `s`
  itself (`e` can, before the bounds check), and no reference to the
  element survives the statement, so ADR 0013's relocation and
  invalidation rules see nothing new.
- **Drops.** A copyable field has no destructor; assigning it runs none.
- **Diagnostics.** E0315 stays for owning fields and gains a note
  distinguishing them: "`f` owns a buffer; borrow the element first
  …". Code that already borrows first keeps compiling and meaning the
  same.

## Safety obligations

- The bounds check must not be removed on either path (C backend and IR
  interpreter).
- The IR must express the access as a projection of the sequence slot
  with an index, checked by the existing verifier rules for element
  places; malformed-IR tests for an out-of-range index constant and for a
  field projection of the wrong type.
- The loan checker must treat the read as a shared use and the store as
  an exclusive use of `s` at that point; tests for each against a live
  `&s`, `&mut s`, `&s[j]` and `&mut s[j]`.

## Tests (if adopted)

Accept: read and assign `s[i].f` for integer, `bool`, `f64`, nested
copyable struct fields and whole fixed-array fields, both backends.
Reject: `s[i].f += e` (E0303, as for whole elements, with the
field-shaped advice), `s[i].arr[j]`.
Reject: owning field (E0315 with the new note), assignment while `&s[j]`
is live, read while `&mut s[j]` is live. Trap: out-of-range index,
including after `e` shrinks the sequence.

## Consequences

Valid programs keep their meaning; the change only accepts programs that
are E0315 today. The reference's trap row and the E0315 note change.

## Implementation (2026-12-12, development branch)

- **IR.** `SeqGet` and `SeqSet` carry a field path, `fields: Vec<u32>`,
  from the element inward; empty is the whole element, as before. No new
  instruction: the bounds check, the evaluation order (lowering evaluates
  the index, then the value, then emits the instruction) and the borrow
  checker's classification (a `SeqGet` is a shared use of the sequence, a
  `SeqSet` a write) are unchanged. The C backend appends the member path
  to `data[i]`; a field `SeqSet` runs no destructor. The interpreter
  navigates the same path.
- **Verifier.** Each step must be a field of a struct, the index in range,
  the result or stored value of the field's type, and a non-empty path
  must end at a copyable type (an owning field copied out would be freed
  twice). Adversarial tests in `crates/cave-ir/tests/adversarial.rs`
  cover each case.
- **Checker.** A field chain directly over an index, `base[i].a.b`, is
  resolved once: over a sequence it becomes the field-path access, and
  otherwise (a fixed array) the ordinary place exactly as before. An
  owning field is E0315 with a note naming the element borrow; compound
  assignment is E0303 with `s[i].f = s[i].f <op> v`. Borrowing a field,
  indexing inside an element and `len` of an owning element keep E0315,
  with the message reworded to say that copyable fields work in place.
- **Tests.** `sequence_element_copyable_fields_in_place` (both backends),
  `sequence_element_field_bounds_are_checked_after_the_value` (a read out
  of range, and a value that empties the sequence: both backends trap),
  `sequence_element_field_rejections`, and the updated
  `struct_element_projection_gets_a_note` and
  `sequence_element_projection_message_allows_the_borrow`.
