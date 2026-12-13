# ADR 0149 — Drop the old value on assignment into a field or through a reference

**Status:** Adopted (2026-12-08).

## Context

**The rule that existed.** ADR 0011 says that assigning to an owning slot
(`b = c`) drops the old value first. Drop elaboration (`dropck.rs`)
inserted that `Drop` only for **whole-slot** stores.

**What leaked.** A store into a field (`h.b = nb`, `w.h.b = nb`) or
through a reference (`*r = nb`, `*h = H { … }`, `*o = Option::Some(…)`)
overwrote the old owning value without dropping it.
- LeakSanitizer reported 41 bytes in 10 allocations on the test program.
- For `File`, a descriptor would leak.
- No memory was accessed unsafely. Deterministic reclamation, one of the
  non-negotiable principles, was broken.

Review of dc3735a found it. Assigning a sequence element (`q[0] = r`)
already dropped correctly, because it goes through `SeqSet`.

## Decision

**What changes.** Before a `Store` whose place is not a whole slot (a
field projection, or a `Deref` root) and whose place type needs drop,
drop elaboration inserts `Drop { place }` on the same place. That is
after the right-hand side is evaluated and before the store, the same
order as a whole-slot reassignment.

**Why the old value is always initialized at that point:**
- every binding must be initialized at its declaration;
- moving out a field is rejected (E0503);
- moving out through a reference is rejected (E0510, ADR 0148);
- the init checker requires the base slot of a projected store to be
  initialized;
- a reference always points to an initialized value.

So the drop runs exactly once on the old value, with no runtime flag.

**Placement.** A `Drop` whose place is rooted at a slot marks that slot
as dropped in placement, which stops a carrier slot from being placed in
a frame. That is conservative and only affects the experimental
placements. The test runs under both `heap` and `data-stack-all`.

## Tests

`assignment_into_field_or_through_reference_drops_old_value` runs one
program under ASan and UBSan, with both placements. It assigns:
- through `&mut bytes`;
- a field through `&mut H`;
- a whole struct through `&mut H`;
- an `Option<bytes>` through `&mut`;
- a nested field and a `str` field, repeatedly in a loop.

The output is checked, and LeakSanitizer must be clean.
