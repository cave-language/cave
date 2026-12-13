# ADR 0008 — Reference provenance invariants and the dereference-safety argument

- Status: Accepted
- Date: 2026-11-24

## Context

ADR 0007's borrow checker does **not** re-check accesses made *through* a
reference (`*r`). Its soundness rests on an invariant: while a loan is live,
the only path to its referent is that single reference, so the creation and
direct-access rules alone maintain the aliasing law. That invariant currently
holds because of several restrictions (no reborrow, no copying `&mut`, no
references-to-references, no escaping references, restricted parameter passing,
no reference-bearing aggregates).

Those restrictions are acceptable for M2, but they must be **explicit and
mechanically checked**, not an implicit, easily-broken assumption. This ADR
pins down the provenance model and the exact invariants any future
reference-flow feature must preserve or replace.

## Decision

### The conceptual reference model

Each reference value conceptually carries:

1. **Origin / provenance** — the loan(s) it may have come from. In M2 this is
   trivial: a reference originates from exactly one `Borrow`, or is an opaque
   **abstract origin** for a `&T`/`&mut T` *parameter* (whose referent is caller
   memory, unknown to the callee).
2. **Referent identity** — the place it points at (a concrete slot-rooted place
   for a local borrow; an abstract referent for a parameter).
3. **Access capability** — shared (read) or exclusive (read/write).
4. **Validity region** — the lexical scope of its carrier slot (its loan's
   region).
5. **Invalidation constraints** — operations that may invalidate it (none in
   M2; a storage-relocation effect is reserved for M3, treated like a direct
   write to the affected place).

### Why full provenance tracking is *not* implemented yet

Because the restrictions make every reference's origin a single, statically
known loan (or an abstract parameter origin), a deref `*r` unambiguously names
its referent, and no second usable path to that referent can exist while the
loan is live. Threading an origin set through a dataflow (Polonius-style) would
add machinery with no behavioral effect under the current restrictions. We
therefore **do not** implement origin dataflow now, and instead **mechanically
verify the restrictions** that make the simple argument valid.

### Mechanically checked invariants (the IR verifier, layer 3)

The verifier now enforces, on every function:

- **No reborrow**: every `Borrow`'s place is slot-rooted (`PlaceRoot::Slot`),
  never deref-rooted. So a loan's referent is always a concrete local place.
- **No reseating**: a non-parameter reference slot is written at most once. So
  a reference binding carries exactly one loan for its whole scope.
- **Storage liveness**: every slot access occurs while the slot is `StorageLive`
  on all reachable paths. So a reference's carrier (and, with the above, its
  referent) is live wherever the reference is used — references cannot survive
  referent destruction via the IR.

These, together with the frontend's type-level rules (no reference return types,
no references in aggregates, no references to references, `&mut` not copyable),
are exactly the preconditions of the dereference-skip soundness argument. They
are now checked, not assumed.

## The contract future features must honor

> **No feature may weaken the dereference-skip assumptions without replacing
> them with a verified mechanism.**

Concretely, any of the following requires first implementing an explicit
origin/loan-provenance analysis (and extending the deref rules to consult it)
before the corresponding restriction is lifted:

| To allow… | …first add |
|-----------|-----------|
| Reborrowing (`&mut *r`) | loan-origin tracking so a reborrow's loan is derived from and nested within the original's region |
| Copying/moving `&mut` as values | move/origin tracking so at most one usable copy is live |
| References in aggregates / returns (escaping) | region inference tying a reference's region to its referent across the escape |
| Reseatable (`var`) references | per-point origin sets (a slot may then carry different loans on different paths) |
| References to references | provenance that composes through indirection |

Until then the verifier rejects IR that violates the invariants, so a partial
or incorrect future implementation fails loudly rather than silently unsound.

## Five-axis note

Provenance, access capability, and validity region are **semantic** facts over
places and scopes. They are independent of physical placement (axis 3): a
reference's referent may later live on the native stack, a data stack, a region,
or the owned heap without changing any of these facts. Handle validity for
generational object pools (M4) is a *distinct* mechanism and must **not** be
modeled as a lexical reference (ADR 0004).

## Verification

`cave-ir::verify` enforces the invariants (layer 3); the `adversarial` test
suite constructs IR that violates them (reborrow, reseated reference slot,
storage use before/after its live range) and confirms rejection. Property tests
check the overlap relation and the dataflow transfer. The restrictions
themselves are exercised by the M2.3 compile-fail tests.
