# ADR 0178 — `for` loops over integer ranges

**Status:** Adopted (2026-12-10), for owner review. Part of the owner's
request on the night of 2026-12-10 to bridge the gap to the beta. One
commit, revertible alone.

## Context

Every Cave loop was a `while` with a hand-written counter: `var i = 0`,
`while i < n`, and `i = i + 1` at the end of the body. Forgetting the
increment hangs the program; with `continue` (ADR 0171) the increment must
also come before every `continue`. Models write `for i in 0..n` first in
nearly every evaluation (the foreign-syntax refinement for it, ADR 0094,
fired in A2 and beta journeys).

## Decision

`for NAME in START..END BLOCK`:

- `START` and `END` are integers of one type `T` (one may be a literal,
  which takes the other's type); otherwise `E0300`.
- Both are evaluated once, `START` first. The body runs with `NAME: T`
  bound, immutably, to each value from `START` up to but not including
  `END`, in order; not at all when `START >= END`.
- `continue` goes on to the next value; `break` leaves the loop. Owning
  locals of the body are dropped on each exit, as for `while`.
- Assigning the loop variable is `E0202` with its own message and note.
- Meaning: `{ var c = START; let e = END; while c < e { let NAME = c;
  c = c + 1; BLOCK } }`, where `c` and `e` cannot be named. The checker
  produces exactly this, so the IR, both backends, the borrow and
  initialization checks and drop elaboration are unchanged. Incrementing
  before the body makes `continue` correct, and `c + 1` cannot overflow
  because `c < e`.

### Syntax and compatibility

- `..` is a new token (two adjacent dots), used only here.
- `for` and `in` are **not** keywords. The parser reads this statement
  only when a statement starts `for NAME in` **and a `..` follows** before
  the statement or its body begins. `for i in(c) { print(2) }` is four
  valid statements (two names, a call `in(c)` and a block; the test
  `documented_grammar_programs_keep_their_meaning` runs it), and without a
  `..` it keeps that meaning. `..` was never a token before, so every
  statement read as a `for` loop was an error before. Programs using `for`
  or `in` as names keep working; no accepted program changes meaning.
- `for x in xs` (no `..`, `for` undefined) still goes through the ADR 0094
  refinement (its parse cascade is unchanged), whose message now reads "Cave has no `for` loop over a
  sequence; write `for i in 0..len(xs)` and use `xs[i]`".
  `..=` is one `E0100`, with a note to write `a..n + 1`.

## Alternatives

- **Iterating a sequence (`for x in xs`)**: the element would be a copy
  for copyable types and a borrow for owning ones, and the sequence must
  not grow during the loop; it needs a decision on binding modes. Deferred;
  the index form is explicit about both.
- **Reserved keywords**: would break programs that use `for`/`in` as names.
- **A step or `..=`**: rare in the evaluations; `while` covers them.

## Tests

- `for_loops_count_over_a_range`: sums with `continue`/`break`, an `i64`
  range from a literal and an `i64` bound, evaluation order of the bounds,
  an empty range, nested loops with a dependent start, `for`/`in` as
  variable names, a `u8` range ending at 255 and an `i32` range ending at
  `i32::MAX` (no overflow), owning locals dropped across `continue` and
  `break`; C, interpreter, ASan/UBSan with leak detection.
- `for_loop_errors_are_specific`: six error forms, each with its message;
  one error each, except `for x in xs` (the pre-existing cascade).
- `for_in_and_elif_diagnostics`, `eval_foreign_syntax_repairs_match_
  compiler` and the ADR 0094 refinement tests updated for the new message;
  `documented_grammar_programs_keep_their_meaning` (`for i in(c)`) passes
  unchanged.
