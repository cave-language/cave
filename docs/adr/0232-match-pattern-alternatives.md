# ADR 0232: Alternatives in `match` patterns (`1 | 2 =>`, `A | B =>`)

- **Status:** Accepted by the owner 2026-12-14, for the next beta: enum
  alternatives may discard payloads with `_`. Not in 0.1.0-beta.1.
- **Date:** 2026-12-13

## Context

ADR 0227 gave `match` literal patterns and left alternatives out: an arm
written `1 | 2 =>` or `A | B =>` is one `E0100` ("Cave has no
alternative patterns"). The workaround is one arm per value with a
repeated body, or `_ =>` with an `if` chain inside it, which loses the
coverage check. Rust, Swift (`case 1, 2`), Kotlin (`1, 2 ->`) and C#
(`1 or 2`) all have a form of this. Models write `|` first, and the
held-out status-code evaluation (2026-12-13) is the kind of program that
groups codes this way.

No valid program changes: every program this ADR gives a meaning to was
rejected before.

## Decision

- **Grammar.** `Arm = Pattern { "|" Pattern } "=>" Block`, where
  `Pattern` is ADR 0227's rule. A line break may come before or after a
  `|`.
- **Literal subjects** (`i32`, `i64`, `u8`, `bool`). Each alternative
  is a literal of the subject's type; the arm runs when the subject
  equals any of them. Each alternative counts towards coverage:
  `true | false =>` covers a `bool`.
- **Enum subjects.** Each alternative is a variant. The arm binds no
  names: a variant with a payload is written with `_` for each field
  (`B(_) | D(_) =>`). On entry the subject is consumed whole, as by `_`
  (ADR 0172): a payload that owns data is dropped there.
- **Errors**, each for the alternative that has it, with the codes a
  separate arm would get:
  - a value or variant already covered, by an earlier arm or earlier in
    the same arm: `E0703`;
  - a literal out of range: `E0302`; a literal of the wrong kind or on an
    enum: `E0300`; an unknown variant: `E0702`; the wrong number of
    `_`s: `E0704`.
  - A name bound in an arm with alternatives (`A(x) | B(x)`) is one
    `E0100`, and the arm's body is not checked (as for a nested pattern),
    so its uses of `x` add nothing.
  - `_` as one alternative (`1 | _`) is one `E0100`: write `_ =>` alone.
  - `1 || 2` is one `E0100` and is otherwise read as `1 | 2`.
  - A `|` with no pattern after it, an empty alternative (`1 | | 2`)
    and a leading `|` (`| 1 | 2`, accepted by Rust) are one `E0100`
    each.
  - When an alternative is rejected in a way that might have been meant
    to cover values, coverage (`E0701`) and the missing-return check are
    not reported, as in ADR 0227.
- **Lowering.**
  - Literal subjects: the arm's test becomes `s == l1 || s == l2 || ...`
    in ADR 0227's `if` chain. Comparing integers has no effect and cannot
    trap, so short-circuit order is unobservable.
  - Enum subjects: the typed arm records its extra variants (`also`); IR
    lowering emits one tag test per variant, all branching to the arm's
    one body block. The body is lowered once.

## Consequences

- Grouped dispatch reads as one arm and keeps the coverage check.
- Still absent: bindings in alternatives, ranges, guards, nested and
  string patterns, `match` as an expression.
- Diagnostics for invalid programs change: `1 | 2 =>` was one `E0100`
  saying Cave has no alternatives; the existing test for that is
  updated. A range or guard is still the same `E0100`.
- `docs/spec/grammar.md` ("Match patterns") says there are no
  alternatives; it is owner territory and is updated on adoption, with
  the grammar rule above.

## Alternatives

- **Bindings across alternatives (`A(x) | B(x)`).** Rust allows it when
  every alternative binds the same names with the same types. It needs
  per-variant payload extraction into shared slots; it can be added
  later without changing what this ADR accepts. Deferred.
- **Comma-separated values (`1, 2 =>`, Kotlin and Swift).** `|` is what
  Rust-trained models write, and a comma already ends an arm in Cave.
  Rejected.
- **Duplicating the arm per alternative in the checker.** Simple, but
  the body would be checked once per alternative (repeated diagnostics)
  and lowered more than once. Rejected.

## Proof obligations

- Literal subjects: the subject is still evaluated once (ADR 0227's
  hidden binding); the `||` chain reads only that binding.
- Enum subjects: every arm leaves the subject slot unowned at the join,
  as drop elaboration requires: an arm with alternatives drops the
  subject on entry, exactly as a `_` arm does. Its tag tests are
  disjoint from every other arm's because a variant covered twice is
  rejected (`E0703`).
- Exhaustiveness: an alternative counts only once accepted, so coverage
  is the union of the accepted alternatives.

## Review (2026-12-13)

An independent review found no soundness, ownership or backend
problems, and five cascades, fixed before adoption: `1 | | 2` gave four
errors; an enum arm whose first pattern was a literal ignored its
alternatives (and listed covered variants as missing); `A | _` on an
enum added `E0701`; a name beside an accepted literal (`1 | x`) added
`E0200`; a nested pattern among alternatives was reported twice. Each
is now one error, with a test. The re-review approved the fixes; from
its nits, `_ | A =>` on an enum and a leading `||` are now one error too.
Repeated empty alternatives (`1 | | | 2`) give one error per gap.

## Verification

- e2e `match_pattern_alternatives`: literal and enum alternatives
  (including payload variants holding `bytes`) run natively, with
  data-stack placement and in the interpreter (after the borrow, drop
  and IR checks), with the same output; each error above gives exactly
  the listed diagnostics. The same program built with clang's
  AddressSanitizer and UndefinedBehaviorSanitizer, with leak detection,
  runs clean.
