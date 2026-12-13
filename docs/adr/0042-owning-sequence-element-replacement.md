# ADR 0042 — Replacing an owning sequence element (`s[i] = v`)

Status: adopted. Builds on ADR 0039 (owning sequence elements), ADR 0011
(ownership, moves, destruction — the drop-and-replace rule for owning
assignment), and ADR 0013 (dynamic sequences). Scope: **in-place replacement of
one element by index**, `s[i] = v`. Reading an element out by value (indexed
move, `let x = s[i]`), partial field moves, and `[File]` elements stay deferred.

## Context

ADR 0039 allowed owning sequence elements but deferred `s[i] = v` on them
(`E0315`): a plain overwrite would leak the old owning element (its resource is
never dropped). Unlike an indexed *move out*, replacement **leaves every slot
initialized** — there is no hole for the sequence to account for — so it maps
directly onto Cave's existing owning-assignment rule (ADR 0011): drop the old
value, move the new one in. That makes it the next removal-adjacent operation to
support after `pop`.

## Decision

`s[i] = v` on a sequence whose element type is owning now **drops the old
element and moves `v` in**:

- **Evaluation order: index, then RHS, then bounds check, then drop-and-store.**
  The index and the RHS are each evaluated **once**, and the **RHS (with any side
  effect it performs) is evaluated before the index is bounds-checked** — so a
  `s[i] = rhs()` whose `rhs()` does I/O or mutates other state runs that effect
  even when `i` is out of bounds, then traps. This is deliberately the **same
  order as copyable indexed assignment** (`xs[i] = rhs()`) and as an
  out-of-bounds *read*, so the two kinds of element behave identically and the
  rule is one a caller can reason about without knowing whether the element owns
  resources. After a successful bounds check, the old `s[i]` is dropped and the
  moved `v` stored; the old element is dropped **only once the replacement value
  is ready**, so the RHS never observes a half-updated element.
- **Trap drops nothing.** An out-of-bounds index **traps** (the same trap as any
  sequence index) without dropping any element; the already-evaluated RHS is
  abandoned on the trap (abort, no cleanup).
- **Move.** An owning RHS is moved into the slot; using it afterward is `E0500`.
  A copyable element keeps its existing copy semantics (no drop needed).
- **Borrow.** Replacement mutates the sequence, so it is a **write** for the
  borrow checker: replacing while an element reference (`&s[i]`, which loans the
  whole sequence, ADR 0039) is live is rejected (`E0402`). The compound forms
  (`s[i] += v`) remain unsupported.

Every slot is always initialized before and after, so no new move/initialization
rule is needed — the sequence stays a single fully-initialized owning value, and
its own drop later drops the *current* element at each index exactly once.

## Consequences

No new IR: the existing `SeqSet { seq, index, value }` instruction carries it. The
only change is that the C backend, when the element type needs drop, emits a
`cave_drop_<elem>(&data[i])` between the bounds check and the store; a copyable
element is overwritten as before. The reference interpreter already drops the old
value by overwriting the backing slot. The type checker lifts the `E0315`
rejection and moves the RHS (`as_value`). No new diagnostic codes (reuses
`E0402`, `E0500`, and the index-out-of-bounds trap).

Verified with `[bytes]` and `[Dep]`: repeated replacement of an element (each old
buffer dropped, the new one stored) runs with interpreter/native parity; replacing
a `[Dep]` drops the whole old struct (both inner buffers) exactly once; the
replaced and remaining elements are all cleaned up (ASan + UBSan + LeakSanitizer
clean under **both** placements); an out-of-bounds replacement traps in both the
interpreter and the native backend; reusing the moved RHS is `E0500`; and
replacing while an element is borrowed is `E0402`. The evaluation order is pinned
by a regression with an **observable RHS** (it prints) and an invalid index: the
RHS output appears and the program then traps, identically for a copyable element
and an owning element, in both the interpreter and the native backend — so the
RHS-before-bounds-check order is a guaranteed, backend-independent behavior.

## Deferred

Indexed moves (`let x = s[i]`), partial field moves, compound element assignment,
and `[File]` elements.
