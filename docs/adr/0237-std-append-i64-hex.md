# ADR 0237: `std::append_i64_hex`

- **Status:** Accepted by the owner 2026-12-14, for the next beta, with
  the "never traps" wording qualified by the output buffer's length
  limit (see Decision). Not in 0.1.0-beta.1.
- **Date:** 2026-12-14

## Context

`std` writes decimal (`append_i64_decimal`) but not hexadecimal. Hashes,
checksums, byte dumps and protocol traces print in hex; in the held-out
byte-statistics evaluation (2026-12-14, Haiku) the agent wrote its own
`append_hex` and named the missing function as a documentation gap.

## Decision

`pub fn append_i64_hex(out: &mut bytes, value: i64, min_digits: i32)`,
written in Cave in `std/std.cave`:

- Lowercase digits, no `0x` prefix, no sign. The 64 bits are read as
  unsigned: a negative value is its two's-complement pattern (`-1` is
  `ffffffffffffffff`), as C's `%llx` and Rust's `{:x}` on `u64` print it.
- At least one digit; zero-padded on the left to `min_digits`. A
  `min_digits` of 0 or less means no padding; more than 16 pads further.
- No value or `min_digits` makes it trap by itself. It appends
  `max(significant digits, min_digits, 1)` bytes, and, as for every
  append, it traps if the output buffer's length would exceed the `i32`
  limit (a very large `min_digits` can reach it).
- The name follows `append_i64_decimal`: the source type, then the form.

## Consequences

- `append_i64_hex(&mut out, h, 8)` prints a 32-bit hash kept in an `i64`.
- No parsing counterpart yet (`parse_i64_hex`); no uppercase variant.
- `docs/spec` is not affected (std only).

## Alternatives

- **A width that truncates** (`min_digits` as an exact width, dropping
  high digits). Silent data loss; rejected. Mask first (`v & 255`).
- **A sign for negative values** (`-1` as `-1`). Hex output is almost
  always a bit pattern; a signed form is rare and the pattern is what
  other languages print. Rejected.
- **Uppercase or a flag for it.** One canonical form; lowercase is what
  `%x` and `{:x}` print. Deferred.

## Review

An independent review of 01a3f31 found one bug: `min_digits - n`
wrapped when `min_digits` was near `i32::MIN`, appending about 2 GiB of
zeros. The subtraction is now guarded by `min_digits > n`, with three
test cases near `i32::MIN`. Also fixed: the reference section states
the length bound, and this ADR no longer cites the unmerged ADR 0235.

## Verification

- e2e `std_append_i64_hex_matches_rust`: 58 cases (zero, one digit,
  padding wider and narrower than the value, negative and non-positive
  `min_digits` down to `i32::MIN`, `i64::MIN`, `i64::MAX`, `-1`, and 40 pseudo-random values
  of spread magnitudes) compared with Rust's `{:0w$x}` on the `u64`
  pattern, natively, in the interpreter and under ASan/UBSan.
- `reference_indexes_every_std_function` checks the index row.
