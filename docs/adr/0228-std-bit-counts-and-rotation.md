# ADR 0228: Bit counts and rotation in `std`

- **Status:** Accepted by the owner 2026-12-13, for the next beta: the
  ten `i32` and `i64` functions, rotation counts taken modulo the operand
  width. Not in 0.1.0-beta.1.
- **Date:** 2026-12-13

## Context

ADR 0173 gave Cave bitwise and shift operators. Hashing, checksums, bit
sets and compact encodings also need population counts, leading and
trailing zero counts, and rotation. The known-limitations page lists
"rotate operators and bit-count functions" as missing. Written by hand,
rotation is easy to get wrong in Cave: `>>` is arithmetic on signed
types, and a shift by the full width traps (ADR 0173), so the obvious
`(x << n) | (x >> (64 - n))` sign-extends and traps at `n == 0`.

## Decision

Ten `std` functions, written in Cave with the ADR 0173 operators. No
compiler or runtime change.

| Function | Result |
|---|---|
| `count_ones_i64(x: i64) -> i32`, `count_ones_i32(x: i32) -> i32` | number of one bits in the two's-complement value |
| `leading_zeros_i64`, `leading_zeros_i32` | zero bits above the highest one bit; the width for `0`, 0 for a negative value |
| `trailing_zeros_i64`, `trailing_zeros_i32` | zero bits below the lowest one bit; the width for `0` |
| `rotate_left_i64(x: i64, n: i64) -> i64`, `rotate_left_i32(x: i32, n: i32) -> i32` | `x` rotated left by `n` |
| `rotate_right_i64`, `rotate_right_i32` | `x` rotated right by `n` |

- **Rotation count:** taken modulo the width (Euclidean, so a negative
  count rotates the other way). Rotation is periodic, so every count has
  one meaning, and none traps. This differs from shifts, where a count
  outside the width is almost always a bug.
- **Types:** `i32` and `i64`, the types Cave programs compute with. A
  `u8` is widened with `as i32` first. Counts return `i32`, like `len`.
- **Names:** the type suffix follows `std`'s existing convention
  (`sort_f64`, `parse_i64_decimal`); Cave has no overloading.

## Consequences

- Every function is O(width) in the worst case: `count_ones` loops once
  per one bit, the zero counts once per bit position. A compiler
  intrinsic (C's `__builtin_popcountll` and friends) could replace the
  bodies later without changing any result.
- No program changes meaning: the names were free in `std`, and a
  program's own function of the same name is reached by its own module
  path as before.

## Verification

- 1,500 random and boundary cases (0, 1, -1, the minimum, random bit
  patterns, counts from -200 to 200) against Python's integers, in the
  default and `--release` builds: no mismatch.
- `std_bit_counts_and_rotation`: boundary values through the native build
  and the reference interpreter.

## Alternatives

- **Operators (`<<<`, `>>>`).** New syntax for a rare operation, and
  `>>>` reads as Java's logical shift. Rejected.
- **Trap on a rotation count outside the width.** Consistent with
  shifts, but a rotation by 64 or by -1 has an obvious meaning.
  Rejected.
- **Generic functions.** A generic body cannot use operators on `T`
  (ADR 0019 has no bounds).
