# ADR 0016 — Nested-scope reclamation for the data stack (M3.4)

- Status: Accepted
- Date: 2026-11-24
- Builds on: ADR 0014 (data-stack backing), ADR 0011 (ownership/drop),
  ADR 0007/0008 (reference model/provenance), ADR 0004 (five-axis memory).

## Context

ADR 0014's data stack reclaims a function's whole frame only at function exit.
For a long-running function — an SMTP session loop, an async task, a repeated
inference step — temporaries allocated each iteration accumulate until return,
so memory grows without bound (directive §5). We need finer reclamation without
assuming function exit is the only boundary, and without a physical allocation
per lexical scope.

## Decision

### Five distinct lifetimes (kept separate)

The directive's first requirement. These are **not** the same and the design
never conflates them:

1. **Lexical scope** — where a name is visible (a `{ }` block). Marked by
   `StorageLive`/`StorageDead` in the IR.
2. **Semantic ownership lifetime** — from initialization to move-out or drop.
   Tracked by the move/drop checkers (ADR 0011).
3. **Reference validity interval** — a loan's region (ADR 0007), bounded by its
   carrier slot's storage lifetime.
4. **Allocation-frame lifetime** — the logical region a data-stack buffer
   belongs to; here, the function activation.
5. **Physical backing-storage lifetime** — the malloc'd blocks, freed at frame
   teardown.

### Reclamation checkpoints at drop points (not per-scope frames)

There is still **one physical frame per function** (one set of backing blocks,
freed together at function exit) — we do **not** malloc a frame per lexical
scope. Finer reclamation is a **lightweight checkpoint**: when an owned
data-stack buffer is **dropped**, if its buffer sits at the top of the frame's
current block, the bump cursor is reset to the buffer's start, returning that
space to the frame for reuse. If the buffer is not at the top (something still
live was allocated after it), nothing is reclaimed now — it is reclaimed en
masse at frame teardown. This is a cursor move (a few instructions), never a
free.

Reclamation is driven by the **drop point**, which the drop-elaboration pass
(ADR 0011) already places correctly:

- A buffer is reclaimed only at its `Drop`, and only owned values are dropped,
  so a value **moved into an enclosing scope is never reclaimed early** — its
  drop (and reclamation) happens at the enclosing scope's end, against that
  scope's view of the frame. (Requirement: prevent premature reclamation.)
- Drops run in reverse order at scope exit (LIFO), matching the bump stack, so
  consecutive top-of-stack temporaries reclaim in sequence.
- A **loop body**'s temporary is dropped at the end of each iteration, so its
  space is reclaimed and reused every iteration — **bounded** memory.
  (Requirement: loops reclaim without unbounded growth.)

### Soundness

At a value's drop, its slot is dead, so by the borrow model no live reference
into it remains (ADR 0007) — resetting its storage cannot dangle a live view.
The reset only lowers the cursor past the dropped buffer, so **unrelated live
buffers (below it, or in other blocks) are never moved or freed** (requirement:
no unrelated reference invalidated by reclamation). A moved-from slot is not
dropped, so its (transferred) buffer is never reclaimed at the inner scope.

### Conservative heap fallback

When data-stack placement cannot satisfy a required lifetime — the value
escapes its frame, is `&mut`-borrowed across calls, or has a foreign buffer
(ADR 0014 §5) — the value stays on the heap. Reclamation checkpoints change
nothing about that choice; they only affect buffers already proven frame-local.

### No implicit copies / no unnecessary retention

Reclamation copies nothing; it is a cursor reset. Retention is bounded by the
top-of-stack rule plus function-teardown as the backstop.

## Limitation (documented, not hidden)

A temporary that **relocates** (grows past its block run) within a loop iteration
leaves its *abandoned intermediate* buffers below the final one; the drop
reclaims the final buffer (top of stack) but the intermediates persist until
teardown. Fixed-size and in-place-growing temporaries reclaim fully. A
watermark-at-scope-entry checkpoint (resetting to the scope's entry cursor,
reclaiming intermediates too) is a sound future refinement; it needs
scope-granular escape facts and is deferred. The benchmark harness measures the
difference.

## Magma / async compatibility

Reclamation is tied to drop points, which an async lowering already must emit at
suspension and completion boundaries; nothing here assumes synchronous
function-exit as the only reclamation site. A task's frame model can reuse the
same checkpoint mechanism per logical region when async lands (M7).

## Alternatives rejected

- **A physical frame (malloc) per lexical scope**: violates "lightweight
  checkpoints"; most scopes allocate nothing.
- **Runtime LIFO reset at every `StorageDead`** (ignoring ownership): unsound —
  a moved-out buffer's slot also goes dead, and resetting it would reclaim
  storage now owned elsewhere. Reclamation must follow *drops*, not scope exits.
- **Freeing blocks mid-frame**: would invalidate unrelated live buffers in the
  same block; we only move the cursor.
