# ADR 0022 — Move-only enum payloads (M5)

- Status: Accepted
- Date: 2026-11-24
- Builds on: ADR 0011 (ownership/moves/drop), ADR 0013 (owning sequences),
  ADR 0018 (tagged unions), ADR 0019 (generics), ADR 0020/0021 (`?`).

## Context

Enums (ADR 0018) restricted payloads to copyable types, so `Option<str>` and
`Option<[i32]>` type-checked but could not actually hold an owning value. This
lifts that restriction: an enum variant may carry a move-only (owning) payload.
It is the first aggregate that owns a resource, and it makes `Option`/`Result`
useful for real data.

## Decision

### Ownership rules

- **Construction moves the payload into the enum.** `Option::Some(s)` where
  `s: str` moves `s`; `s` is thereafter inaccessible (use-after-move is E0500).
  A copyable payload is still copied.
- **A by-value `match` consumes the enum and transfers the active payload to the
  arm binder.** The subject is moved into the match; in the chosen arm the active
  variant's payload fields move to the binders (which then own them). After the
  match the subject is consumed (E0500 on later use). A copyable enum subject is
  copied, preserving existing behavior. A binder's scope is its arm: an owning
  binder that is not moved out is dropped at the end of the arm.
- **Dropping an unmatched enum drops only its active payload.** An owning enum
  bound to a local that goes out of scope (or reaches a return) without being
  matched has its *active* variant's owning fields destroyed — exactly once, on
  every path — by drop elaboration (ADR 0011). `None`/an empty variant drops
  nothing.
- **`?` follows the same move and cleanup rules** as the equivalent by-value
  `match`: it consumes the operand, moves the success payload out to the result,
  and on the early path moves the error payload into the rebuilt `Err` (or builds
  a payload-free `None`). Live owning locals are dropped exactly once on the
  early return.

### Where owning enums may appear

An owning (move-only) enum may be a local, a parameter/argument, a return value,
a `match`/`?` operand, or **another enum's payload** (nesting, e.g.
`Option<Result<str, i32>>`). To keep drop handling confined to enums and
sequences, an owning enum may **not** be a struct field, an array element, or a
sequence element — the same rule that already keeps `[T]`/`str` out of those
aggregates (E0506/E0507). A **reference** is never a valid enum payload or enum
type argument (it could outlive the enum): E0407.

### Implementation

- **Type properties become enum-aware.** `Ty::Enum` carries only a name, so
  copyability and drop-need depend on the variants' payloads, which live in the
  `EnumTable`. New `EnumTable::{is_copyable, is_move_only, needs_drop}` recurse
  through the table (cycle-guarded) and are used wherever a type might be an enum
  (the checker's move/copy choice, drop elaboration, the IR verifier's `Move`
  check, and `cave analyze`).
- **Monomorphization is unchanged** (ADR 0019): an owning payload is just a
  move-only `Ty` after substitution; enum type arguments may now be owning (only
  references are rejected).
- **Lowering reuses the existing `Move`/`Drop`/`EnumField` IR.** A `match`/`?` on
  a move-only enum reads the whole enum out of its slot with `Move` (consuming
  it, so drop elaboration does not also drop the slot) and projects the payload
  with `EnumField`; a copyable enum is read with `Load` (copied), exactly as
  before. No new IR instruction is added.
- **The C backend emits a per-enum destructor** `cave_drop_<enum>` that switches
  on the tag and drops the active variant's owning fields (calling the field's
  own `cave_drop_<…>`); it is emitted only for enums that need drop, in
  dependency order, and invoked by the `Drop` instruction. The interpreter is
  unchanged (it models logical contents; `Move` empties the source slot and
  `Drop` is a no-op, so observable behavior matches).

## Consequences

`Option<str>`, `Result<str, i32>`, `Option<[i32]>` and similar now carry real
owning data, dropped deterministically. Owning enums inside structs/arrays, and
move-only generic *function* type arguments, remain future slices. Error
conversion and an automatic prelude are still deferred (ADR 0020/0021).

## Proof obligations

- Construction moves the payload (use-after-move is rejected); a by-value
  `match`/`?` consumes the enum (later use rejected) and transfers the payload to
  the binder/result.
- An unmatched owning enum drops its active payload exactly once on every path;
  conditional ownership is still E0505.
- Interpreter and C backend agree on observable behavior for construction,
  `match`, drop, and `?` with owning payloads; the C backend is leak- and
  double-free-clean under ASan/UBSan/LeakSanitizer.
