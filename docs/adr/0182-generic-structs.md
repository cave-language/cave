# ADR 0182 — Generic structs, and references through generic functions

**Status:** Adopted (2026-12-10), for owner review. A language change made
on the night of 2026-12-10 at the owner's request to bridge the gap to the
beta; one revertible commit. It accepts only programs that were rejected;
no valid program changes meaning.

## Context

ADR 0019 deferred generic structs. Without them a library can offer a
container only for one element type: `std::ByteMap` is `bytes` to `i64`
because nothing else could be written. Journey 5's models hand-wrote
parallel sequences instead. Building this slice exposed a second gap: a
generic function could not take a reference parameter. `f(&x)` was E0409
plus E0705, and a `&mut` could not be passed at all, so no generic
function could update a generic container.

## Decision

**Generic structs.**
- `struct Name<T, ...> { fields }` declares a template; `Name<args>` in a
  type is an instance. Instances are built on demand, exactly as generic
  enum instances are (ADR 0019): the template's fields are resolved under
  the substitution, and the instance enters the struct table as an
  ordinary struct named `module::Name__G...`. The IR and both backends are
  unchanged.
- **A literal** `Name { ... }` takes its type arguments from the expected
  type when that is an instance of `Name`. Otherwise it infers them from
  the field values, with the same matching as variant construction. The
  inference check is a trial: its diagnostics are discarded, because the
  literal is then checked against the instance with each field's type
  expected (so `seq_new()` resolves). A conflict between fields (E0706) is
  kept. An unbound parameter is E0705.
- **Type arguments** may be owning (`Stack<str>`); a reference is E0407,
  as for enums, and an array of owning elements is E0506.
- **A struct that contains itself** is E0313, checked when each instance
  is built: by value, or through a sequence, which is not supported yet
  (see the recursion fix in the previous commit). Instantiation at
  ever-deeper types stops at depth 32 with E0707.
- `--inspect` and `--export` list a generic struct's `type_params`. The
  manifest adds the key only for a generic struct, so existing manifests
  are unchanged.

**References through generic functions.**
- **Inference** checks each argument in borrow position, as the final
  check already did. So `fn get<T>(a: &T)` is inferred from `get(&x)`.
- **Implicit reborrow** (ADR 0180) also applies where a generic function's
  parameter is written as a reference type (`&mut T`, `&T`, `&mut S`). A
  bare `&mut` binding passed to a bare `T` is still E0405, because a type
  parameter cannot stand for a reference. The note now says to declare the
  parameter `&mut T`.
- A generic function may therefore take `&mut T`. Its instance is an
  ordinary concrete function, and the call is borrow-checked like any
  call (`g(&mut x, &x)` is E0401).

## Safety argument

Monomorphization runs before the IR, so every instance is checked by the
same borrow, init and drop passes as hand-written code. Nothing in the IR
or backends knows about generics. A type argument can never be a
reference, so a struct instance can never hold one. The by-value
recursion check keeps every instance finite-size.

## Alternatives

- **Explicit type arguments on the literal (`Pair::<i32> { }`):** the
  parser cannot tell `<` from a comparison there; an annotation on the
  binding does the same job.
- **Keep generics read-only (no `&mut T`):** generic containers would then
  need move-in/move-out updates.

## Tests

- `generic_structs_are_instantiated_per_type`:
  - a program printing nine values, run directly and under ASan/UBSan on
    both placements;
  - generic `&Option<T>` inference;
  - a generic struct from another module, with `--inspect` and `--export`;
  - 10 error cases, each reported once or twice: E0705, two E0707s
    (missing and extra arguments), E0706, two E0313s, depth E0707, an
    undefined field value, a mismatch, and an unknown field.
- `generic_functions_take_references`: `&mut T` and `&T` parameters,
  implicit reborrow, an owning value replaced through `&mut T` under ASan,
  and aliasing E0401.
- `forwarding_mut_reference_note_says_reborrow`: the updated note, and a
  generic `&mut S` parameter now accepted.

## Amendment (review, 2026-12-11)

An independent review found these problems; each is fixed with a test.

- **Critical: a type parameter could be inferred as a reference.** With
  arguments checked in borrow position, `id<T>(x: T) -> T` given
  `&s[0]` returned the borrow past the call, unseen by the borrow checker.
  After growth that was a heap use-after-free under ASan. A reference
  that would bind a bare type parameter is now E0407 at that argument.
  This includes a reference binding (`let r = &x; id(r)`), which was
  accepted before this ADR against the rule that a reference is never a
  type argument; lexical scoping kept that older form from escaping.
  Test: `a_type_parameter_is_never_inferred_as_a_reference`.
- **High: the inference trial could hide the only error.** An instance's
  E0313 or depth-limit error is reported once, when the instance is built.
  Built during the discarded trial, it was lost, and an invalid literal
  passed `check`, then crashed the compiler. The trial's findings are now
  kept, except the two that arise only from the missing expected type
  (E0508 `seq_new()`, E0705). Repeats are removed, and a field whose type
  names no parameter is not trial-checked.
- **Polymorphic recursion in generic enums** (`enum Grow<T> {
  More(Grow<[T]>) }`) overflowed the compiler's stack. That predates this
  ADR (review of 1ab8e73). Enums now share the struct depth limit (E0707),
  and the instances being unwound do not each add a follow-on error.
  Test: `runaway_generic_instances_are_one_error`.

Not changed (review info):
- `Pair { a: 3, b: 2 as u8 }` is E0706, because the literal `3` is
  inferred as `i32` in the trial.
- `--export` shows a type parameter and a same-named type alike; E0205
  warns about the shadowing.

