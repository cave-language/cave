# ADR 0005 — The typed CFG IR (`cave-ir`)

- Status: Accepted
- Date: 2026-11-24

## Context

M2 needs an intermediate representation on which ownership, reference, region,
and placement analyses can run (`CLAUDE.md` pipeline steps 2–7, ADR 0004). The
typed AST is too tree-shaped to express control-flow-sensitive facts
(definite-initialization, move points, reference extents across joins).

## Decision

Introduce `cave-ir`: a typed control-flow graph with a hybrid value model.

- **Functions** are lists of **basic blocks**; each block is a straight-line
  sequence of instructions ending in exactly one **terminator**
  (`Jump`/`Branch`/`Return`/`Unreachable`).
- **Slots** (`SlotId`) are mutable storage locations, one per binding
  (parameters and `let`/`var`), accessed via `Load`/`Store`. Mutable locals map
  to slots with no phi nodes.
- **Values** (`ValueId`) are single-assignment temporaries. By construction a
  value is used only within its defining block; cross-block data flows through
  slots. This keeps the IR SSA-simple yet fully verifiable.
- **Short-circuit `&&`/`||`** are lowered to explicit branches through a bool
  result slot, so evaluation order and short-circuiting are explicit.
- Every instruction and terminator carries a **source `Span`** for precise
  downstream diagnostics.
- **Storage lifetime** is expressed with `StorageLive`/`StorageDead` markers,
  and each slot carries a `Placement` annotation (axis 3). In M2.1 placement is
  `Unresolved` and the backend treats slots as native-stack; this is the first
  concrete instance of ADR 0004's "facts as annotations the backend reads."

A **verifier** checks structural well-formedness, SSA discipline (single
assignment; block-local use-before-... errors), and full type correctness
(including call signatures). A verification failure is a compiler bug, not a
user error. A textual printer backs `cave ir` and `--emit-ir`.

The C backend was **re-pointed at the IR** (`emit_program`), so the IR is the
real pipeline, not a side artifact. The typed AST remains the sema output and
the IR's input.

## Alternatives considered

- **Full SSA with phi nodes:** more standard for optimizers, but phi handling at
  joins complicates both lowering (mutable `var`) and the move analysis that is
  the actual M2 goal. Deferred; the slot model can be promoted to SSA later
  (a mem2reg-style pass) without changing semantics.
- **Keep lowering AST→C directly and bolt analyses onto the AST:** rejected;
  control-flow facts are awkward on a tree and the mission needs a real IR.
- **Carry no spans in IR:** rejected; M2.3 diagnostics must point at source, and
  retrofitting spans across every pass later is disruptive.

## Consequences

- One more crate and a lowering/verify pass on every build; negligible cost,
  large gain in analyzability.
- The block-local-value rule makes the verifier simple and the IR easy to reason
  about, at the cost of extra `Load`/`Store` traffic (irrelevant: the C compiler
  and future SSA promotion erase it).
- Ownership/reference facts (M2.3) and region/placement (M4) attach as further
  annotation layers on this structure, per ADR 0004.

## Verification

`cargo test -p cave-ir` (verifier + lowering + printer). All M1 execution and
compile-fail tests pass unchanged through the IR-based backend, confirming no
behavioral regression.
