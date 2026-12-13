# ADR 0126 — A1: borrow and move diagnostics name the reordering fix

**Status:** Adopted (2026-12-08).

## Context

An A1 evaluation (`docs/ai/evaluations.md`, 2026-12, JSON-only borrow
repair on Haiku) gave a fresh agent, with no documentation, a program with
three errors:
- E0402 at `push(v, 30)` while `let r = &v` is live;
- E0402 at `consume(v)` while `r` is live;
- E0500 at `total(&v)` after `consume(v)`.

The agent repaired it in two `check --json` runs, rating every diagnostic
"partly":
- **`explain E0402`** said "A place cannot be assigned while it is
  borrowed", although the errors were about growing and moving.
- **The E0402 note** said to "end the borrow earlier by limiting it to a
  smaller block". The machine interface never shows that block form, and
  the note omitted the fix the agent used: do the operation before the
  borrow exists.
- **E0500** had no note on how to keep using a moved value.

## Decision

1. **`explain E0402`** now reads: "A place cannot be assigned, modified
   (`push`, `pop`, `s[i] = v`), or moved while a borrow of it is live. Also
   used when `push` or `pop` is applied to an immutable `let` sequence
   (declare it with `var`)."
   - That covers every operation `check_write` rejects, and sema's reuse of
     the code (review AD1).
2. **The lexical-borrow note** now ends: "end the borrow earlier by
   limiting it to a smaller block `{ ... }`, or do this operation before
   the borrow is created". A bare block is a valid statement, and a borrow
   bound in it ends at its `}` (checked, then `push` succeeds).
3. **E0500 for a use after a move** adds "passing or binding `v` by value
   moves it; do these uses of `v` before the move, or pass a reference
   (`&v`) where a reference parameter is accepted".
   - When the use is the move itself, it is a later loop iteration (the
     single move site equals the use's span). Then the note says instead:
     "`v` is moved here in an earlier iteration of the loop; create it
     inside the loop, or do not move it there".
   - It is not added to E0501 (maybe uninitialized).
   - **Later additions (2026-12-11, reviews AU to BB):**
     - When every recorded move is a `to_bytes` of the same text, the
       note says `to_bytes` consumes it and suggests
       `let b = std::bytes_from_str(&v)` (ADR 0218) instead of passing a
       reference, which `to_bytes` does not take.
     - Whether a recorded move reaches the use around a loop is part of
       the move-site dataflow, not source positions (review AZ: in
       `push(b, f(b))` the move is inside the use's own expression and
       comes first) nor bare CFG reachability (review BA: a branch between
       a move and a use in the same iteration is not a loop). Each recorded
       site keeps two sets of loop headers: a header is added when the
       state crosses a back edge into it (a retreating edge in reverse
       postorder; Cave's CFGs are structured) and a block holding a move at
       that site's span lies in that natural loop. Which blocks hold a move
       at a span is read from the IR once, not carried in the dataflow
       state: a `match` arm moves at one span from each arm's block, and
       carrying one block per site made the join order-dependent, so the
       fixpoint never ended (review BC). The sets are joined by union ("crossed on
       some path") and intersection ("crossed on every path"). At the use,
       only headers of loops that also contain the use count (review BB: a
       loop before the move, or one the use comes after, is not a loop
       around both). A re-initialisation (`StorageLive`, a whole-slot store)
       clears the site as before. With more than three sites none are
       recorded and the general note stays, even inside a loop.
     - One certain site: "`v` is moved here in an earlier iteration of
       the loop marked `this loop`" when the use is the move itself,
       otherwise "`v` is moved at the marked place in an earlier iteration
       of the loop marked `this loop`", each followed by "create it inside
       that loop, or do not move it there". The label `this loop` sits on
       the first operand of the loop's condition (for `for`, its range or
       sequence) of the innermost loop around both the move and the use
       (review BD: with nested loops only that loop's fix works). When that
       operand is the use or the move itself, or the header has no source
       span, there is no label and the note says "an enclosing loop". When
       the use is in the condition itself, creating the value inside the
       loop does not help; the other half of the note ("do not move it
       there") is the fix (review BE).
     - Any other possible or certain site: "`v` may have been moved at the
       marked place (or one of the marked places), possibly in an earlier
       iteration of a loop; create it inside the loop, or do not move it
       there".
     - The loop notes add the `to_bytes` copy advice when every site is a
       `to_bytes`.
     - With more than three move sites none are recorded, so the
       general note stays.

These are text changes only; no rule changes.

## Verification

Test `borrow_and_move_notes_name_the_reordering_fix` checks:
- both notes on the evaluation's program;
- the `explain --json` text;
- that a bare block ending a borrow runs.
