# Cave Memory Model

Status: **architectural specification.** M1 implements only the trivial scalar
fragment (no heap, references, or aggregates). This document is normative for
how the memory model is *structured* — it defines the axes that must stay
separate and the obligations each pass owes the others — so that M2+ builds on a
written foundation. Where a rule is not yet implemented it is marked *(planned,
Mn)*.

## 0. The one rule that keeps Cave from being "Rust with other syntax"

Cave factors memory into **five independent axes**. No axis may silently
constrain another. In particular, **the ownership/aliasing checker must never
dictate physical placement**, and the placement/allocation planner must never
change observable semantics.

| # | Axis | Question it answers | Decided by | May depend on |
|---|------|---------------------|-----------|---------------|
| 1 | **Semantic ownership** | Who is responsible for a value; when is it destroyed; is it moved or copied | Type + ownership analysis | nothing below |
| 2 | **Reference validity & aliasing** | Which references are valid when; shared vs. exclusive access | Reference/borrow analysis | axis 1 |
| 3 | **Physical storage location** | Where the bytes live (native stack frame, data-stack frame, region arena, pool entry, owned heap cell) | Placement planner | axes 1–2 (read-only) |
| 4 | **Allocation strategy** | How storage of a chosen location is obtained (bump, slab, pooled handle, malloc-equivalent) | Allocation planner | axis 3 |
| 5 | **Reclamation strategy** | How/when storage is returned and destructors run (scope exit, frame pop, region reset, pool recycle, owned drop) | Reclamation planner | axes 1, 3, 4 |

**Observable semantics** = program output, exit status, destructor identity and
order, trap/abort behavior, and the validity of every reference the program
actually dereferences. Address *values* and absolute timing are **not**
observable in safe Cave (taking and comparing raw addresses is an `unsafe`
operation). This is precisely what gives axes 3–5 freedom to move.

### Why this differs from a borrow checker that owns placement

A conventional ownership system fixes "owned = heap, borrowed = pointer, local =
stack" at the type level, so the safety rules and the storage decisions are the
same decision. In Cave they are *different passes with a one-way dependency*:
ownership/aliasing (axes 1–2) produce **facts** (this value's last use is here;
this reference may not outlive that scope; these two references never alias
mutably at once); placement/allocation/reclamation (axes 3–5) **consume** those
facts and are free to choose any implementation that respects them. Two
programs that differ only in placement must be observably identical.

The compiler is therefore required to keep the fact-producing passes free of any
storage decision, and to keep storage passes incapable of introducing
aliasing/lifetime changes. The IR (see `docs/adr/0004`) enforces this by
representing axes 1–2 as annotations the later passes may read but not the only
way to lower a program.

## 1. M1 reality (implemented)

Every M1 value is a scalar (`i32`, `i64`, `bool`) with pure value semantics:
freely copied, no references, no aliasing, no allocation, no destructors. Locals
live for their lexical scope. M1 is trivially memory-safe; the machinery below
is introduced only as features make it necessary.

## 2. Axis 1 — Semantic ownership *(core at M2.3)*

