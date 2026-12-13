# ADR 0173 — Bitwise and shift operators

**Status:** Adopted (2026-12-10), for owner review. Part of the owner's
request on the night of 2026-12-10 to bridge the gap to the beta. It
replaces ADR 0121's notes, which said Cave has none. It is one commit, so
it can be reverted alone.

## Context

Hashing, checksums, flags, binary protocols (DNS, TLS records, SMTP
extensions), UTF-8 decoding and compact encodings all use bit operations.
Without them, programs simulated them with `* / %`, which is wrong for
negative values and slow. In beta journey 5 (`dsum`, 2026-12-10) the model
that wrote a hash table had to use `h * 33 + b` and `%`; both models listed
the missing operators as a limitation.

## Decision

- **Operators:** binary `&`, `|`, `^`, `<<`, `>>`; unary `~`; compound
  `&=`, `|=`, `^=`, `<<=`, `>>=`.
- **Types:** as arithmetic. Both operands have one integer type (`i32`,
  `i64`, `u8`), which is the result's type; a literal operand takes the
  other operand's type. The shift count has the left operand's type. `~`
  takes an integer; `~b` on a `bool` is `E0303` with a note to write `!b`.
- **Precedence** (lowest to highest): `||`, `&&`, comparisons, `|`, `^`,
  `&`, `<< >>`, `+ -`, `* / %`, `as`, unary. This is Rust's order. C puts
  `&` below `==`, so `a & m == 0` means `a & (m == 0)` there; here it is
  `(a & m) == 0`. All are left-associative.
- **Semantics:**
  - `& | ^ ~` act on the two's-complement bits.
  - `a << n` discards the bits shifted out, so it wraps like `*`.
  - `a >> n` is arithmetic for `i32`/`i64` (sign-extending) and logical
    for `u8`.
  - **A count outside `0..width` (32, 64 or 8) stops the program**:
    `cave: runtime error: shift amount out of range`, exit 134, as for
    division by zero. Shifts, like division, are never reordered or
    inlined past other effects in the backend.
- **Lexing:** `|`, `^`, `~`, `&=`, `|=`, `^=` are tokens. `<<` and `>>`
  are two adjacent `<` or `>` tokens (no space between), so a nested
  generic type still closes with `>>`. `<<=` and `>>=` are `<` `<=` and
  `>` `>=`, adjacent. A binary `&` is the existing `&` token in infix
  position; a `&` at the start of a line is still a borrow.

## Backend

The C runtime has one helper per operator and type. Each computes on the
unsigned type of the same width, so no operation is undefined in C: a
negative signed `>>` is written `~(~a >> n)`, because C leaves a negative
right shift implementation-defined; the conversion back to the signed type
is the one the existing `+ - *` helpers already rely on. Shift helpers
check the count first. The reference interpreter uses Rust's operators
with the same count check.

## Alternatives

- **C's precedence:** rejected; it is a known source of bugs, and models
  trained on Rust and Go expect `a & m == 0` to test the masked value.
- **Masking the count** (Rust release builds, Java): rejected; it silently
  turns `x << 40` on an `i32` into `x << 8`.
- **Defining an out-of-range count as 0 or all-sign bits** (Go): possible,
  but a trap is consistent with division by zero and finds the bug.

## Compatibility

Every program using these operators was rejected before (`E0001` or
`E0100`), so no accepted program changes meaning.

## Tests

- `bitwise_and_shift_operators_match_a_reference`: 144 operations on seeded
  random `i32`, `i64` and `u8` operands, including the minimum values,
  against Rust's operators, through the C backend, the reference
  interpreter and an ASan/UBSan build; precedence and every compound form.
- `shift_counts_are_checked_and_operands_are_integers`: out-of-range
  counts trap with exit 134 in C and in the interpreter; mixed operand
  types are rejected; `~` on a `bool`; `Option<Option<i32>>` still parses.
- `bitwise_operators_parse_in_every_spacing`: each operator written tight
  and spaced; a spaced `< <` and `<>=` stay errors; a borrow at the start
  of a line is unaffected.
- The nesting-depth test is unchanged: the four levels are parsed by one
  precedence-climbing function, one frame per parenthesized expression.
