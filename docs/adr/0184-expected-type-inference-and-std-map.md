# ADR 0184 — Inference from the expected type, adapting literals, and `std::Map<V>`

**Status:** Adopted (2026-12-11), for owner review. A language change made
on the night of 2026-12-10 at the owner's request to bridge the gap to the
beta; one revertible commit. It accepts only programs that were rejected
(E0705 or E0706); every program that inferred before infers the same
types.

## Context

With generic structs (ADR 0182) a map over any value type can be written
in Cave, but its constructor takes no arguments. ADR 0019 inferred a
function's type parameters from its arguments only, so `std::map_new()`
was always E0705, and every use would need `std::map_new::<str>()`.

A second gap: an integer literal argument bound a bare type parameter to
`i32` even when another argument fixed it. `map_put(&mut m, &k, 1)` with
`m: Map<i64>` was E0706, "`V` is used as both `i64` and `i32`". A literal
operand of `+` already takes the other operand's type.

## Decision

1. **The expected type fills unbound parameters.** After the arguments,
   any type parameter still unbound is matched from the expected type
   against the declared return type, as a payload-free variant already
   takes its instance from the expected type (ADR 0019). Bound parameters
   are never changed: a disagreement is an ordinary mismatch at the call.
   A binding that would be a reference is not taken. With nothing to go on
   it stays E0705, whose hint now also says to annotate the binding.
2. **An integer literal adapts.** An integer literal, possibly negated,
   passed to a parameter written as a bare `T`, or given for a generic
   struct field of type `T`, does not bind `T` while the other arguments,
   fields or the expected type can. If `T` is still unbound afterwards, the
   literal binds it as before (`i32`). The literal is then checked against
   the bound type, so `let u: u8 = id(300)` is E0302. If the others bind
   `T` to a non-integer type, inference is redone in source order as
   before, so `same(5, true)` still reads "`T` is used as both `i32` and
   `bool`" (E0706).

This supersedes ADR 0019/0020's "the result/expected type does not
influence a function's type parameters", for unbound parameters only.
`two(3000000000, x)` with `x: i64` was E0302 and is now valid.
3. **`std::Map<V>`**, written in Cave in `std/std.cave`, holds byte-string
   keys and values of any type `V`, owning ones included:
   - `map_new`, `map_len`, `map_index`, `map_index_str`, `map_contains`,
     `map_put` and `map_put_str`;
   - entries in insertion order, values reached by index;
   - `ByteMap`'s open-addressing index (FNV-1a, grown at three quarters).

   It offers no `get` returning `V`: that would be valid only for copyable
   `V`, and a generic body has no bound to say so.

## Safety argument

Inference only picks which instance is checked. The instance and call are
then checked exactly as with turbofish, so no rule is skipped. `Map<V>` is
ordinary safe Cave: a replaced value is dropped by element assignment, and
the map's sequences drop their elements.

## Alternatives

- **Turbofish everywhere (`std::map_new::<str>()`):** this still works,
  and remains the way to construct a map where nothing is expected.
- **Full unification with the expected type for every parameter:** it
  could change which instance existing code picks. The chosen rule only
  touches parameters that were unbound, which were errors before.

## Tests

- `generic_inference_uses_the_expected_type_and_literals_adapt`:
  - a constructor taking its type from the binding;
  - a literal adapting to `i64`, in either argument position;
  - a generic struct literal mixing a literal and `u8`;
  - turbofish still works;
  - three errors, one each: still ambiguous, out of range, and a mismatch.
- `generics_return_type_drives_inference_of_unbound_parameters` replaces
  `generics_return_type_does_not_drive_inference`.

  It runs directly and under ASan.
- `std_map_holds_any_value_type`:
  - 3000 updates over 1000 keys, with growth;
  - `str` keys and a replaced owning value;
  - sequences changed in place through `&mut m.values[i]`.

  It runs under ASan/UBSan on both placements.
