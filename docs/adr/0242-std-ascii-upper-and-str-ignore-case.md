# ADR 0242: ASCII uppercase and case-insensitive comparison with text

- **Status:** Accepted by the owner 2026-12-14, for the next beta. Not
  in 0.1.0-beta.1.
- **Date:** 2026-12-14

## Context

ADR 0147 added `ascii_lower`, `bytes_lower_ascii` and
`bytes_eq_ignore_ascii_case`. Protocols with case-insensitive keywords
(SMTP verbs and `MAIL FROM:`, HTTP header names, DNS names) also need to
compare a buffer with a literal ignoring case, and some output is
uppercase by convention. In the held-out SMTP command evaluation
(2026-12-14, Haiku), the agent wrote its own uppercase helper and noted
that `bytes_eq_ignore_ascii_case(a, b)` takes two `&[u8]`, so comparing
with a literal needs a copy or a lowercase pass.

## Decision

Add to `std`, written in Cave, ASCII-only like ADR 0147 (no Unicode case
folding; every non-ASCII byte must match exactly or is left unchanged):

- `ascii_upper(c: u8) -> u8`: `a`-`z` to `A`-`Z`.
- `bytes_upper_ascii(b: &mut bytes)`: in place; the length is unchanged
  and nothing is allocated.
- `bytes_eq_str_ignore_ascii_case(b: &[u8], s: &str) -> bool`.
- `bytes_starts_with_str_ignore_ascii_case(input: &[u8], prefix: &str)
  -> bool`.

The comparisons borrow, copy nothing, run in linear time and are not
constant-time (not for secrets), like `bytes_eq_str`.

## Consequences

- `if std::bytes_starts_with_str_ignore_ascii_case(line, "MAIL FROM:")`.
- Adding `pub fn`s to `std` cannot change an existing program: `std`
  has no glob import.
- `docs/spec` is owner territory and is updated on adoption.

## Alternatives

- **A general case-folding comparison.** Unicode case folding needs
  tables and locale decisions; protocol keywords are ASCII. Out of scope.
- **Only `bytes_upper_ascii`, and let programs uppercase then compare.**
  That costs a copy of input the program may not own, and a mutation it
  may not want.

## Review

An independent review of aaee81d approved it: byte boundaries, slices,
empty and over-long prefixes, the reference example, naming beside ADR
0147, and a user's own `ascii_upper` beside `std::ascii_upper`. Its
wording nit on `bytes_upper_ascii` is applied. Its other note: the
`smtp` package's private `upper` could use `std::ascii_upper` once this
is adopted.

## Verification

- e2e `std_ascii_upper_and_str_ignore_case_match_rust`: `ascii_upper` on
  all 256 byte values; both comparisons on every pair of 17 strings
  (empty, prefixes, mixed case, the punctuation next to the letters,
  `é`/`É`), and `bytes_upper_ascii` on each, against Rust's ASCII case
  functions, natively, in the interpreter and under sanitizers.
- The reference example runs.
