# ADR 0223: `proc::arg_append` takes a slice

- **Status:** Adopted by the owner on 2026-12-12 as reviewed.
  Implemented on the development branch in its own commit; not in
  0.1.0-beta.1.
- **Date:** 2026-12-12

## Context

`proc::arg_append(buf: &mut bytes, arg: &bytes) -> bool` appends one
argument to a packed argv buffer. A program that splits a command line
into words holds each word as a range of a larger buffer, but a slice
(`line[s:e]`, type `&[u8]`) is not a `&bytes`. So each word had to be
copied into a fresh buffer before it could be appended.

In beta journey 27 (`runall`, 2026-12-12) Sonnet reported this, per its
report, and the assessor's reference solution did the same copy.

## Decision

The parameter becomes `arg: &[u8]`. The body only reads `len(arg)` and
`arg[i]`, which a slice supports.

## Compatibility

- Every existing call still compiles with the same meaning: a `&bytes`
  argument is accepted where `&[u8]` is expected, as for
  `fs::write_all` and `std::append_byte_slice`.
- Programs that pass a slice, which were rejected (E0300), are now
  accepted.
- No other `proc` function changes. `spawn_wait`'s `path` stays `&str`.

## Tests

- The existing `proc` tests and Quarry's `push_arg` helper, which pass
  `&bytes`, are unchanged.
- `arg_append_takes_a_slice` (e2e) appends two slices of one buffer and
  a whole buffer, runs `/bin/echo` with them, and checks the output.
