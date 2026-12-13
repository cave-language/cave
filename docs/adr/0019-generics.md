# ADR 0019 — Generics via monomorphization (M5)

- Status: Accepted
- Date: 2026-11-24
- Builds on: ADR 0017 (modules), ADR 0018 (tagged unions). Prerequisite for the
  `Option`/`Result` standard-library types.

**Amended (2026-12-10):** ADR 0170 — inside a generic function or enum, a
type parameter wins over a struct or enum of the same name (E0205 warning).

## Context

Cave needs parametric polymorphism so that `Option<T>` and `Result<T, E>` can be
written **once** as ordinary library enums, and so generic functions over them
can be defined. This is the first generics slice. It deliberately excludes trait
bounds, associated types, and where-clauses.

## Decision

### Surface syntax

- **Generic declarations** carry a parameter list in angle brackets:
  - `enum Option<T> { None, Some(T) }`, `enum Result<T, E> { Ok(T), Err(E) }`
  - `fn id<T>(x: T) -> T { return x }`, `fn wrap<T>(x: T) -> Option<T> { ... }`
  - Type parameters are in scope in the declaration's payload/parameter/return
    types. `pub` applies to the whole generic type/function as before.
- **Applied generic types** appear in type position: `Option<i32>`,
  `Result<i32, bool>`, nestable (`Option<Result<i32, bool>>`).
- **Explicit type arguments on a function call** use turbofish:
  `id::<i32>(x)`. Without turbofish the arguments are inferred.
- **Enum construction** stays `Enum::Variant[(args)]`; the type arguments are
  **inferred** — from the payload arguments (`Option::Some(5)` ⇒ `T = i32`) or,
  for a payload-free variant, from the expected type (`let x: Option<i32> =
  Option::None`). Turbofish on construction is deferred.

### Semantics: monomorphization in `cave-sema`

Generics are resolved entirely in the checker and leave **no** generic construct
in the typed AST. The IR, C backend, and interpreter are unchanged: they only
ever see concrete `Ty::Enum`/functions, exactly as for a non-generic program.

- Generic `enum`/`fn` declarations are **templates**, set aside during the
  concrete passes (not placed in the concrete enum table or signature table).
- While checking concrete code (and, transitively, already-instantiated generic
  bodies), each use of a generic type or function **requests an instance**
  identified by `(base qualified name, concrete type arguments)`. Instances are
  de-duplicated. A worklist drives instantiation to a fixpoint.
- A **monomorphized instance** is the template checked/lowered with a
  type-substitution map (`T ⇒ i32`, …) installed, so `resolve_type` turns each
  parameter name into its concrete `Ty`. A generic function instance is thus the
  ordinary checker run over the template body under that substitution; it may
  request further instances (e.g. `wrap<T>` requests `Option<T>`).
- Instance **names** keep the template's module path and append a mangled,
  identifier-safe type-argument suffix (`lib::Option` + `[i32]` ⇒
  `lib::Option__Gi32`), so the existing injective C symbol encoding (ADR 0017,
  `45e67a2`) keeps instances distinct and distinct from user types. A collision
  with a user-declared name of the same spelling is detected at table insertion
  and reported rather than silently merged.

### Type-argument inference

Inference is local and non-unifying beyond structural matching: a declared
template type (which may mention parameters) is matched against a known concrete
type, binding each parameter the first time it is seen and requiring agreement
thereafter.

- Function call without turbofish: match each parameter's declared type against
  the corresponding argument's type.
- Variant construction: match the variant's declared payload types against the
  argument types; if the variant has no payload, take the whole instance from
  the expected type.
- If a parameter cannot be determined (e.g. `Option::None` with no expected
  type), report **E0705 (ambiguous type argument)** naming the parameter and
  suggesting an annotation or turbofish. A conflicting binding (a parameter
  matched to two different types) is **E0706 (conflicting type argument)**.
- Arity of explicit type arguments is checked: wrong count is **E0707**.

### Restrictions (this slice)

- Payloads remain **copyable** (ADR 0018). A type argument substituted into a
  copyable-payload position must itself be copyable; a non-copyable argument
  (`&mut T`, `[T]`, `str`) is rejected with the existing payload/aggregate
  diagnostics, evaluated after substitution.
- No trait/where bounds: a generic body may only perform operations valid for
  *every* type (bind, copy, pass, return, store in/extract from a payload,
  construct/match). Arithmetic or comparison on a bare parameter does not type
  check for its instances and is reported per instance.
- Deferred: turbofish on construction, generic structs, bounds, recursion in
  type arguments that would not terminate (instantiation depth is bounded and a
  runaway is reported, not looped forever).

## Consequences

`Option<T>`/`Result<T, E>` become ordinary library enums; `?`-style propagation
and a standard prelude can follow without further language changes. Because
instantiation is demand-driven, an unused generic is never checked for a
concrete type — acceptable for this slice; a future abstract well-formedness
pass over templates can be added. Monomorphization can duplicate code across
instances; this is the standard space/latency trade and is acceptable now.

## Proof obligations

- Instance naming is injective and cannot alias a distinct template, instance,
  or user type without detection.
- The instantiation worklist terminates (bounded depth; de-duplicated set).
- Substitution preserves the copyable-payload and aggregate restrictions.
- Interpreter and C backend produce identical observable behavior for the same
  monomorphized program (differential test).
