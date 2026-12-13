# ADR 0013 — Dynamic owning sequence `[T]` (specification)

- Status: Accepted (spec); implemented incrementally in M3.2
- Date: 2026-11-24

Placement-agnostic per ADR 0012. This fixes the sequence's semantics
*independently of backing strategy*; heap backing is the first implementation.

## Surface

- **Type `[T]`** — an owning, growable sequence of `T` (distinct from the
  fixed array `[T; N]`). Move-only and needs-drop.
- **M3.2 first-slice restriction**: the element type `T` must be **copyable**
  (e.g. `[i32]`, `[bool]`, `[Point]`). Sequences of move-only elements
  (`[[i32]]`) are a later extension (they need element-wise drop/move).
- Operations are **builtins** (Cave has no methods/generics yet; these are
  compiler-known like `print`), resolved per the sequence's element type:
  - `seq_new() -> [T]` — a new empty sequence (len 0, cap 0). `T` comes from the
    binding annotation / expected type.
  - `push(s: &mut [T], v: T)` — append `v` (moved in); may grow and **relocate**.
  - `len(s: &[T]) -> i32` — the current length.
  - `s[i]` — element access, **bounds-checked against `len`** (read copies the
    element; `s[i] = v` writes it). Index out of range traps (exit 134).
- Moves/drops use the M3.0 machinery (ADR 0011): `let b = a`, `f(a)`, and
  `return a` **move** the sequence; the source becomes uninitialized.

## Length, capacity, growth

- `len` ≤ `cap`. `seq_new` gives `len = cap = 0`, no backing.
- `push` increments `len`; if `len > cap`, the backing **grows**: new capacity
  `cap' = max(1, cap * 2)`, a new backing of `cap'` elements is obtained, the
  existing `len` elements are moved into it, and the old backing is released.
  Growth **may relocate** the backing.
- **Capacity overflow**: if `cap * 2` or the byte size `cap' * sizeof(T)` would
  overflow the platform size type, the program **traps** ("capacity overflow",
  exit 134) rather than wrapping. Defined behavior.

## Initialization, moves, destruction

- A `[T]` binding must be initialized (`seq_new()` or a move). Use before
  initialization is rejected (`E0501`); use after a move is rejected (`E0500`).
- **Destruction** runs **exactly once** when an owned (initialized, not
  moved-from) sequence's scope ends, and on early-return/error paths: first drop
  its live elements in order (a no-op when `T` is drop-free), then release the
  backing. Moved-from and uninitialized sequences are not dropped. **Traps do
  not run destructors.**
- **Conditional ownership restriction (M3.2)**: if a sequence is initialized or
  moved on some paths but not others at a drop point (so a runtime drop flag
  would be needed), the program is **conservatively rejected** (`E0505`). This
  avoids drop-flag elaboration in the first slice; it is removable later.

## Relocation and invalidation (from M3.2, not deferred)

- A growing/relocating operation carries a **`may_invalidate(s)`** effect over
  the sequence's storage. The borrow checker treats it like a write to `s`: no
  `&`/`&mut` into `s` (or any element of `s`) may be live across it (`E0402`/
  `E0401`/`E0504` as applicable).
- In practice `push(&mut s, …)` already takes an exclusive borrow of `s`, so the
  existing overlap rules forbid a live reference into `s` across it; the explicit
  `may_invalidate` effect makes the invalidation first-class, adversarially
  testable, and ready for future operations that relocate without an exclusive
  borrow. It **strengthens**, never replaces, the M2 provenance invariants.
- Distinguished, per ADR 0004/0007: **reference validity** (ends at
  `may_invalidate`), **physical address stability** (not promised across growth),
  **ownership** (unchanged by a read-only borrow), and **handle validity**
  (a separate mechanism; sequences do not use generational handles).

## Allocation failure and alignment (heap baseline)

- **Allocation failure** (the backing allocator returns null) **traps**
  ("allocation failed", exit 134). A fallible/`@no_alloc`-aware API is future
  work (§6.2); for now it is a defined abort, not a recoverable error, and we do
  not claim otherwise.
- **Alignment**: the backing is aligned to at least `alignof(T)`. The heap
  baseline relies on the system allocator's max fundamental alignment, which
  covers scalars and structs of scalars; over-aligned element types are a later
  extension (aligned allocation).

## Backing strategies (placement, axis 3)

The same semantics admit multiple backings; the IR carries a backing annotation
(default heap), chosen by placement, never changing observable behavior:

- **Owned heap (baseline, M3.2)**: backing from the system allocator; `push`
  reallocates; drop frees. Returning/escaping a sequence just transfers the
  `(ptr, len, cap)` triple.
- **Data stack (restricted subset, M3)**: for a **non-escaping, LIFO-scoped**
  sequence, the backing lives in the enclosing data-stack frame; growth appends
  within the frame (or is bounded); reclamation is frame-pop. Escaping such a
  sequence (returning it, storing it beyond the frame) requires heap backing or
  caller-provided storage (M3.4) — otherwise rejected. No per-object runtime
  strategy tag: placement is a compile-time property.

## IR and representation

- A sequence value is a small fixed triple `{ ptr, len, cap }` (the *handle to*
  the backing), copied bitwise on a move; the owned bytes are the backing, not
  the triple. Representation is an implementation detail, not a stable ABI yet.
- New IR operations (names indicative): `SeqNew { dst }`, `SeqPush { seq, value }`
  (carries `may_invalidate(seq)`), `SeqLen { dst, seq }`, element access via the
  existing place machinery with a dynamic bound, and `Drop` doing real work for
  needs-drop sequences. Each carries a backing-strategy annotation.
- The reference interpreter models a sequence as a growable `Vec<Value>`
  (strategy-independent), serving as the differential oracle for every backing.

## Verification plan

Positive and negative source tests; adversarial IR for malformed sequence ops,
`may_invalidate` with a live loan, use-after-move/double-drop/drop-of-uninit on
sequences, conditional ownership (`E0505`); interpreter-vs-C differential for
heap backing; later, heap-vs-data-stack differential for the same programs;
sanitizer runs (ASan/UBSan) over the generated C (use-after-free, bounds, leaks).

## Open obligations

Drop-flag elaboration (to lift `E0505`), move-only element types, over-aligned
elements, a fallible allocation API, and the data-stack escape analysis are
documented future work; none may weaken the invariants above.
