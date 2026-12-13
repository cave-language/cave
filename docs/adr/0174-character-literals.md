# ADR 0174 — Character literals

**Status:** Adopted (2026-12-10), for owner review. Part of the owner's
request on the night of 2026-12-10 to bridge the gap to the beta. One
commit, revertible alone.

## Context

Byte-level parsing is the core of Cave's flagship workloads (CSV, logs,
headers, SMTP). Programs compared bytes against bare numbers: `b == 44`
for a comma, `push(out, 10)` for a newline. In beta journey 5 (2026-12-10)
both models listed the missing character literals among their friction
points; reviewers must look the numbers up, and a wrong number compiles.

## Decision

- `'c'` is **an integer literal whose value is one byte**. Between the
  quotes: one ASCII character other than `'`, `\` or a newline, or one
  escape from the string-literal set plus `\'`: `\n \t \r \0 \\ \' \"
  \xHH`.
- It is lexed to the same token as the decimal literal, so it is typed
  exactly like `97`: it takes `u8` against a byte (`b[i] == ','`,
  `push(out, '\n')`), `i64` against an `i64`, and `i32` by default. No new
  type, no new conversion rule, no backend change.
- A non-ASCII character (`'é'`), an empty literal, more than one character,
  an unknown escape or a missing closing quote is the new error `E0008`,
  reported once. The token is still an integer, so parsing continues.

## Alternatives

- **A `char` type (Unicode scalar), as in Rust.** Rejected for now. Cave's
  text is UTF-8 bytes (`str`, `bytes`, ADR 0015), and indexing yields
  `u8`; a 32-bit scalar type would need conversions at every comparison
  and invites the byte/character confusion the reference warns about.
  A later scalar type can use a different spelling.
- **`b'a'` byte literals, as in Rust.** The `b` prefix only distinguishes
  bytes from a `char` type Cave does not have. Plain quotes are shorter
  and familiar from C and Go, whose `'a'` is likewise a number.
- **Allowing `'é'` as its code point.** Rejected: its value would not fit
  a `u8` and it would not equal the bytes of `"é"`.

## Compatibility

`'` could not begin a token before (`E0001`), so no accepted program
changes meaning.

## Tests

- `character_literals_are_bytes`: comparisons against `u8` bytes, every
  escape, `push`, arithmetic (`c - 'a' + 'A'`), use as `i32` and `i64`,
  C backend and interpreter.
- `bad_character_literals_are_e0008_once`: empty, multi-character,
  non-ASCII, unknown escape, short `\x`, unterminated; one error each,
  and a later error in the file is still reported.
