# ADR 0205: Quartz parses integers of 19 or more digits (for owner review)

Status: Adopted (2026-12-11), for owner review. Supersedes ADR 0058's
`Overflow` rule. A Quarry behaviour change: revert the commit to restore it.

## Context

ADR 0058 rejected a whole document as `Overflow` when any top-level
nonnegative integer had more than 18 digits. That made sense when the only
lookup was `get_u63`. Quartz now also reads any number as `f64` (ADR 0202).
In beta journey 12, both models wrote their own JSON validator instead of
using `quartz::parse` (559 and 832 lines, per their reports). One of the
reasons they gave was this rule: a valid record such as
`"ms":12345678901234567890` failed the whole parse. That was a large
integer in a member the task reads as a number, or in a member it ignores.
Escaped names, the other reason, were fixed by ADR 0204.

## Decision

- **A top-level integer of any length parses.**
  - `lookup_u63` reports it as `Other`, as it already did for a negative,
    fractional or exponent number, and `get_u63` returns -1.
  - `lookup_f64` returns the nearest `f64`, or `TooLarge` past the finite
    range.
  - The exact range of `lookup_u63` is unchanged: 0 through
    999999999999999999.
- **`ParseError::Overflow` and its kind code 3 stay** so that existing
  matches compile, but `parse` no longer produces them.

## Consumers

The counts viewer (`packages/tui`) still rejects a counter of 19 or more
digits. `get_u63` returns -1, so `counts_from_doc` fails and the previous
counts are kept. The viewer's `parse` verb now exits 1 with no output for
such a document, where it used to print kind 3. The e2e test pins the new
behaviour.

## Compatibility

Only documents that were `Overflow` errors change. A 7,054-document corpus
run through this commit and its parent (247693d) differs in 68 documents,
all of them `Overflow` under the parent. They now parse, or fail with the
error that `Overflow` used to hide, such as `Syntax` for a truncated
document.

## Evidence

- `reader_typed_u63_lookup`: `9223372036854775807`, `1000000000000000000`
  and a 29-digit integer parse; each is `Other` for `lookup_u63` and -1
  for `get_u63`.
- `json_lookup_f64_kinds`: `12345678901234567890` reads as
  `12345678901234567000.0`, which matches Python's `float()`; a 401-digit
  integer is `TooLarge`.
- `tui_quartz_reader_structural_cases`: an out-of-range counter is rejected.
