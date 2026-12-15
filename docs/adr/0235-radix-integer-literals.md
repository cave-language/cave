# ADR 0235: Hexadecimal, binary and octal integer literals

- **Status:** Accepted by the owner 2026-12-14, for the next beta, with
  ordinary value-range checks. Not in 0.1.0-beta.1.
- **Date:** 2026-12-14

## Context

ADR 0198 made `0x10` an error (E0010) instead of silently lexing as `0`
followed by the name `x10`, with a note giving the decimal value. Masks,
byte values and protocol constants are naturally written in hexadecimal
or binary (`0xFF`, `0x0D`, `0b1000_0000`). Byte-level work, Cave's
flagship workload, is full of them, and models write them by habit.
Converting by hand is a common source of errors.

No valid program changes: every form added here was E0010.

## Decision

- An integer literal may be `0x` followed by hexadecimal digits (`0`-`9`,
  `a`-`f`, `A`-`F`), `0b` followed by binary digits, or `0o` followed by
  octal digits. `_` may separate digits after the first, as in decimal
  (`0xFFFF_0000`). The prefix is lowercase, as in Rust; `0X1F` stays
  E0010, now with the note "write `0x1F`".
- A radix literal is the same token as a decimal one: it means its value,
  takes its type from context, and is range-checked against that type
  (`E0302`). **It is a value, not a bit pattern:** `let x: i32 =
  0xFFFFFFFF` is `E0302` (4294967295 is out of range), not `-1`; a value
  over `i64::MAX` is `E0003`, except `-0x8000000000000000` (the `i64`
  minimum, as for decimal under ADR 0229).
- Malformed forms are one `E0010` each:
  - a digit or letter outside the base (`0b102`, `0xFFg`, `0o78`);
  - a suffix (`0x10u8`);
  - `0x10as i64`: `a` is a hexadecimal digit, so the glued cast cannot
    be read as in decimal (`1as i64`). When a type follows on the line,
    the lexer hands `as` back so the cast parses and this is the only
    error, with a note to put a space before `as` (only when the digits
    before it are valid). `0b1as i64` and `0o7as i64` are glued casts,
    as in decimal, since `a` is not a binary or octal digit.
  - `0x1.5`, `0b1.0`: one E0010, "an integer, with no fraction".
  - The "no literal suffixes" note is given only for a type suffix
    (`0x10u8`, `0xFF_i64`), not for a wrong digit.
  - `0x`, `0x_1` and `0X10` keep ADR 0198's E0010.
- `cave fmt` changes only whitespace, so a literal keeps its spelling.

## Consequences

- `0xFF`, `0b1010` and `0o17` work in every expression, `match` pattern
  and `for` bound, with unchanged IR and backends (the lexer produces the
  same `Int` token).
- E0010's `cave explain` text is updated. The `0x10` note "write `16`" is
  gone: `0x10` is now valid.
- `docs/spec/grammar.md` (the integer literal rule) is owner territory
  and is updated on adoption.

## Alternatives

- **Accept `0X` and `0B` too (C).** Two spellings for one thing; the
  lowercase one is what Rust, Go, Python and Zig all accept. Rejected.
- **Bit-pattern semantics (`0xFFFFFFFF` as `i32` -1).** Matches C's
  unsigned-then-convert habit, but contradicts the rule that a literal
  means its value and would give the same token two meanings by type.
  Rejected; write `-1` or `0xFFFFFFFF as i32` from an `i64` (which traps,
  as any out-of-range `as` does).
- **Octal with a leading `0` (`017`, C).** A known trap; `017` stays
  decimal 17, as now.

## Review

An independent review of 5e10bd6 approved with fixes: `as` was handed
back with no type after it (`0x10as` at the end of a line gave a second
error); the suffix note appeared for wrong digits; the cast note could
suggest an invalid literal (`0xFFg as i64`); the digit list omitted
`A`-`F`; `0x1.5` got a field-access error; an E0300 float note's
comment claimed hex literals were excluded. All are fixed, with tests.

## Verification

- e2e `radix_integer_literals`: values at the `i64` extremes, `u8`
  `0xFF`, `_` separators, arithmetic, a cast, a comparison and a `for`
  bound, natively and in the interpreter; each malformed form above with
  exactly one error.
- e2e `a_number_glued_to_a_letter_is_rejected`: uppercase prefixes now
  get the lowercase spelling as their note.
