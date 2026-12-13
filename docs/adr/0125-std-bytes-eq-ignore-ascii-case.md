# ADR 0125 — `std::bytes_eq_ignore_ascii_case`

**Status:** Adopted (2026-12-08).

## Context

An A2 evaluation (`docs/ai/evaluations.md`, 2026-12, email dedup on Haiku)
had to count distinct email addresses ignoring case. `std` offers only
exact comparison (`bytes_eq`, `bytes_eq_str`), so the agent wrote its own
lowercasing copy and a comparison loop, about 30 of its 110 lines.

ASCII case-insensitive comparison is routine in the flagship email
workload, for domains, header names and SMTP verbs. It is small and well
defined, so it belongs in `std` beside `bytes_eq`. CLAUDE.md §12 asks for
capabilities to go in `std`, written in Cave.

## Decision

Add `pub fn bytes_eq_ignore_ascii_case(a: &bytes, b: &bytes) -> bool` to
`std/std.cave`, written in Cave.
- **Equality.** It is true when the lengths match and each byte pair is
  equal once both are mapped through ASCII lowercase. Only bytes 65-90
  (`A`-`Z`) become 97-122; every other byte is compared as is.
- **No Unicode case folding.** That is a different, locale- and
  version-dependent operation. It is not done, and the name says ASCII.
- **Cost.** It works over borrows, allocates nothing, and takes linear time
  with constant auxiliary space.
- **Not constant-time.** It exits on the first mismatch, so it is not for
  secrets; `crypto::equal` is.
- **The helper.** A private `ascii_lower(c: u8) -> u8` is added and is not
  exported.

No lowercase-copy function is added. A comparison covers the evaluation's
need without allocating; a copying helper can follow if a task needs one.

## Verification

Test `std_bytes_eq_ignore_ascii_case` covers, against expected 1/0 output:
- mixed-case equality;
- a different byte;
- a different length;
- empty inputs;
- the non-letter boundaries (`[` and `{`, `@` and `` ` ``);
- `Z` and `z`.
