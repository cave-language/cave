# ADR 0004 — Five-axis memory-model separation

- Status: Accepted
- Date: 2026-11-24

## Context

Cave's thesis is that efficient memory management can be a *compiler*
responsibility. That only holds if the rules that keep programs safe are
decoupled from the decisions about where bytes live and how they are reclaimed.
If the two are the same decision — as in a borrow checker where "owned" means
"heap" and "borrowed" means "pointer" — then Cave is just Rust with different
syntax, and the adaptive-allocation thesis (M3/M4) is impossible: there is
nothing left for a placement pass to decide.

## Decision

The memory model is factored into **five axes** that may only depend *downward*
(see `docs/spec/memory.md` §0):

1. Semantic ownership
2. Reference validity & aliasing
3. Physical storage location
4. Allocation strategy
5. Reclamation strategy

Axes 1–2 are **fact-producing** analyses over the typed IR. Axes 3–5 are
**fact-consuming** planners. The ownership/aliasing checker is forbidden from
making or depending on any storage decision; the storage planners are forbidden
from introducing any aliasing or lifetime change. Two programs differing only in
axis-3–5 choices must be observably identical, where "observable" excludes raw
address values and absolute timing (taking a raw address is `unsafe`).

A placement may never be used to *repair* an unsafe program: unsafe programs are
rejected by axes 1–2; placement is only ever a cost choice among already-safe
options.

## Consequences

- The IR (ADR 0005 / M2.1) must carry ownership/reference facts as **annotations
  that later passes read**, not as the sole lowering of a construct. Storage
  location/allocation/reclamation become separate annotation layers added by
  later passes.
- A cross-axis **refinement test** (same program, different valid placements,
  identical observable behavior) becomes the primary evidence that the axes are
  independent. Its hooks are designed in from M2.1; the harness lands at M4.
- M2.3 implements ownership and references as fact-producers only, deliberately
  making **no** placement decisions, even though it would be easy to "just put
  it on the heap." Doing so is explicitly disallowed.
- Raw-address observability is pushed into `unsafe`, which is what frees axes
  3–5. This constrains the eventual `unsafe`/FFI design.

## Alternatives considered

- **Rust-style fused model** (ownership implies placement): simpler, well-trodden,
  but forecloses adaptive allocation and contradicts the mission. Rejected.
- **Runtime relocation / GC to gain placement freedom**: rejected by mission
  (no mandatory tracing GC or reference counting).

## Verification

Specification-level for now (`docs/spec/memory.md`). Enforced structurally as
M2.1+ land: the ownership/reference passes will not import the placement types,
and placement passes will not mutate ownership/reference facts. The refinement
test harness is the eventual executable check.
