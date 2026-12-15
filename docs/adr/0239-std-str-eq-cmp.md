# ADR 0239: `std::str_eq` and `std::str_cmp`

- **Status:** Accepted by the owner 2026-12-14, for the next beta. Not
  in 0.1.0-beta.1.
- **Date:** 2026-12-14

## Context

`==`, `!=` and the orderings compare only integers and `bool` (and `f64`
where documented); text is compared through `std`. `std` had
`bytes_eq`, `bytes_cmp` and `bytes_eq_str`, but nothing for two `str`
values. A program had to copy one side with `std::bytes_from_str` into a
`bytes` binding and then call `bytes_eq_str`: an allocation and two
statements for `verb == "HELO"`, the most common comparison in protocol
code (SMTP commands, HTTP methods, configuration keys). E0309 on two
`str` gave no note.

## Decision

- Add, written in Cave in `std/std.cave`:
  - `pub fn str_eq(a: &str, b: &str) -> bool`: equal length and bytes.
  - `pub fn str_cmp(a: &str, b: &str) -> i32`: -1, 0 or 1 in ascending
    unsigned byte order, a proper prefix first, exactly as `bytes_cmp`.
    For UTF-8 this is code-point order; it is not a locale collation.
  Both borrow, copy nothing, run in linear time and are not
  constant-time (not for secrets), like `bytes_eq_str`.
- E0309 on two `str` operands (`str` or `&str`/`&mut str`) gets a note
  naming the call, when every operand can be written again exactly: a
  plain name (`&a`, or `p` when `p` is already a reference) or a string
  literal of printable ASCII without `"` or `\`. `==` gives
  `std::str_eq(...)`, `!=` gives `!std::str_eq(...)`, and an ordering
  `op` gives `std::str_cmp(...) op 0`. No note in a generic instantiation
  (as for bytes, the advice would break the other instances) or for any
  other operand (a call, an escaped literal).
- The note translates the comparison; it does not promise the program
  then compiles. If the original also uses a moved value or conflicts
  with a borrow, the translated call reports that error (the `bytes`
  note behaves the same).
- The language does not change: `==` on `str` stays E0309.

## Consequences

- `if std::str_eq(verb, "HELO")` replaces a copy and two statements.
- Adding a `pub fn` to `std` cannot break a program: `std` has no glob
  import, so a program's own `str_eq` is unaffected unless it imports
  `std::str_eq` too.
- `docs/spec` is owner territory and is updated on adoption.

## Alternatives

- **Make `==` compare `str` by content.** Simpler to write, but it hides
  a linear-time loop behind an operator that is otherwise constant-time,
  and raises the same question for `bytes` and sequences. That is a
  language change for the owner; this ADR does not preclude it.
- **A `str` to `&[u8]` view, then `bytes_eq`.** Useful on its own, but
  a view is a new borrow form with its own design; two functions close
  the gap now.

## Review

An independent review of 565ddb7 approved it. It ran each note's
suggested call for `let`/`var` locals, `str`, `&str` and `&mut str`
parameters, two literals, `{` and `%` in literals, `&&` and a local named
`std`; it confirmed no note for struct fields, non-ASCII literals and
generic bodies, and `"fix": null` in JSON. Its two nits (state that the
note translates rather than guarantees; the helper's doc comment) are
addressed.

## Verification

- e2e `std_str_eq_and_cmp`: all pairs of 14 strings (empty, prefixes,
  case, a non-ASCII letter, embedded NUL) against Rust's byte comparison,
  natively, in the interpreter and under sanitizers; the E0309 note for
  `==`, `!=`, `<`, `>=`, a `&str` parameter and literals, one error
  each, and each noted call runs; no note for an escaped literal or a
  call operand.
