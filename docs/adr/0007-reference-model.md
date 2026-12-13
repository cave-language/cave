# ADR 0007 — References and the M2.3 borrow model

> **Amended by ADR 0144 (2026-12-08):** a write through a reference is checked against the loans on it. The earlier argument, that access through a reference needs no re-check, did not hold for shared loans made through the same reference.

- Status: Accepted
- Date: 2026-11-24

## Context

M2.3 adds references without introducing an artificial move-only value type
(deferred until Cave has genuinely non-copyable, resource-bearing values). The
goal is Rust-grade *safety* — no dangling references, no conflicting mutable
aliases, no mutation through shared references, no mutation of a borrowed place —
achieved by **conservative rejection**, never unsound acceptance, and without
explicit lifetime annotations, reference counting, or runtime reference
tracking. The design must preserve the five-axis separation (ADR 0004):
reference validity is a *semantic* property over places and lexical scope,
independent of physical placement, and placement may never repair an unsafe
program.

## Decision — the reference model

### Surface

- Types `&T` (shared) and `&mut T` (exclusive).
- `&p` / `&mut p` borrow a **place** `p` (a binding, optionally projected:
  `&mut point.x`, `&a[i]`). Borrowing a non-place (`&(a + b)`, `&f()`, a literal)
  is rejected (`E0400`) — this also rejects references to temporaries.
- `*r` dereferences a reference, as an rvalue (`*r`) or, for `&mut`, as an
  assignable place (`*r = v`). Projections through a deref use parentheses:
  `(*r).x`, `(*r)[i]`.

### Lexical, non-escaping lifetimes

A reference is valid only within the lexical scope in which it is created, and
may not escape:

- **Reference return types are rejected** (`E0412`) and **reference-typed struct
  fields / array elements are rejected** (`E0407`). A reference therefore cannot
  escape a function or be smuggled out inside an aggregate.
- A reference binding is `let` only (immutable; no reseating). `var` references
  are rejected for M2.3.
- A borrow may appear only as a `let` initializer (`let r = &p`) or as a call
  argument (`f(&mut p)`) (`E0409`). These are the only positions, which makes
  every loan's region structural.
- A reference to a reference is rejected (`E0411`): loans are only ever on
  non-reference places.

Together these make references **structurally non-dangling**: a `let r = &p`
requires `p` in scope at `r`'s declaration, so `p` outlives `r`; nothing lets a
reference outlive its referent. The borrow checker then enforces aliasing.

### Copying and linearity

- **Shared `&T` references are copyable** (`let s = r`, `f(r)`): multiple shared
  references to the same place are allowed.
- **Exclusive `&mut T` references are not copyable or movable as values**
  (`E0405`): an `&mut` value may only be *created* (`&mut p`) and *dereferenced*
  (`*r`). It is never read as a value, copied, reseated, passed as `r`, returned,
  or stored in an aggregate. The only `&mut` values that exist are fresh borrows
  in a `let` initializer or a call argument. This is the minimal reference
  linearity needed for soundness — no general move-only machinery.

### Loans, regions, and the overlap relation

