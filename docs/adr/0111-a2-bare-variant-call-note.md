# ADR 0111 — A2: a note for a bare `Ok(..)`, `Err(..)` or `Some(..)` call

**Status:** Adopted (2026-12-08).

## Context

While documenting when `use std::Result` is needed (from the A2 sqlite
evaluation), a probe showed that Rust's habit `return Ok(1)` fails with
`E0200 call to undefined function `Ok``. That message gives no hint that
Cave constructs variants through the enum path, `Result::Ok(1)`, after
`use std::Result`.

## Decision

E0200 for a call to the undefined name `Ok`, `Err` or `Some` carries a
note: "`Ok` is a variant of `std::Result`, not a function: with `use
std::Result`, write `Result::Ok(...)`". The same wording is used for `Err`,
and for `Some` with `std::Option`.

It is a note, not a fix. The note is attached only when E0200 is reported
for that name, so a program with its own function `Ok` is unaffected.
`None` is not a call and is not covered here.

**No note when the program has the variant.** If any non-`std` enum in the
check declares a variant with that name, the note is left out, because
`E::Ok(...)` may be what was meant. (Review of 8bc29e8.)

## Verification

Test `bare_std_variant_call_gets_a_note` covers:
- all three names;
- no note for another undefined name, nor when a program enum declares
  `Ok`;
- the `Result::Ok` / `Option::Some` forms check.

The language reference states when the `use` is needed.
