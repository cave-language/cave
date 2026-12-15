# ADR 0244: The last field of a struct declaration may omit its comma

- **Status:** Accepted by the owner 2026-12-14 (decided in the review of
  the overnight branch), for the next beta. Not in 0.1.0-beta.1.
- **Date:** 2026-12-14

## Context

The owner reproduced an inconsistency on both 063eef1 and c636c00:

```cave
struct A {
    a: i32          // E0100 "expected `,` after this field"
}
struct B {
    a: Option<i32>  // accepted
}
```

Automatic statement termination (`docs/spec/grammar.md`) inserts a `;`
after a line ending in `i32`, an identifier, but not after one ending in
`>`, which may continue an expression. The grammar's trailing comma is
optional, so `B` parsed, while in `A` the inserted `;` stood where `,` or
`}` was expected. A missing comma *between* fields is an error in both.

## Decision

- In a **struct declaration**, the comma after the last field is optional
  before `}`, including when `}` is on the next line. Both spellings are
  valid:

  ```cave
  struct P {
      x: i32,
      y: i32
  }
  struct Q {
      x: i32,
      y: Option<i32>,
  }
  ```

- Commas are still required **between** fields, on one line or across
  lines: `x: i32` followed by `y: i32` on the next line is one `E0100`
  with a certified fix inserting `,`. Its note now says "fields are
  separated by `,`, also across lines; only the last field may omit it".
- A typed `;` after the last field (`y: i32;`) keeps its error.
- **Scope.** Declarations only. Struct literals have their own grammar
  (expressions, where a line break ends a statement) and are unchanged:
  a multi-line literal still needs a comma after every field. Enum
  variant lists are unchanged as well.
- **Implementation.** The parser treats a `;` that the lexer inserted at a
  line end, followed by `}`, as the end of the field list
  (`final_field_line_end`). No AST, IR or backend change.

## Compatibility

Only programs that were rejected gain a meaning; no accepted program
changes. `cave fmt` changes only whitespace and keeps either spelling.

## Alternatives

- **Require the final comma everywhere**, including after `>`. Rejects
  `B`, which 0.1.0-beta.1 accepts; ruled out by the compatibility policy.
- **Change the lexer** to insert `;` after `>` at a line end. Changes
  expression parsing (`a >` then `b` on the next line) far beyond this
  case.
- **Extend the rule to struct literals and enums.** Not asked for; a
  literal is an expression and its own decision.
