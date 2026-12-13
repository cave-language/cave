# ADR 0023 — Move-only generic function type arguments (M5)

- Status: Accepted
- Date: 2026-11-24
- Builds on: ADR 0011 (ownership/moves/drop), ADR 0013 (owning sequences),
  ADR 0019 (generics via monomorphization), ADR 0022 (move-only enum payloads).

## Context

Generics (ADR 0019) monomorphize each `(generic, concrete types)` pair into a
concrete enum/function, but restricted a generic **function**'s type arguments
to copyable types (ADR 0018/0019; generic *enum* type arguments were freed to be
owning in ADR 0022). That restriction blocked the most basic ownership-generic
code — `fn identity<T>(value: T) -> T` could not be instantiated at `str` or
`Option<str>` — even though the machinery to handle it already exists.

## Decision

A generic function's type arguments **may be move-only (owning)**, e.g. `str`,
`[i32]`, `bytes`, or an owning enum like `Option<str>`. There is no new
ownership rule: after monomorphization each instance is an ordinary concrete
function, and Cave's existing copy / move / drop rules (ADR 0011/0013/0022)
apply to the substituted type directly.

Consequently, for `identity<T>`:

- **Instantiated at a copyable type** (`i32`): the argument is copied at the call
  site, so the caller retains it.
- **Instantiated at a move-only type** (`str`, `Option<str>`): the by-value
  argument is **moved** into the call (reusing it afterward is E0500), and the
  returned owner is consumed and dropped exactly once by the caller.
- A generic function whose body genuinely requires copying `T` (e.g. uses the
  parameter twice) simply fails to check *at the move-only instantiation*, with
  the ordinary E0500, pointing into the instantiated body. This is the intended
  "apply the existing rules per instance" behavior, not a special case.

Type arguments are still passed and bound exactly as in ADR 0019 — inferred from
the argument types (never from the return/expected type) or given with turbofish
`identity::<Option<str>>(...)`. A **reference** type argument remains rejected
for an enum payload (ADR 0022, E0407); this ADR does not change reference rules.

## Implementation

The only change is in the checker: the copyability gate on a generic function's
turbofish type arguments (`reject_noncopyable_type_arg`, which emitted E0507) is
removed. `resolve_type` already accepts owning types in value position, and the
monomorphization worklist (ADR 0019) already checks and lowers each instance body
under the concrete substitution — so the per-instance body check applies
`as_value` (move vs copy), drop elaboration, and the IR verifier's `Move` rules
to the concrete type with no further work. The IR, C backend, and interpreter are
unchanged.

## Consequences

Ownership-generic functions (identity, selection, container accessors returning
owners) now work at owning types. Owning enums inside structs/arrays, trait/where
bounds, and implicit error conversion remain deferred to later slices. No
diagnostic code is added or renumbered (E0507 stays in the registry for the
sequence-element check).

## Proof obligations

- A copyable type argument is copied (the caller retains its value); a move-only
  type argument is moved (reuse after the call is E0500).
- The returned owner is consumed and dropped exactly once, including when a
  generic owning return is left unmatched.
- Interpreter and C backend agree on observable behavior for `identity<T>` at
  `i32`, `str`, and `Option<str>`; the C backend is leak- and double-free-clean
  under ASan/UBSan/LeakSanitizer under **both** placement strategies.
