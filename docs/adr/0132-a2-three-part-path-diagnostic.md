# ADR 0132 — A2: one diagnostic for a three-part path such as `m::Enum::Variant`

**Status:** Adopted (2026-12-08).

## Context

Paths in Cave have at most two parts: `module::item`, or `Enum::Variant`
for an enum in scope. To build a variant of another module's enum, a
program writes `use stats::Kind`, then `Kind::Small`.

The natural guess, `stats::Kind::Small` (or `std::Option::Some(1)`), gave
two errors, neither naming the fix:
- E0601, "`stats::Kind` is not a value (unknown enum `stats`)";
- a parse error at the second `::`.

This came up in review of the module evaluations (AI1).

## Decision

**The parser builds a node.** In an expression, a qualified name followed by
another `::` and an identifier (not a turbofish `::<`) becomes one
`ExprKind::LongPath`:
- it holds all the segments, and the payload `(...)` if present;
- the parser reports nothing for it.

**The linker always reports it, once,** as E0100: "a path has at most two
parts (`module::item` or `Enum::Variant`), found `stats::Kind::Small`".
- **The note is added only when it is certain** (review AJ1). That means
  exactly three parts, where the first resolves to a module whose second is
  an enum, visible here, with the third as a variant: "`stats::Kind` is an
  enum with a variant `Small`: import the enum (`use stats::Kind`), then
  write `Kind::Small`".
- A first draft added this note in the parser, for any three-part path, so
  it guessed: "import the enum (`use E::A`)" for a local enum `E`, and the
  same for a struct, a function, or an unknown module. **No note** is given
  for:
  - a local `E::A::B`;
  - a struct or function in the middle;
  - an unknown module;
  - a misspelled variant;
  - a private enum.
- **The first segment is not recorded as a module reference.** So an
  unknown one adds no error of its own. As a consequence, the note appears
  only when the module is otherwise in use (a `use`, or another `m::`
  reference). `let k = stats::Kind::Small` alone gives just the E0100
  (review AK1; this is conservative, as the rulings require).

**Sema checks the payload**, so `stats::Kind::Big(nope)` also reports E0200
(review AJ2). Then the expression is an error.

**The expression becomes an error,** so there is no E0601 and no parse
cascade, including in a call argument or a struct-literal field (where the
old recovery added E0306 and E0101).

**Not adopted: accepting `m::Enum::Variant`.** That would add a second
spelling for building a variant, against the one-idiom rule. It is a
language-design choice for the owner.

**Valid programs are unaffected.** A three-part path was never valid (the
same two errors on the earlier compiler), and no `.cave` file in the
repository uses one.

## Verification

Test `three_part_path_gets_one_error_and_a_note`:
- `stats::Kind::Small`, `stats::Kind::Big(3)` and `a::b::c::d` each give
  one E0100, with no E0601;
- the note appears for a real `m::Enum::Variant`, and not for a local
  enum, a struct in the middle, or an unknown module;
- a payload error (`Big(nope)`) is also reported;
- with no other reference to the module, there is only the error, with no
  note;
- in a call argument and a struct-literal field, still one error each,
  with none of the earlier E0306/E0101 cascade;
- `use stats::Kind` with `Kind::Big(2)` runs.
