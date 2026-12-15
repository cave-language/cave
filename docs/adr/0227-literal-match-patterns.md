# ADR 0227: Literal patterns in `match` on integers, `u8` and `bool`

- **Status:** Accepted by the owner 2026-12-13, for the next beta
  (integer, byte and `bool` patterns; the subject evaluated once;
  exhaustiveness checking). Not in 0.1.0-beta.1. The pattern rule is in
  `docs/spec/grammar.md`.
- **Date:** 2026-12-13

## Context

`match` takes only an enum. A program that dispatches on a number, a
byte or a flag writes an `if`/`else if` chain, which repeats the subject
and checks nothing about coverage. Models trained on Rust, Swift and
Kotlin write `match n { 0 => ..., _ => ... }` first, and Cave rejected it
with a parse error (`E0100`: expected an identifier for a variant
pattern). The language reference and known limitations list literal
patterns as missing.

No valid program changes: every program this ADR gives a meaning to was
rejected before.

## Decision

- **Grammar.** An arm's pattern may be a literal:
  `Pattern = Variant [ "(" binders ")" ] | "_" | ["-"] (IntLiteral | CharLiteral) | "true" | "false"`.
  A character literal is a `u8` integer literal, as elsewhere, so `-'a'`
  is `-97`. A literal arm binds nothing. The minus sign belongs to the
  literal, so a pattern can name the type's minimum (`-2147483648`), as
  an expression can since ADR 0229.
- **Subjects.** A subject of type `i32`, `i64`, `u8` or `bool` is matched
  against literals. Any other subject keeps today's rules (an enum), and
  anything else is `E0700`, whose message now names all three kinds. A
  reference to an integer or `bool` gets the note `match *r`.
- **Semantics.** The subject is evaluated once, before any arm. Arms are
  tried in source order; the first equal literal runs. `_` runs when none
  does.
- **Exhaustiveness.**
  - `i32` and `i64` need a final `_` (`E0701`).
  - `bool` needs `true` and `false`, or `_`.
  - `u8` needs all 256 values, or `_`.
  - A repeated value, a `_` that covers nothing and an arm after `_` are
    `E0703`, as for enums.
- **Errors in a pattern.**
  - A literal outside the subject type's range, above or below, is
    `E0302`. A literal too large for any integer type is the lexer's
    `E0003`, and the arm adds nothing more.
  - A literal of the other kind (`true` on `i32`, `0` on `bool`) is `E0300`.
  - A name on an integer or `bool` subject (`x =>`) is `E0300`, with the
    note to write `_` and use the subject. The arm's body is checked with
    the name bound to the subject's value.
  - Once an arm's pattern is rejected in a way that might have been
    meant to cover values (out of range, wrong kind, a name, a range,
    alternative or guard), coverage (`E0701`) and the function's
    missing-return check (`E0306`) are not reported: they would describe
    the same mistake again. A redundant arm (a repeated value, an arm
    after `_`, a `_` that covers nothing) is reported and hides nothing.
    A rejected arm's names are bound, so its body adds no `E0200`.
  - The `i64` minimum can be a pattern only together with ADR 0229, which
    lets the lexer accept `9223372036854775808` after a `-`; without it,
    the literal is the lexer's `E0003`, as it is in an expression.
  - A literal on an enum subject is `E0300`.
- **Lowering.** The checker lowers the match to a block: a hidden binding
  holds the subject, then an `if`/`else if` chain compares it with each
  literal using `==`. The `_` arm, or the last arm when the literals
  cover every value, is the final `else`. The IR, the verifier, the C
  backend and the interpreter see only constructs they already support.
  Return analysis already treats an `if` with an `else` whose branches
  all return as returning.

## Consequences

- Dispatch on codes, bytes and flags reads as one construct and gets
  coverage checking.
- No ranges, alternatives (`1 | 2`), guards, string patterns, binding
  patterns or `match` as an expression. Each is a separate design.
- Diagnostics for invalid programs change: an integer subject with a
  variant name was `E0700` and is now `E0300`. Two existing tests were
  updated for that.
- The hidden binding is named `match subject`, which no source can
  spell; it can appear in `cave ir` and `cave analyze` output as a local.
- A character pattern is shown as its number in diagnostics (`value
  `97` is already covered` for `'a'`).
- Nesting: each literal `match` is one statement level deeper than an
  enum `match` in the typed tree. On an 8 MiB stack, `cave check` handles
  700 nested literal matches and about 800 nested enum matches
  (measured 2026-12-13); a flat `else if` chain of 10000 arms overflows
  the base compiler as well.

## Alternatives

- **A new IR switch instruction.** Faster code for dense values, but it
  touches the IR, the verifier, both backends and the borrow checker for
  no observable difference. An optimizing C compiler may turn the
  comparison chain into a jump table (not measured). Rejected for now.
- **Binding patterns (`n => ...`).** Rust allows them, but in Cave a bare
  name in a pattern is a variant. Mixing the two readings would make an
  enum arm with a misspelled variant silently become a catch-all.
  Rejected.

## Proof obligations

- The subject is evaluated exactly once and before any arm: it is the
  initializer of the hidden binding, which precedes the chain.
- An integer or `bool` comparison has no side effect and cannot trap, so
  testing arms in order is observably the same as choosing the arm
  directly.
- Exhaustiveness: a chain without `_` is accepted only when the literals
  cover every value of the type (`bool`, `u8`); the last arm is then the
  `else`, so no path skips every arm.
