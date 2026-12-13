# ADR 0198 — A number followed directly by a letter is an error (E0010)

**Status:** Adopted (2026-12-11), **for owner review**. It is a language
change: some programs that were accepted are now rejected. It is in its own
commit so that it can be reverted alone.

## Context

Review Q found that the lexer ended a number at the first non-digit, and the
parser accepts two statements on one line. So these were accepted silently:
- `let a = 1e3` meant `let a = 1`, then the expression statement `e3`
  (when a name `e3` was in scope);
- `let y: i32 = 0x10` meant `y = 0`, then `x10`;
- `5u8` and `2.0f64` meant a number, then the name of a type.

With `f64` (ADR 0195), `1e3` and `1.5f64` are the first thing an agent coming
from C, Rust, Python or JavaScript will write. A wrong value with zero
errors is the worst outcome under the owner's ruling that an invalid program
is never reported clean. It also made "write `0.0`" notes wrong
(review Q, finding 1).

## Decision

- **E0010, NUMBER_FOLLOWED_BY_LETTER.** A digit run that is followed
  directly by an ASCII letter is an error. This applies to an integer, or
  to a float literal (`1.5e`, `2.0f64`). The error covers:
  - the number;
  - the run of letters, digits and `_` that follows it;
  - for a bare `e`/`E`, a signed exponent (`1E-5`).
- **Notes, only when certain:**
  - `0x…`, `0b…`, `0o…` with valid digits that fit `i64`: "write `16`", with
    the decimal value.
  - an integer with an exponent (`1e3`, `2e+3`): "`1.0e3` is an `f64`".
  - a Cave type suffix (`5u8`, `2.0f64`): "Cave has no literal suffixes",
    and `let x: u8 = 5`. This note is given only when that binding is
    valid: an integer that fits the integer type, or a float with `f64`.
    `5f64` gets "write `5.0`". `2.5u8` and `256u8` get no note.
  - The exponent note is given only when `N.0eX` is finite (`1e400` gets
    none).
  - another language's suffix (`5u16`, `1.5f32`): Cave's numeric types are
    `u8`, `i32`, `i64` and `f64`.
  - otherwise (`10px`, `0xZZ`, `1.5e`): no note.
- Recovery keeps the number's value, so later phases continue.
- **`as` is exempt:** `1as i64` was a valid cast and still is (review R
  found the first version rejected it). `1asx` is E0010.
- **One error per literal beyond `i64`:** a glued literal that does not fit
  `i64` recovers as `0`, so it is not E0302 as well. A float that is already
  E0009 is not also E0010. A value that fits `i64` keeps it, so
  `2147483648i32` is E0010 and also E0302 (out of range for `i32`).
- **`as` keeps the ordinary path:** after `1as`, the number is lexed as if a
  space followed it, so `99999999999999999999as i64` is E0003. Review S
  found that the first exemption recovered it silently as `0`.
- Unchanged:
  - a space between the number and the name (`1 e3`, still two
    statements);
  - `0..n`, `a[0].f`, `x.0`, `1_000`, `1.5e3`.

## Compatibility

- Programs that used a glued form now fail with E0010. Apart from `1as`,
  which stays valid, such a program never meant what it said. No accepted program in the repository uses one: all
  102 tracked `.cave` files check as before.
- In a 20,000-file scratch corpus of earlier review and journey probes,
  every file that E0010 now rejects was already rejected. No file that
  checked before is rejected now.
- Revert: drop this commit. Nothing else depends on E0010.

## Not in this slice

- Two statements on one line without `;` (`let a = 1 let b = 2`) are still
  accepted. That is a wider parser question for the owner.

## Evidence

`a_number_glued_to_a_letter_is_rejected`:
- 11 rejected forms with their notes;
- `0xZZ` gets no note;
- a valid program using ranges, fields, `1_000` and `1.5e3` still runs.
