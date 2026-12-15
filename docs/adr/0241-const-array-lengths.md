# ADR 0241: Constants as array lengths

- **Status:** Accepted by the owner 2026-12-14, for the next beta. The
  tooling limit stays explicit: a public signature or type with a named
  length is reported as unsupported wherever the API tools cannot
  describe it faithfully (`--export`, `--inspect`; the context bundle
  shows it as written and lists it as undescribed). Not in 0.1.0-beta.1.
- **Date:** 2026-12-14

## Context

ADR 0234 added top-level constants and listed "a constant as an array
length" as not yet supported. Fixed buffers are where named sizes matter
most: `[u8; 4096]` repeated across a struct, a function's parameter and
its initializer drifts when one copy changes. Without this ADR,
`[u8; N]` is E0100 ("expected an integer length").

## Decision

- In a fixed array type `[T; len]` and in an array repeat `[v; len]`,
  `len` is an integer literal (as before) or the bare name of a constant
  in scope (declared in the module or imported with `use m::N`). The
  type is exactly `[T; value]`: `[u8; N]` with `N = 4` is `[u8; 4]`, and
  the two are the same type everywhere.
- The constant must have an integer type (`i32`, `i64`, `u8`); `bool` or
  `f64` is E0300 "an array length is an integer, but constant `N` has
  type `bool`". Its value must be 1 to 4294967295, like a literal length:
  otherwise E0312 "invalid array length 0 (constant `N`)".
- A name that is not a constant is E0200 "`Q` is not a constant; an
  array length is an integer literal or a constant"; when it names a
  local, the note says an array's length is fixed at compile time and
  names a sequence `[T]` for a run-time length. A local of the same name
  hides the constant (as in expressions and ADR 0238), which is E0300.
- `[u8; m::N]` (any path) is one E0100 "an array length is an integer
  literal or a constant's name, without a path; import a module's
  constant with `use`", underlining the whole path. No note: the parser
  cannot tell a module's constant from an enum's variant.
- A name is read as a length when nothing continues it as an expression
  (`]`, `,`, `;`, `)`, `}` or the end follows) or it starts a path;
  `[1; not true]` and `[1; N + 1]` keep the existing E0100 "expected an
  integer length for the array length", and `[u8; N,]` is about the
  missing `]`.
- A constant with a bad value or type is reported at its first use as a
  length only; later uses add nothing.
- **Tools.** The API manifest (`--export`, `--inspect` of a module) and
  symbol `--inspect` render types from source, where `[u8; LEN]` hides
  the length and may name a private constant. A public item whose type
  uses a named length is therefore listed as `unsupported` (manifest;
  `api-diff` then refuses) and is `unsupported-item` for symbol
  `--inspect`, as ADR 0234 does for public constants. The search index
  reads exported manifests, so it leaves these items out too. The
  workspace graph (`--workspace`, a name list) and the context bundle
  (`--context`, for reading) still show them, with the type as written.
- A constant whose declaration failed (a cycle, a bad value) or that
  repeats another item's name is reported there only; the length adds
  nothing.
- **Implementation.** The parser keeps the name (`TypeExprKind::
  ArrayNamed`, `ArrayRepeat::len_name`); the linker records it by span as
  for any constant use (ADR 0234); the checker reads the constant's value
  and resolves `[T; value]`. Constants are entered before struct types
  are resolved, with values computed on first use, so a struct field can
  use one. IR and backends are unchanged.

## Consequences

- `const BUF: i32 = 4096` then `[u8; BUF]` in a struct, a parameter and
  `[0 as u8; BUF]`.
- A repeated constant (E0201) is recognised by its bare name in every
  module: a missing import of the same name in another module is reported
  only after the repeat is fixed. The program still fails with the E0201.
- Not yet: expressions as lengths (`[u8; N * 2]`; declare `const N2`),
  qualified constants as lengths.
- `docs/spec` is owner territory and is updated with ADR 0234 on
  adoption.

## Alternatives

- **Any constant expression as a length.** Needs the length grammar to
  become an expression and a fold in type resolution; a named constant
  covers the need. Deferred.
- **Allow `m::N`.** Needs the parser to keep paths in types; `use`
  covers it. Deferred.

## Review

An independent review of e598866 found one blocker and five smaller
issues; all are addressed except where noted. Blocker: the manifest and
`api-diff` printed `[u8; LEN]` from source, so changing a private `LEN`
went unnoticed; such items are now unsupported (above). Fixed: a bad
constant gave one error per use; the `use` note for `m::N` was a guess
for enum or local paths, and `a::b::c` was underlined in part; `[u8; N,]`
blamed the name; two doc comments had moved to the wrong functions.
Kept, documented above: repeated constants are keyed by bare name.

A re-review of b3e6ee1 found that marking items unsupported changed two
other consumers: the workspace graph listed unsupported structs and enums
as functions (as it already did for ADR 0234's public constants), and
the context bundle silently dropped the items while reporting itself
complete. Both now render named lengths as written (a strict and a
reading mode of the same collector), and the workspace graph no longer
lists a public constant as a function. The context bundle also left out
ADR 0234's public constants while its documentation says nothing is
dropped silently: it now has an additive `undescribed` list (`{name,
reason}`, the same on every page, counted in the budget), documented in
`docs/ai/INTERFACE.md`.

## Verification

- e2e `const_array_lengths`: `i32`, `i64` and `u8` constants as lengths
  of a local, a struct field, a generic struct's field and a parameter,
  and in repeats, natively, in the interpreter and under sanitizers; an
  imported constant; zero, negative, too large, `bool`, `f64`, unknown
  name, local, hiding local, `m::N`, cyclic constant, failed constant,
  and a constant repeating a function's name, one error each; a bad
  constant used six times, one error; a whole path, a missing `]` and a
  stray `,`; the manifest lists `Buf` and `take` as unsupported,
  `api-diff` refuses, and symbol `--inspect` says `unsupported-item`;
  the workspace graph and context bundle list them as written.
