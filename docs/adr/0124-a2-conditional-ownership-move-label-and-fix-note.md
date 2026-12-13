# ADR 0124 — A2: E0505 points at the move and names the two fixes

**Status:** Adopted (2026-12-08).

## Context

An A2 evaluation (`docs/ai/evaluations.md`, 2026-12, email dedup on Haiku)
had a fresh agent build a lowercased `key`, then `push` it into a
`[bytes]` only when the key was new. On the other path `key` stayed
owned, so E0505 said:

> cannot schedule cleanup of `key`: it is owned on some paths but not
> others …: move or keep it on every path

The agent rated this as only "partly" telling it the fix:
- the error spans the scope end or `return`, not the move;
- "move or keep it on every path" does not say how.

The reference only said "Ownership that is conditional at a scope end is
rejected (`E0505`)". The agent redesigned its function to get around it.

## Decision

1. **A label at the move.** E0505 adds a related label, "`key` is moved
   here, on some paths only", at the slot's whole-value move. It does so
   only when the slot is moved exactly once in the function and stored at
   most once (its initialization). Then that move is the only way it can
   stop being owned.
   - With several moves, the first may run on every path while a later
     one is the conditional move: for example a move, a new value, then a
     conditional move, or a move inside a loop.
   - With a conditional new value, the cause is the store, not the move.
   - So no label is given in either case. A first version labelled the
     first move. Reviews AC1 and AC1b caught it pointing at the wrong line.
2. **A note naming the two fixes.** Both are checked to compile and run:
   - create the value inside the branch that moves it;
   - or move it on the other paths too, for example into a function that
     takes it by value and does nothing with it.
3. **The reference** gives the example and both fixes. It also states that
   an index may be any integer type and shows a `[bytes]` sequence; the
   agent had to guess both.

The ownership rule itself is unchanged.

## Verification

Test `conditional_ownership_points_at_the_move_and_names_fixes`:
- the E0505 label at the `push` argument;
- the fix note;
- both fixes run.
