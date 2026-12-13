# ADR 0185 — `print` of a `bool`

**Status:** Adopted (2026-12-11), for owner review. A language change made
on the night of 2026-12-10 at the owner's request to bridge the gap to the
beta; one revertible commit. It accepts only programs that were rejected
(E0303); no valid program changes meaning.

## Context

`print` took integers (ADR 0001) and text (ADR 0177), but not `bool`.
Printing a condition while debugging is among the first things a person
or a model writes, and it was E0303. The workaround, `if c { print(1) }
else { print(0) }`, also prints the wrong thing to read.

## Decision

`print(b)` with `b: bool` writes `true` or `false`, then a newline, like
the other `print` forms. It uses the new IR call target `print.bool`. The
C backend writes it with `fputs`, and the reference interpreter writes the
same text. E0303's message now lists `bool`.

## Alternatives

- Print `1`/`0`, as C would. Rejected: Cave's `bool` is not an integer,
  and `true`/`false` is what the source says.

## Tests

`print_prints_a_bool`: the C output, the interpreter and ASan/UBSan
agree.
