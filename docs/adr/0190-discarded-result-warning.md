# ADR 0190 — A discarded `std::Result` is a warning (E0206)

**Status:** Adopted (2026-12-11), for owner review. This is a new
diagnostic. It is a warning, so every valid program still checks and runs.

## Context

A function signals failure through `std::Result`. In the 2026-12-11
mailstat journey, an agent discarded several fallible return values without
noticing, and the compiler said nothing. An ignored error is a silent
failure. That conflicts with "make costs, effects, and failure modes
visible".

## Decision

An expression statement whose value is an instance of canonical
`std::Result` is warning **E0206**: "this `std::Result<T, E>` is discarded,
so its error is ignored". The note says what to do instead:

- handle it with `match` or `?`;
- or ignore it on purpose with `let _ = ...`.

A move-only `Result` is already error E0509 (an owning value discarded), so
it does not get E0206 as well. Warnings do not count in `ok` or `errors`
and do not fail a check (INTERFACE.md).

## Not covered

- **Fallible functions that return `bool`.** This includes `fs::write_all`
  and `args::get`. Warning on every discarded `bool` would be noise, and
  Cave has no attribute to mark one function as must-use. Moving such
  functions to `Result` is a separate std decision.
- **A discarded `Option`.** This is not a warning, because absence is not
  an error.

## Tests

`discarded_result_is_a_warning` covers one warning at the right position,
the JSON severity, the run output, and silence for `let _`, `?`, `match`,
`Option` and `bool`.
