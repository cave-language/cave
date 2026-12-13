# ADR 0188 — Open-ended slices `b[i:]` and `b[:j]`

**Status:** Adopted (2026-12-11), for owner review. A language change made
on the night of 2026-12-10 at the owner's request; one revertible commit.
It accepts only programs that were parse errors.

## Context

ADR 0037 slices need both bounds: `b[i:j]`. "The rest of the buffer"
(`b[i:]`) and "the first n bytes" (`b[:n]`) are among the most common
slices in parsers and protocol code. Every model writes them, and the
result was a parse error plus cascades.

## Decision

The parser fills in a missing bound:

- `b[:j]` is `b[0:j]`;
- `b[i:]` is `b[i:len(b)]`;
- `b[:]` is `b[0:len(b)]`.

All checks of ADR 0037 then apply unchanged: the bounds check at run
time, a shared borrow of `b`, and the rule that `str` cannot be sliced.

`b[i:]` evaluates `b` twice, once for the slice and once for `len`. That
is invisible when `b` is a place made only of names, fields, dereferences,
and indexes or operators over those and literals. If `b` contains a call,
the result depends on where the call sits:

- A base that is not a place at all, such as `f()[1:]`, is already E0315
  when the slice is checked. The parser adds nothing, so it is one error.
- A place with a call inside it, such as `xs[f()][1:]`, is E0100: "an
  open-ended slice `b[i:]` reads `b` twice…; bind this value first, or
  write the end". Such a base is an owning sequence element, which cannot
  be sliced anyway, so E0315 is reported too. Keeping the parser's error
  guarantees such a program can never check without one.

## Alternatives

- Evaluate the base once into a temporary. That changes the lowering of
  slices and gains nothing for the place bases that can be sliced.

## Tests

`open_ended_slices` covers a variable, a reference parameter, a struct
field, `b[:]`, and a `for` loop over `b[1:]`. The C backend, the
interpreter and ASan agree. A temporary base is one E0315.
