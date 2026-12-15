# ADR 0243: Warning E0208 for an operation that always traps

- **Status:** Accepted by the owner 2026-12-14, for the next beta, as a
  warning: the claim is that the operation traps if execution reaches
  it, and the warning alone leaves `cave check` successful. Not in
  0.1.0-beta.1.
- **Date:** 2026-12-14

## Context

Two operations whose operands are literals are accepted by `cave check`
and always stop the program when they run:

```cave
fn main() -> i32 {
    let a = [1, 2, 3]
    let x = 7
    print(x / 0)     // runtime error: integer division by zero
    return a[5]      // runtime error: array index out of bounds
}
```

Both are checked at run time already (a bounds check, the division
trap), so the program is safe; but the mistake is visible in the source,
and the compiler says nothing until the program runs, which may be in a
rarely taken branch.

The owner's rules apply: valid programs keep their meaning, and a note
is given only when certain. These programs are valid (the code may never
run, and a trap is defined behaviour), so an error is ruled out; a
warning, like E0207 (ADR 0225), is the right level.

## Decision

- **E0208**, a warning, `ALWAYS_TRAPS`, for:
  - an index that is an integer literal, or a negated one, and is
    outside `0..N` for a fixed array `[T; N]`, whether read (`a[5]`),
    assigned (`a[3] = v`) or borrowed (`&a[3]`); the note gives the valid
    range;
  - an integer `/` or `%` whose right operand is the literal `0` (or
    `-0`). `f64` division is not a trap and gets nothing.
- The claim is that the operation traps if execution reaches it; the
  message says "traps if this code runs", since the code may never run.
- It is reported whether or not the program has errors (unlike E0207,
  which is noisy without them): it is specific and always right.
- It does not count in `ok` or `errors`, and does not fail the check,
  as for every warning (`docs/ai/INTERFACE.md`).
- Not covered: a constant (ADR 0234) as the index or divisor, folded
  expressions (`a[1 + 4]`), sequences (their length is a run-time value).
  These can be added later without changing this decision.

## Alternatives

- **An error.** Rejects valid programs; ruled out by the owner's rules.
- **Constant folding of every index and divisor.** Broader, but needs
  the folded value's type and overflow rules settled (decision L1); this
  ADR covers only what is certain today.

## Consequences

- No program changes meaning; a program that had these operations now
  shows a warning. A test that traps on purpose with a literal index or
  divisor sees it on stderr.
- `cave explain E0208` describes the warning.
