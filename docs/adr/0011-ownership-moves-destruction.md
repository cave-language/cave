# ADR 0011 — Ownership, moves, destruction, and definite initialization (M3.0)

- Status: Accepted
- Date: 2026-11-24

## Context

M3.2 will introduce dynamic owning sequences — Cave's first genuinely owning,
resource-bearing, move-only values. Before implementing them we fix the
ownership model and build the analysis machinery, so the type arrives onto a
verified foundation rather than growing one ad hoc. This ADR defines the model;
M3.0 implements the *analysis and IR operations*, validated by adversarial IR
and unit tests. No surface owning type is added here (that is M3.2); the one
pre-existing move-only type, `&mut T`, exercises the machinery in tests.

This must preserve the five axes (ADR 0004): **ownership classification is
independent of physical location, allocation, and reclamation.** In particular
**move-only does not imply heap allocation**, and a *move* is a semantic
ownership transfer, not necessarily a copy, relocation, or allocation.

## Decision — the model

### Two independent type properties

- **Copyability.** A type is *copyable* (usable after being read) or *move-only*
  (reading it transfers ownership; the source becomes uninitialized).
  - Scalars and `&T` are copyable; `&mut T` is move-only (M2.3).
  - An aggregate is move-only iff any field/element is move-only; copyable
    otherwise.
  - Future owning types (sequences, strings, owned boxes) are move-only.
- **Needs-drop.** A type *needs drop* if it (transitively) owns a resource whose
  release must run on destruction.
  - Scalars, `&T`, and `&mut T` are **drop-free** (dropping a reference does
    nothing — it holds no resource).
  - An aggregate needs drop iff any field needs drop.
  - Future owning types need drop (free backing, close handle, …).

These are **distinct**: `&mut T` is move-only but drop-free; an owning sequence
is both. Classification is a semantic (axis-1) fact and never consults placement
or the chosen allocator. In M3.0 **no type needs drop yet**, so the drop
machinery is specified and verified but emits nothing for current programs.

### Moves

- Reading a move-only value from a place **moves** it: ownership transfers to the
  destination; the source becomes **moved-from** (uninitialized) and may not be
  used until reinitialized. Reading a copyable value **copies** it (both usable).
- A move is an **ownership transfer**. The implementation may copy a small
  representation bitwise (e.g. a pointer), but it does not deep-copy contents,
  relocate the owned object, or allocate. Hidden deep copies to make code
  compile are forbidden (constitution §4.1, §6).
- Moves occur at: binding (`let y = x`), passing an argument by value, and
  returning by value.

### Definite initialization

A forward dataflow tracks each binding's state in `{Uninit, Init}` with a
`moved-from` marker, over the CFG:

- `StorageLive` ⇒ uninitialized.
- A whole-value store ⇒ initialized; a store through a projection requires the
  base to be definitely initialized.
- A move out ⇒ moved-from (uninitialized); a later store reinitializes it.
- Any **use** (read/move/borrow/drop/project) requires the place to be
  **definitely initialized** (initialized on *all* paths). At joins,
  definite-initialization is the intersection; "maybe-initialized" is the union.
- Using an uninitialized or moved-from value is rejected, distinguishing
  "never initialized" from "used after move" in diagnostics.

### Destruction

- A value that **needs drop** is destroyed **exactly once**, when its owner's
  scope ends, **iff** it is still owned there (initialized and not moved-from).
  Destruction order is **reverse of initialization** within a scope.
- A **moved-from** value is **not** dropped at its original scope — the new
  owner drops it. An **uninitialized** value is never dropped. These two rules
  plus definite-init give exactly-once destruction with no double-drop and no
  drop-of-uninitialized.
- **Early returns and error paths** drop every still-owned value in the exited
  scopes, in reverse order.
- **Conditional initialization** (a value owned on some paths only) requires a
  runtime **drop flag** to drop it exactly once; M3.0 specifies this but defers
  the flag machinery until a needs-drop type exists (M3.2), rejecting such
  programs conservatively if they would require it before then is not a concern,
  since no needs-drop type exists yet.
