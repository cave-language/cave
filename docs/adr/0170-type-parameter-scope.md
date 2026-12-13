# ADR 0170 — A type parameter wins over a type of the same name

**Status:** Adopted (2026-12-10). The owner chose this rule, and to settle
it before `0.1.0-beta.1`, in the recommendation sent on 2026-12-10
(question L3 in `docs/release/beta-0.1-readiness.md`).

## Context

ADR 0019 introduced generic functions and enums (`fn f<T>`,
`enum E<T>`). It did not say what a type parameter's name means when a
struct or enum of the same name is in scope. The module linker qualified
every bare type name through the module's struct and enum items, so inside

```cave
struct T { v: i32 }
fn first<T>(x: T) -> T {
    return x
}
```

`T` named the struct, and the parameter was ignored. Two consequences:

- `first::<i32>(7)` failed with E0300 "expected `q3::T`".
- `first::<i32>(T { v: 7 })` was **accepted** and printed `7` when its `v`
  field was read. The explicit type argument `i32` had no effect.

The second program is valid on `c4c02dc`, so the rule changes the meaning
of an accepted program. Settling it before the first beta keeps it out of
the ADR 0169 compatibility promise.

## Decision

1. **Inside a generic function or enum, a bare name that matches one of
   its type parameters means that parameter.** This holds in the
   signature, in variant payloads and in the body, including `let`
   annotations, type arguments, casts, struct literals and enum variant
   paths. A struct or enum of that name, local or imported, cannot be
   named by its bare name there:
   - `T { v: 1 }` is E0323 "unknown struct `T`". The module-qualified
     `m::T { v: 1 }` still reaches the struct.
   - `T::V` and `T::V(x)` are E0702: "`T` is a type parameter here, and a
     type parameter has no variants", with a note naming the hidden enum.
     A path has at most two parts, so an enum's variants cannot be reached
     by qualifying it; rename the parameter. (Review of `dac8012`: the
     first version still resolved `T::V` to the enum, contrary to this
     rule.)
   - `m::T::V` stays E0100 (a path has at most two parts), but without
     the ADR 0132 note "import the enum, then write `T::V`", which the
     parameter would turn into E0702 (review of `9d29546`).
2. **Outside the generic item, nothing changes.** The name still means the
   struct or enum.
3. **E0205, a warning:** a type parameter that hides a struct or enum gets
   `warning[E0205]: type parameter `T` hides the struct `m::T``, at the
   parameter, with a note to rename it. It is Cave's first non-fatal
   diagnostic. The program still checks, builds and runs, and `check
   --json` reports it with `"severity":"warning"`; `ok` and `errors` count
   only errors, as `INTERFACE.md` already specified.

The rule matches Rust and Go, where the innermost declaration wins.

### Alternatives

- **The type wins (today's behavior):** the explicit type argument is
  silently ignored, which is the defect this fixes.
- **An error at the shadowing parameter:** simplest to explain, but it
  rejects programs that work under either reading, such as one that only
  ever instantiates `first` with the struct. The warning gives the same
  information without breaking them.

## Migration

A program is affected only if it declares a type parameter named like a
struct or enum in scope. E0205 points at every such declaration. No
tracked `.cave` file in the repository triggers it (all 100 checked).

On `c4c02dc` the parameter was invisible, so a generic item whose
parameter shared a struct's or enum's name could not have that parameter
inferred (E0705); every accepted call gave an explicit type argument,
which was ignored. Checked on both compilers:

**Rejected now, accepted on `c4c02dc`** (each with an explicit type
argument other than the struct or enum, such as `::<i32>`):

- the owner's example, `first::<i32>(T { v: 7 })`: E0300. It compiled
  because the type argument was ignored. Write `first::<T>(...)` or
  `first(...)`;
- a body that uses the struct's field through the parameter,
  `fn get<T>(x: T) -> i32 { return x.v }` called as
  `get::<i32>(T { v: 7 })`: E0300 at the call, E0317 in the body;
- an enum variant path through the hidden name inside the generic item,
  `let e = T::B`: E0702. Rename the parameter;
- a struct literal `T { ... }` inside the generic item: E0323. Write
  `m::T { ... }` or rename the parameter.

**Accepted now, rejected on `c4c02dc`:** an inferred call such as
`first(T { v: 8 })` or `get(T { v: 7 })` was E0705 "cannot infer type
parameter"; it now compiles, and `get` returns the field.

**Unchanged:** `first::<T>(T { v: 7 })`, with the struct as the explicit
type argument, runs on both.

## Safety

Name resolution only. A program that now checks is checked against the
parameter's substitution exactly like any other generic instance; no
borrow, ownership or lowering rule changes.

## Tests

`a_type_parameter_wins_over_a_struct_of_the_same_name` (e2e): the
parameter wins in a function and an enum, the struct is still usable
outside, two warnings and no errors, the migration program fails with
E0300, and a parameter that hides nothing gets no warning.
