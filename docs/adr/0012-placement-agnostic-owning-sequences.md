# ADR 0012 — Placement-agnostic owning sequences; heap backing as baseline

- Status: Accepted
- Date: 2026-11-24

## Context

M3.2 introduces Cave's first owning value type (a dynamic sequence) and so its
first genuinely move-only, needs-drop value. We must decide where its backing
storage lives — and, more importantly, whether that decision is baked into the
language or kept a separate axis (ADR 0004). The owner selected: **design the
sequence placement-agnostically; implement owned-heap backing first as the
correctness baseline; specify data-stack backing alongside it.**

## Decision

1. **Semantics are placement-agnostic.** The dynamic sequence's ownership,
   moves, destruction, initialization, length, capacity, growth, indexing, and
   invalidation are defined **independently of the backing allocation strategy**
   (ADR 0013). The *same* Cave program must behave identically whether its
   backing is heap- or data-stack-allocated; only cost differs.

2. **Owned-heap backing is the reference implementation** (the correctness
   baseline), **not** Cave's permanent default memory architecture. It is the
   first strategy implemented and the oracle the data-stack strategy is
   differentially checked against.

3. **Data-stack backing is specified alongside** (ADR 0013 §Backing strategies)
   so heap-specific assumptions never become language semantics, and **M3 must
   deliver a working data-stack strategy for a restricted subset** of owning
   sequences (non-escaping, LIFO-scoped) before M3 is considered complete. Data
   stacks are **not** deferred to M4.

4. **No permanent coupling of move-only ownership to heap allocation.** A
   move-only value may be backed by native stack, data stack, region, pool, or
   owned heap; the backing is axis-3/4, chosen by placement.

5. **Static placement, no runtime dispatch.** When the compiler can statically
   determine placement (the common case), it must **not** emit runtime allocator
   dispatch, vtables, hidden indirection, or per-object strategy metadata. A
   sequence's backing strategy is a compile-time property of its type/usage, not
   a runtime tag. (A later explicit allocator-parameter mechanism, if any, is a
   separate design.)

6. **Relocation safety from M3.2.** The `may_invalidate(place)` effect and its
   verification are implemented **immediately** with the first growing
   operation, not deferred to M3.5. M3.5 strengthens and adversarially verifies
   it.

7. **M4 does adaptive *selection* over established strategies** (inference,
   escape-driven placement), not the introduction of the strategies themselves.

## Implementation-ordering update

- **M3.1** specifies the logical data-stack architecture and delivers the
  placement machinery (a `Placement` on the sequence's backing, plus a minimal
  data-stack runtime for the restricted subset). It no longer blocks M3.2's
  owning type, which uses heap backing first.
- **M3.2** implements the placement-agnostic sequence with **heap backing** end
  to end (moves, drop, growth/relocation, `may_invalidate`), plus the data-stack
  backing for the restricted non-escaping subset where the specification and
  M3.1 machinery allow.
- **M3.5** generalizes and adversarially verifies invalidation.
- **M3.6** benchmarks heap-backed vs. data-stack-backed builds of the *same*
  program (differential correctness first, then cost).

## Consequences

- The sequence's IR operations (`SeqNew`/`SeqPush`/`SeqLen`/… — see ADR 0013)
  carry a backing-strategy annotation consumed by the backend, defaulting to
  heap, so adding data-stack backing is a backend + placement change, not a
  semantic one.
- The reference interpreter models the sequence abstractly (a growable vector of
  values), so it is strategy-independent and serves as the differential oracle
  for both backings.
- Keeping placement out of the type's semantics is what lets M4 choose it; this
  is the ADR 0004 discipline applied to the first owning type.

## Verification

ADR 0013 fixes the semantics and invariants. M3.2 proves the heap baseline end
to end; a later commit proves a data-stack-backed build of the same programs
produces identical observable results (the ADR 0004 refinement test, now with a
real second strategy).
