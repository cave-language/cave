# ADR 0225: Warning E0207 for an expression statement whose value is unused

- **Status:** Adopted by the owner on 2026-12-12 as reviewed.
  Implemented on the development branch in its own commit; not in
  0.1.0-beta.1.
- **Date:** 2026-12-12

## Context

Cave has no implicit return: `if` and `match` are statements, and a
block does not yield its last expression. Rust and other languages do
the opposite. A program written with that habit compiles in Cave and
does the wrong thing silently:

```cave
fn fib(n: i32) -> i32 {
    if n < 2 {
        n                 // computed and dropped
    }
    return fib(n - 1) + fib(n - 2)
}
```

This `fib` recurses until the stack is exhausted. Compiler fuzzing found
it on 2026-12-12: a mutant that deleted one `return` passed `cave check`
with no diagnostic. A missed `=` (`x == 1` on its own line) is the same
kind of silent mistake.

The owner's rules apply. Valid programs keep their meaning, a note is
given only when it is certain, and Cave never reports zero errors for an
invalid program. These programs are valid. The language does not change,
so an error is ruled out, and a warning is the right level.

## Decision

- **E0207**, a warning. It applies to an expression statement built
  only from literals, names, unary and binary operators, fields, indexing
  and slicing, combined in any way.
  - Its value is the only point of such a statement. Its only possible
    effect is a trap (a bounds check, division by zero).
  - Not covered: a call, `?`, `&`, a dereference `*r`, a conversion
    `x as T`, and a struct or array literal. E0206 still covers a
    discarded `std::Result`.
- **Notes:**
  - for `==`: "`==` compares; to assign, write `=`";
  - for a statement that starts with `-` (`- b`, or `- b * c`, which
    parses as `(-b) * c`): if the line continues the one before, move
    the operator to the end of the previous line. `let x = a` followed by
    `- b` on the next line is two statements;
  - for a plain value (a name, field, index or literal) whose type is the
    function's non-unit return type, outside any loop: "Cave has no
    implicit return … write `return` before it". An operator expression
    does not get it, because a broken continuation is the likelier
    cause. Neither does a value in a loop, because `return` would end
    the loop;
  - otherwise none.
- **E0207 is reported only when the report has no errors.** Next to an
  error, such a statement is usually a fragment of the same broken line
  (the parser-repair tests write `p.x (5) missing`). This is a new
  `only_without_errors` flag on `Diagnostic`, applied by
  `Diagnostics::iter`, `into_vec` and `render_all`, so every output
  format agrees. It also applies when the error comes from a later stage,
  such as a borrow error. `len` and `is_empty` still count every
  diagnostic pushed, because they serve as positions for `split_off`.

## Consequences

- No program's meaning changes, and warnings never fail `check`,
  `build`, `run` or `test`.
- A program that has such a statement now prints a warning. One test's
  valid control program (`x !(false)`) now gets two E0207s; the test
  asserts that.
- JSON consumers see a third warning code.

## Tests

- `unused_value_warning` (e2e) covers the cases. It checks:
  - `fib`'s bare `n` gets the return note, and `x == 2` gets the
    assignment note;
  - a value of another type gets no note;
  - a call statement gets no warning;
  - a program with an error shows no E0207;
  - the program still runs.
- `macro_call_diagnostics_and_controls` expects the two warnings on
  `x !(false)`.