- Every value has exactly one **owner** at a time (a binding, a field, a
  temporary, or a function's return slot).
- A value is **copyable** or **move-only**. M1 scalars are copyable. Aggregates
  are copyable iff all fields are copyable *(M2.2/M2.3)*. Types that will own a
  resource (file, socket, heap cell) are move-only.
- Binding, passing, or returning a move-only value **moves** ownership; the
  source is thereafter **uninitialized** until reassigned. Using a moved value
  is rejected *(M2.3)*.
- **Partial moves** of aggregates are tracked per field *(M2.3)*.
- Destruction is deterministic: at the end of the owner's scope, and on error
  propagation, in reverse order of initialization. `abort`/trap need not run
  destructors. Ownership defines *that* and *when* a value is destroyed, not
  *where* its bytes were.

## 3. Axis 2 — Reference validity & aliasing *(baseline implemented at M2.3; see ADR 0007)*

- **Shared** (`&`, read-only) and **exclusive** (`&mut`, read-write) references.
- Aliasing law: at any point a value has either any number of live shared
  references or exactly one live exclusive reference — never both, never two
  exclusive.
- A reference is **valid** only within the storage lifetime of its referent. A
  reference may not **escape** (be returned, stored into a longer-lived place,
  or captured) beyond that lifetime.
- M2.3 begins with **lexical, non-escaping** references and infers their extent;
  interprocedural reference passing uses conservative summaries. There are **no
  mandatory programmer-facing lifetime annotations**; inference proves what it
  can and rejects (with an explanation) what it cannot, rather than demanding
  syntax.
- Aliasing/validity are stated over **value identity and storage lifetime**,
  never over addresses, so they are invariant under axis-3 placement.

## 4. Axis 3 — Physical storage location *(planner lands M4; stubs earlier)*

Candidate locations, from cheapest to most general:

| Location | Typical use | Placement precondition (from axes 1–2) |
|----------|-------------|----------------------------------------|
| Native stack frame | fixed-size, non-escaping locals | value does not escape its frame |
| Data-stack frame | growable temporaries with LIFO lifetime *(M3)* | lifetime nests within an enclosing frame; no live reference across a relocating growth |
| Region arena | phase/request-scoped values *(M4)* | no reference outlives the region reset |
| Object pool entry | recycled entities with generational handles *(M4)* | access via checked handle; no raw reference survives recycle |
| Owned heap cell | escaping / independently-lived values *(M4)* | escapes all cheaper scopes, or lifetime is dynamic |

The planner picks the **cheapest location whose precondition the ownership and
reference facts already satisfy**. It never relaxes a fact to justify a cheaper
location, and never needs a more expensive location to *fix* a safety problem —
if a program is unsafe, axes 1–2 reject it; placement is only ever about cost.
"Fall back to the heap to make a dangling reference work" is explicitly
forbidden.

## 5. Axis 4 — Allocation strategy *(M3/M4)*

Given a location, how storage is obtained: bump-pointer within a data-stack or
region frame; slab/freelist for pools; a system allocator for owned heap. The
IR records an **allocation requirement** (size/alignment known or dynamic,
single or array, failure-visible or infallible) separately from the location, so
one location can host several allocation strategies and benchmarks can compare
them without semantic change.

Allocation **failure** is part of the contract: infallible paths must prove
bounded demand (e.g. native stack with `@stack_limit`); fallible paths surface a
recoverable error. Neither is chosen by the ownership checker.

## 6. Axis 5 — Reclamation strategy *(M3/M4)*

How storage returns and when destructors run: scope-exit for native stack,
frame-pop for data stacks, whole-arena reset for regions (running pending
destructors first, in defined order), recycle for pools, individual drop for
owned heap. Reclamation must preserve destructor **identity and order** defined
by axis 1; a region reset is an *implementation* of running those destructors
together, not a license to skip them for resource-holding values.

No axis may introduce a **tracing GC or implicit reference counting**. Shared
ownership, cycles, weak handles, and pinning require explicit, separately
specified designs; they are not a default reclamation strategy.

## 7. Pass pipeline and the facts exchanged

```
types + ownership (axis 1) ─┐
reference/alias analysis (2)─┤ produce FACTS on the typed IR:
                             │   • move/last-use points, drop points, drop order
                             │   • reference extents, alias classes, escape results
                             ▼
placement planner (axis 3) ── reads facts, annotates each value with a Location
allocation planner (axis 4) ─ reads Location, annotates an AllocStrategy
reclamation planner (axis 5)─ reads all above, inserts cleanup / frame ops
                             ▼
backend lowering ──────────── must honor annotations; identical observable result
```

**Soundness obligation (cross-axis):** a *placement/allocation/reclamation
refinement test* — compiling the same program under different (valid) axis-3–5
choices must yield identical observable behavior. This is the differential test
that proves the axes are truly independent. *(Harness planned M4; the hooks are
designed in from M2.1.)*

## 8. Enumerated safety obligations (checklist, with owning axis)

- No use-after-free / invalid dereference *(axes 1–2)*.
- No double free *(axes 1,5)*.
- No out-of-bounds access — checked indexing until proven redundant *(M2.2)*.
- No uninitialized read — definite-initialization *(M2.2/M2.3)*.
- No reference escaping its referent's storage lifetime *(axis 2)*.
- No conflicting mutable aliases; no mutation through a value while it is
  immutably borrowed *(axis 2)*.
- Moved-out values are unreadable until reinitialized, including at control-flow
  joins *(axis 1)*.
- Growable buffers forbid live references across a relocating operation unless a
  stable representation is used *(M3)*.
- Region teardown runs destructors in defined order; resources are never merely
  abandoned *(axes 1,5)*.
- `unsafe` boundaries are explicit; raw pointers never pose as safe references
  without validation *(all axes)*.

## 9. Unresolved proof obligations (honest list)

- Soundness of lexical reference inference without annotations in the presence
  of interprocedural passing (summaries not yet designed).
- Exact formal statement of "observable semantics" to make the §7 refinement
  theorem checkable (candidate for Lean/Coq formalization after M2).
- Interaction of partial moves with aggregate destructor order.
- Whether data-stack LIFO nesting (M3) can always be *inferred* or sometimes
  needs a programmer-visible frame construct.
- Representation of a "stable handle" that survives data-stack growth / pool
  recycle without exposing addresses.
- Definite-initialization across loops with conditional initialization.

These are tracked and must not be assumed solved by passing tests.
