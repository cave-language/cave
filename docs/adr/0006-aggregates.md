# ADR 0006 — Aggregates: structs and fixed arrays (M2.2)

- Status: Accepted
- Date: 2026-11-24

## Context

M2.2 adds the first non-scalar data: nominal structs and fixed-size arrays,
with field access, indexing, and mutation, without yet introducing ownership or
references (M2.3).

## Decision

- **Structs are nominal, arrays structural.** `Ty` became a `Clone` enum with
  `Struct(name)` (identified by name) and `Array(Box<Ty>, u32)`. A `StructTable`
  threaded from the checker into the IR and backend holds field definitions.
  Recursive (infinite-size) structs are rejected.
- **Value semantics; all M2.2 aggregates are copyable.** Binding, assignment,
  argument passing, and return all copy. This defers move-only types and
  references to M2.3 while keeping the model sound and simple.
- **No uninitialized reads by construction.** Bindings are always initialized,
  struct literals must set every field exactly once, and array literals are
  complete (element list or evaluate-once repeat). So M2.2 needs no
  definite-initialization analysis yet (that arrives with move-only values).
- **Places.** An lvalue is a binding plus field/index projections, represented
  as `TPlace`/IR `Place`. Reading copies; assigning requires a `var` root.
  Projections apply only to places, not arbitrary rvalues, which keeps the
  place grammar small and is the natural unit for M2.3 ownership/borrowing.
- **Indexing is bounds-checked at runtime** (trap on out-of-range, exit 134),
  emitted as an explicit IR `BoundsCheck` before each indexed access. Constant
  folding of provably-in-range checks is a future optimization.
- **C backend.** Structs lower to C structs; `[T; N]` lowers to a wrapper
  `struct { T data[N]; }` so arrays gain value-copy and by-value call semantics
  that bare C arrays lack. Aggregate type declarations are emitted in
  dependency order.

## Consequences

- `Ty` is no longer `Copy`; call sites clone (cheap). Acceptable for clarity.
- The IR `Place`/`Proj` model and `BoundsCheck` are exactly the hooks M2.3
  ownership/borrow analysis and M4 placement will build on (ADR 0004): a place
  is the unit a borrow refers to and a move consumes.
- Layout follows the C backend and is explicitly **not** a stable ABI yet.
- Struct literals requiring all fields avoids partial-initialization analysis
  now; that analysis is scheduled with move-only values in M2.3.

## Alternatives considered

- **Structural structs:** rejected; nominal typing matches the intended module
  system and avoids accidental type equality.
- **Bare C arrays (no wrapper):** rejected; they are not assignable or
  returnable by value, which would break Cave's value semantics.
- **Compile-time-only bounds checking:** rejected as insufficient; runtime
  checks are the sound default, with static elision as a later optimization.

## Verification

Unit tests across sema/ir/codegen and 11 new end-to-end tests (struct/array
round-trips, copy independence, nested aggregates, bounds trap, and six
compile-fail cases E0313/E0316/E0318/E0320/E0321/E0202). `examples/aggregates.cave`
builds and runs.