The checker runs on the **CFG IR**. Each borrow creates a **loan**
`{kind, place, region}`. Lowering materializes every borrow into a reference
*slot* (a real one for `let r = &p`, a synthetic tightly-scoped one for a call
argument), so a loan's region is exactly its carrier slot's storage lifetime
(`StorageLive`..`StorageDead`). Loan liveness is a **forward gen/kill dataflow**
over basic blocks (gen at the borrow, kill at the carrier's `StorageDead`), taken
to a fixpoint so loops, branches, joins, and early returns cannot bypass it.

**Overlap** (projection-sensitive) of two borrowed places:
- Different root bindings ⇒ disjoint.
- Same root: compare projection paths. A prefix relation ⇒ overlap (`p` vs
  `p.x`). Divergence at a field with different indices ⇒ disjoint (`p.x` vs
  `p.y`). Index vs index: two **constant** indices that differ ⇒ disjoint
  (`a[0]` vs `a[1]`); **any dynamic index** ⇒ conservatively overlap (`a[i]` vs
  `a[j]`, `a[i]` vs `a[0]`).

Checks at each point against the live-loan set:
- **Creating** a loan on `q` of kind `k`: reject if a live loan on `p` overlaps
  and (`k` is `mut` or the live loan is `mut`) (`E0401`). Two shared loans never
  conflict.
- **Direct read** of a place `q` (not through a reference): reject if a live
  `mut` loan overlaps (`E0403`).
- **Direct write** to `q`: reject if any live loan overlaps (`E0402`).
- **Access through `*r`** is the sanctioned use of `r`'s loan and is not
  re-checked for conflicts: the invariant maintained by the creation and
  direct-access rules already guarantees no conflicting access exists while a
  loan is live. Writing through a shared `&T` is a type error (`E0404`).

Reference **parameters** create no loans: their referents are caller memory,
disjoint from every callee local and (by the caller's obligation, enforced where
the arguments are borrowed at the call site) from each other. Within the callee
a parameter reference is used only via `*p`, which is sanctioned.

### Five-axis preservation

Loans, overlap, and validity are defined purely over **place identity and
lexical scope** — never over addresses or a storage strategy. The borrow checker
imports nothing from placement. The IR's `Placement` annotation and the eventual
native-stack/data-stack/arena/pool/owned-heap planners consume these facts; they
cannot change them, and cannot be used to make an unsafe program pass.

### Relocatable storage hook (for M3)

A future operation that may relocate storage (growing a data stack / buffer)
will declare a **may-invalidate(place)** effect. The borrow checker treats such
an effect exactly like a direct write to that place: it is rejected while any
conflicting loan is live. The policy is thus *conservative by default* — no
reference may be live across a potential relocation — leaving stable handles,
pinning, and rebasing as separately specified future capabilities. No such
operation exists yet; only the framework is reserved.

### C lowering

`&T`/`&mut T` lower to plain C pointers `T*`. Borrows are `&<lvalue>` of a real
C object (slot/field/element) — never the address of a temporary. No `restrict`
or other aliasing qualifier is emitted, so no aliasing UB is introduced; Cave's
own exclusivity is a frontend/IR guarantee, not a C-level assumption. Pointer
lifetime is sound because references cannot escape their referent's scope.
Indexed derefs are bounds-checked (the `BoundsCheck` from M2.2 is emitted for
deref-index places too).

## Safety responsibilities

- **Frontend (sema):** reference typing; borrow-position, no-escape, no-ref-of-ref,
  `&mut`-non-copy, and mutate-through-`&T` rules; `&mut` requires a mutable place.
- **IR (borrowck + verifier):** loan liveness and the aliasing/overlap checks on
  the CFG; the verifier rejects malformed reference/place operations.
- **Backend:** emits addresses only of real lvalues, no aliasing qualifiers,
  preserves evaluation order and aggregate-copy semantics.

## Proof obligations (not discharged by tests)

1. *Non-dangling*: every live reference's referent is live. (Rests on: init at
   declaration, no reseating, no escape, and loan-region ⊆ referent-scope.)
2. *Aliasing*: at every point, each place has either ≥0 live shared loans or
   exactly one live exclusive loan overlapping it, and no direct write occurs to
   a place with any overlapping live loan.
3. *Overlap soundness*: `disjoint(p, q)` ⇒ `p` and `q` denote non-overlapping
   storage under every placement.
4. *Dataflow soundness*: the gen/kill fixpoint over-approximates the set of live
   loans at every point on every path.

These are candidates for independent (Lean/Coq) formalization once stable; the
checker is deliberately a small relation over places and scopes to make that
feasible.

## Limitations (conservative, documented, with extension paths)

- No reborrowing, no `var`/reseatable references, no reference returns, no
  references in aggregates, no references to references. Each is a sound
  restriction removable later (reborrow needs loan-origin dataflow; escaping
  references need region inference).
- Lexical (scope-to-end), not NLL: a reference held to end of scope keeps its
  loan live even past its last use. Acceptable conservative imprecision; an NLL
  pass can shorten regions later without changing the model.
- Projection sensitivity distinguishes fields and constant indices only; all
  dynamic-index pairs conservatively overlap.

## Rationale for deferring general move-only types

Every current Cave type is legitimately copyable; move-only values are the ones
that *own a resource* (files, sockets, heap cells), which arrive with owned-heap
(M4) and resources (M5+). Introducing a synthetic move-only type now would add
machinery with no real referent. Exclusive-reference linearity gives us the one
genuinely non-copyable value M2.3 needs, scoped precisely to references.

## Verification

Extensive positive/negative tests (see STATUS), IR-verifier rejection of
malformed reference ops, native execution of valid reference programs, and
ASan/UBSan runs on generated C where available. All prior M1/M2 tests preserved.
