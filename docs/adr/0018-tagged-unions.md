# ADR 0018 — Tagged unions (`enum`) and `match` (M5)

- Status: Accepted
- Date: 2026-11-24
- Builds on: ADR 0006 (aggregates), ADR 0017 (modules). Prerequisite for
  generics and the `Option`/`Result` stdlib types.

## Context

Cave needs sum types to express "one of several shapes," and exhaustive
pattern matching to consume them safely. This is the concrete, non-generic
foundation; generics (next) will let `Option<T>`/`Result<T,E>` be written once.

## Decision (first slice)

### Declaration

```cave
enum Shape {
    Unit,            // no payload
    Circle(i32),     // one payload field
    Rect(i32, i32),  // two positional payload fields
}
```

- A variant has **zero or more positional payload fields**, each a type.
- `pub enum` exports the type and all its variants (variant visibility follows
  the enum; no per-variant `pub`).
- **Payload fields must be copyable** in this slice (scalars, structs, arrays,
  other enums) — no references, sequences, or `str` payloads yet, so an enum is
  copyable and needs no drop. Owning payloads arrive with move-only enums later.
- **Type identity includes the defining module** (ADR 0017): `a::Shape` and
  `b::Shape` are distinct.

### Construction

Always qualified by the enum name: `Shape::Circle(5)`, `Shape::Unit`. The enum
name may be local, imported (`use m::Shape`), so a cross-module enum is
constructed as `Shape::Variant` after `use`. (Three-level `m::Shape::V` is not
needed and not supported; import the enum.)

### Matching

```cave
match s {
    Unit => { print(0) }
    Circle(r) => { print(r) }
    Rect(w, h) => { print(w + h) }
}
```

- A **statement** in this slice (arms are blocks; no result value). Match as an
  expression is a later extension.
- **Exhaustive**: every variant must appear **exactly once**; a missing variant
  (`E0701`) or a duplicate/unknown variant (`E0702`/`E0703`) is an error. No
  wildcard `_` arm yet (exhaustiveness is by full enumeration).
- Patterns bind payload fields **positionally** to fresh locals scoped to that
  arm; the binder count must match the variant's arity (`E0704`). A no-payload
  variant takes no binders.
- The subject is read (copied) by the match; it is not consumed/moved in this
  slice (payloads are copyable).

### Representation and lowering

An enum value is a tag plus a payload: in C, `struct { int32_t tag; union {
<per-variant payload struct> } u; }`. The tag is the variant's declaration
index. Construction sets the tag and the active payload. `match` lowers to a
switch on the tag; each arm binds the active payload's fields into locals, then
runs the arm's block. The interpreter mirrors this (a tagged value carrying the
variant index and field values).

The IR gains: `MakeEnum { dst, enum, variant_index, fields }` and a
tag-dispatch terminator (or a tag read + existing branch). The verifier checks
the variant index, arity, and field types; ownership/borrow/placement are
unaffected (copyable enums).

## Sequencing

1. This slice: non-generic `enum`, construction, exhaustive `match` statement,
   cross-module, interpreter + C backend.
2. Next: generics (`enum Option<T> { None, Some(T) }`), then `Option`/`Result`
   as stdlib. Later: match as an expression, wildcard/nested patterns, guards,
   owning (move-only) payloads.

## Deferred

Match-expressions, `_`/nested/or patterns, guards, per-variant visibility,
owning payloads (move-only enums + drop), and generics (separate ADR).

## Alternatives considered

- **Unqualified variant constructors** (`Circle(5)` with the enum inferred):
  convenient but needs type-directed name resolution and risks cross-enum
  variant-name collisions; deferred. Qualified `Enum::Variant` reuses the
  existing `::` parse and is unambiguous.
- **Match as expression first**: more useful but each arm must yield a value and
  unify types; deferred to keep the first slice small.
