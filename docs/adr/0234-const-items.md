# ADR 0234: Top-level constants (`const NAME: T = value`)

- **Status:** Accepted by the owner 2026-12-14, for the next beta. The
  tooling limit stays explicit: a public constant is reported as
  unsupported wherever the API tools cannot describe it faithfully
  (`--export`, `--inspect`, the context bundle). Not in 0.1.0-beta.1.
- **Date:** 2026-12-14

## Context

A top-level `const N: i64 = 3` is `E0101` ("expected an item"), and the
language reference lists constants as not implemented, advising a
function that returns the value. Every mainstream language a model has
seen has named constants; models write them for limits, sizes, masks
and protocol codes, and the workaround (`fn max_line() -> i32 { return
4096 }`, called as `max_line()`) reads worse and costs a call in debug
builds.

No valid program changes: `const` is not a keyword, and `const NAME` at
the top level, or `const NAME :` in a function body, was always an
error.

## Decision

- **Grammar.** A top-level item `["pub"] "const" ident ":" type "=" expr`.
  `const` stays an ordinary identifier everywhere else (`let const = 3`
  is still valid); only `const` followed by a name at the top level
  starts a constant.
- **Types.** `i32`, `i64`, `u8`, `bool` or `f64`; anything else is the
  new `E0328`. The type is required (a missing `: T` is one `E0100`).
- **Value.** Checked like a binding's initializer with the declared type
  as the expected type (so literals take that type, and a mismatch is
  `E0300`), with no local variable in scope. It may use literals, other
  constants (bare, imported or `module::NAME`), parentheses, unary `-`,
  `!`, `~`, and the arithmetic, bitwise, shift, comparison and logical
  operators. Calls, casts, indexing, fields and `f64` arithmetic are the
  new `E0326`, reported before the value is type-checked (so a broken
  function it calls adds nothing); a variable is `E0200`, since no local
  is in scope. `f64` constants take a literal, another constant or `-`;
  `f64` comparisons are folded (exact IEEE results).
- **Evaluation.** When the program is checked, with the run-time
  semantics of `docs/spec/semantics.md`: `+ - *` and unary `-` wrap,
  `MIN / -1` is `MIN`, `MIN % -1` is `0`, `>>` is arithmetic for signed
  types, `&&` and `||` short-circuit. A division by zero or a shift
  count outside the type's width, which stop a running program, are
  `E0326`. Every constant is checked once, at its declaration, used or
  not.
- **Cycles.** A constant whose value depends on itself, directly or
  through others, is the new `E0327`, reported once. A cycle through
  constants of two modules is also a module import cycle, already
  `E0604`, so it adds no `E0327`.
- **Use.** In an expression, a constant's name is its value, of its
  declared type (no implicit conversion: an `i64` constant where `i32`
  is expected is `E0300`, as for any `i64` value). A local binding of
  the same name hides it, as it hides a function. A constant is not a
  place: assigning to it or borrowing it (`&N`) is `E0315`, with a note
  to copy it into a binding.
- **Modules.** `pub const` is visible to other modules, as `m::NAME` or
  imported with `use m::NAME`; a private constant used from another
  module is `E0602`, as for a function (and its uses add nothing). A
  constant and a function, extern, struct or enum of the same name in one
  module is `E0201`, as is a repeated constant. `N(...)` is `E0200`
  "`N` is a constant, not a function"; `N.x` and `N[i]` are `E0315`.
- **API tools.** The API manifest does not describe constants yet:
  `analyze --export` lists each `pub const` under `unsupported` (so
  `api-diff`, which needs that list empty, refuses rather than missing a
  change), and `analyze --inspect m::N` answers `unsupported-item`, a new
  reason, instead of `not-found`.
- **In a function body**, `const NAME: T = v` is one `E0100` ("declared
  at the top level") and is read as `let`, so its uses add nothing.
- **Lowering.** Each use is replaced by its literal value in the typed
  tree, so the IR, the verifier, the C backend and the interpreter see
  only literals.

Also, in passing: `m::NOPE`, where `m` is a module with no item `NOPE`,
was "`m::NOPE` is not a value (unknown enum `m`)"; it is now `E0602`
"module `m` has no public item `NOPE`", as for a call.

## Consequences

- Named limits, sizes and codes without a function per value.
- Not yet: constants as array lengths (`[u8; N]`, which needs the
  length in the type to be a constant expression) or as `match`
  patterns; `str` and aggregate constants; constants inside functions;
  `static`. Each is a separate extension.
- Three new codes, `E0326`-`E0328`, with `cave explain` text.
- `E0101`'s message lists `const` among the items.
- `docs/spec/grammar.md` and `docs/spec/semantics.md` are owner
  territory and are updated on adoption with the item rule and the
  evaluation paragraph above.

## Alternatives

- **A constant as a hidden function, called at each use.** No compile-
  time evaluator, but each use costs a call without `--release`, a
  division by zero becomes a run-time trap, and array lengths could
  never use one. Rejected.
- **Untyped constants (`const N = 3`, Go).** Saves the annotation, but
  needs a separate untyped-constant model for literals; Cave's literals
  already take their type from context. Rejected for now.
- **`const` as a keyword.** Would break programs that use `const` as a
  name. Rejected; the contextual form has no ambiguity.
- **Folding `f64` arithmetic.** Rust's and C's IEEE `binary64` agree on
  `+ - * /` with round-to-nearest, but nothing else in the checker
  computes `f64` today, and the gain is small. Deferred.

## Proof obligations

- The folder matches the run-time operators: each integer result is
  computed exactly in `i128` and wrapped to the type, which equals
  two's-complement wrapping; division and remainder follow the `MIN / -1`
  rule; shifts take a count in `0..width`; the e2e test compares folded
  values with the same expressions computed at run time.
- Scope isolation: the value is checked with an empty scope stack, so a
  local at the place of first use can never be captured.
- Termination: evaluation marks a constant as running; a use while it
  runs is `E0327`, so recursion through constants is bounded by their
  number.

## Review

An independent review of 063e99c approved with fixes: a constant beside
a struct or enum of the same name was not `E0201`; the API tools left
out `pub const` silently (`--inspect` said "no public item"); `use
m::PRIV`, a cross-module cycle and a call to a broken generic each gave
a second error; `N.x` was described as an assignment; `N()` named the
linked name; `f64` comparisons were rejected though documented. All are
fixed, with tests. Pre-existing and unchanged: bodies of uninstantiated
generics are not checked; very deep expressions overflow the debug
build's stack at the same depth inside a constant as in a function.

## Verification

- e2e `const_items`: values (wrapping, minimums, shifts, booleans,
  `f64` negation), each constant compared with the same expression
  computed at run time, uses across modules, shadowing, the native
  build, data-stack placement and the interpreter; and each error above
  with exactly its one diagnostic.

## Amendment (2026-12-14): constants in the workspace graph

At adoption the owner ruled that the tooling limit stays explicit, and
asked that `cave analyze --workspace` list public constants. Each parsed
module's `public` object gains an additive `constants` array: the
module's `pub const` names, sorted by name, without private constants
(`[]` when there are none). A module that fails to parse keeps
`public: null`. The schema version stays 1, as for the graph's other
additive fields. `--export` and `--inspect` are unchanged by this
amendment. Test: `workspace_graph_lists_public_constants`.