- **Traps/abort do NOT run destructors** (consistent with ADR 0002: a trap exits
  the process immediately). We therefore do **not** claim all resources are
  released on a trap — the OS reclaims memory, but user destructors (e.g.
  flush/close) do not run on the trapping path. Normal and early-return paths do
  run them.
- Logical destruction is distinct from physical reclamation: a value may need a
  destructor even when its backing storage is reclaimed collectively (a region
  reset still runs pending destructors, M4), and reclaiming storage must never
  destroy a value whose ownership was transferred away.

### Partial moves — **conservatively rejected** (the fork)

Moving a single field/element out of an aggregate (a *partial move*), leaving the
rest owned, is **not supported** initially. A move-only aggregate is moved as a
whole; by-value projection of a move-only aggregate (which would partially move
it) is rejected with a clear diagnostic. You may still borrow (`&`/`&mut`) a
field, or move the whole aggregate.

Rationale: partial moves require per-field initialization tracking and drop
elaboration that drops exactly the un-moved fields — a substantial complication
of destruction and join reasoning for little early benefit. The constitution
and the owner direct rejecting them if they complicate init/destruction, which
they do. Whole-value granularity keeps the analysis a simple per-slot lattice.
This restriction is removable later (per-projection init tracking) without
changing the model.

## IR representation

- `Move { dst, place }`: a move-only read; the analysis marks `place` moved-from.
  The verifier requires `place`'s type to be move-only and `dst`'s type to match,
  and (until partial moves exist) requires `place` to be a whole slot.
- `Drop { place }`: destroy the value at `place`; a no-op for drop-free types.
  The analysis requires `place` definitely initialized and not moved-from.
- `Load` remains the **copy** read (copyable types only, enforced by the
  verifier). This keeps move vs. copy explicit in the IR.

Lowering in M3.0 emits neither (no move-only value type appears in source yet);
both are infrastructure validated by adversarial IR. M3.2's owning type emits
`Move` for move-only reads and `Drop` at scope exits.

## Analysis placement (layers)

- **Verifier (layer 2/3)**: `Move`/`Drop`/`Load` type and shape well-formedness
  (copy vs move vs drop applied to the right kind of type; no partial move).
- **Initialization/move checker** (`cave-ir::initck`, a new semantic pass, like
  the borrow checker): the CFG dataflow above; it reports user diagnostics for
  use-after-move / use-of-uninitialized / double-move. It runs after the borrow
  checker and composes with it: a move is, for aliasing purposes, a destructive
  read, so moving a value while it is borrowed is rejected by the borrow checker.

## Diagnostics (new codes)

`E0500` use of a moved value; `E0501` use of a possibly-uninitialized value;
`E0502` cannot copy a move-only value (it must be moved); `E0503` partial move
of an aggregate is not supported; `E0504` cannot move a value while it is
borrowed. Codes are append-only and stable.

## Five-axis and future constraints

- Ownership/needs-drop live on the type and the axis-1 analysis; placement
  (native stack / data stack / region / pool / owned heap) is chosen later and
  cannot change them. The same drop glue runs regardless of where the value
  lived.
- Do **not** fuse "move-only ⇒ heap" (that is the Rust fusion ADR 0004 forbids).
- Drop/move effects are designed to become per-function **summaries** later
  (separate compilation, M8) — the analysis is whole-program now but the facts
  are local.

## Verification

Adversarial IR tests construct `Move`/`Drop` sequences over `&mut`-typed slots
(the existing move-only type) and assert: use-after-move, double-move,
drop-of-uninitialized, and copy (`Load`) of a move-only type are rejected; a
valid move-then-use-of-destination is accepted. Unit/property tests cover the
init-lattice meet at joins and loops. All existing M1/M2 programs are unchanged
(no moves, all bindings initialized), so the full regression suite still passes.

## Honest limitations / unresolved obligations

- No surface owning type yet; end-to-end move/drop behavior is exercised at M3.2.
- Conditional-initialization drop flags are specified but unimplemented (no
  needs-drop type requires them yet).
- Partial moves unsupported (documented, removable later).
- Exactly-once destruction is argued from the init/move lattice, not formally
  proved; it is a candidate for the eventual Lean/Coq core.
