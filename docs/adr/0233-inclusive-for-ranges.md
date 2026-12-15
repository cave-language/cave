# ADR 0233: Inclusive `for` ranges (`for i in a..=b`)

- **Status:** Accepted by the owner 2026-12-14, for the next beta:
  iteration ending at the type's maximum stops there and never wraps
  into another iteration. Not in 0.1.0-beta.1.
- **Date:** 2026-12-13

## Context

ADR 0178 made `..=` one `E0100` with the note "for `a` through `n`, write
`a..n + 1`", on the grounds that inclusive ranges were rare in the
evaluations. That advice is wrong at one value: when `n` is the type's
maximum, `n + 1` wraps (integer overflow wraps in Cave,
`docs/spec/semantics.md`) and the loop runs zero times instead of
`n - a + 1` times, with no error. Code that counts through a byte
(`0..=255` on `u8`) or up to a limit read from input hits exactly that
case. Rust, Swift (`...`) and Kotlin (`..`) programmers write an
inclusive range first.

No valid program changes: `..=` after a `for` header was always an
error.

## Decision

- **Grammar.** `for NAME in START ..= END BLOCK`. The `=` must touch the
  `..`, as the old error required; `.. =` with a space stays an error.
  The pair form `for (i, x) in 0..=3` is still its one existing error.
- **Typing.** As for `..`: the bounds are integers of one type, which is
  the loop variable's type; both are evaluated once, `START` first.
- **Semantics.** The body runs with `i = START, START + 1, ..., END`;
  not at all when `START > END`. `continue` goes to the next value,
  `break` leaves the loop, and the loop variable is immutable and local
  to the body, as for `..`.
- **Lowering** (in the checker, so the IR and backends are unchanged):

  ```text
  let next = START; let end = END; let more = next <= end
  while more {
      let i = next
      more = next < end
      next = next + 1     // wraps past the maximum on the last pass; unused then
      BODY
  }
  ```

  `more` and `next` are updated before the body, so `continue` needs
  nothing extra; this is ADR 0178's order with one extra flag.

## Consequences

- The `E0100` "Cave has no inclusive range" and its note go away. The
  test that checked them now checks the loop.
- `for i in a..=b` costs one extra comparison and a `bool` slot per loop
  compared to `..`.
- Still absent: steps, counting down, labelled `break`.
- `docs/spec/grammar.md` (the `for` rule) and `docs/spec/semantics.md`
  (the `for` paragraph, which says the increment cannot overflow) are
  owner territory and are updated on adoption: the rule becomes
  `for = "for" ident "in" cond (".." | "..=") cond block`.
- `..=` elsewhere (a slice `s[0..=1]`, `let r = 0..=3`) keeps its
  existing parse error; slices are written `s[a:b]`.

## Alternatives

- **Keep the error and fix the note** (say "unless `n` is the maximum").
  Accurate but leaves the common form rejected and the edge case to the
  author. Rejected.
- **Lower `a..=b` as `a..b + 1` with a check that `b` is below the
  maximum.** Adds a trap for a loop that is well defined. Rejected.
- **Count with a wider type.** No wider type than `i64` exists.
  Rejected.

## Proof obligations

- Termination and count: `more` is `START <= END` before the first pass
  and `i < END` after setting `i`; so the passes are exactly the values
  `START..END` followed by `END`, and `next` overflowing on the last pass
  is never read as a loop variable. Wrapping addition is defined, and
  the C backend emits it without signed overflow (checked with
  UndefinedBehaviorSanitizer on `i32`, `i64` and `u8` maximums).

## Review (2026-12-13)

An independent review approved the code (boundary counts, control flow,
single evaluation of bounds, unchanged IR and C for `..` loops) and
asked for documentation fixes, applied: the `check_for` comment, the
known-limitations wording, the stale `"for"` entry in
`docs/ai/features.json`, and the spec note above. No hidden id is
allocated for an exclusive loop.

## Verification

- e2e `for_inclusive_ranges`: sums, a one-value and an empty range, the
  `i32` and `i64` maximums and minimum, `u8` up to 255, `break`/
  `continue`, nested dependent ranges, and evaluation order of bounds
  with side effects. Native, data-stack placement, the interpreter and
  ASan/UBSan agree.
