# ADR 0113 — A2: a note for a field of a sequence element, and a fuller E0315 explanation

**Status:** Adopted (2026-12-08).

## Context

An A2 evaluation (`docs/ai/evaluations.md`, 2026-12, CSV) gave a fresh
agent on Sonnet a task: parse a CSV file into a `[Row]` sequence of owning
structs, using only the docs and the compiler's queries. Its one compile
error was:

    error[E0315]: a sequence element cannot be borrowed or projected; use `s[i]` to read or `s[i] = v` to write
      let s = rows[i].score

- **The advice was wrong for this case.** Reading an owning element by
  value is the indexed move that E0315 also rejects. The way that works is
  to borrow the element (ADR 0039): `let r = &rows[i]`, then `r.score`. The
  agent found that in the reference, not in the diagnostic.
- **`cave explain E0315` described a different meaning:** "not an
  assignable place".

## Decision

1. **The note.** When the sequence's element type is a struct, this E0315
   carries the note: "to use a field of a struct element, borrow the element
   first: `let r = &s[i]` then `r.field`, or `let w = &mut s[i]` then
   `w.field = v`".
   - It applies to copyable and owning structs alike, for reads and writes.
   - It is a note, not a fix. The repair adds a statement, and the borrow's
     lexical scope may need a block to avoid a conflicting later borrow.
2. **The explanation.** The E0315 text now covers every way the code is
   used: the expression cannot be assigned, borrowed, or projected because
   it is not a place, or because it is a place this version does not allow
   (a sequence element, where you borrow it with `&s[i]` first, or a `str`
   byte).

## Follow-up: a worked example (2026-12-08)

The CSV evaluation also asked for a worked "parse into `[Struct]`" example.
The language reference now has "Parsing lines into a sequence of structs",
a complete program that shows:
- pushing an owning struct through `&mut [Row]`;
- reading the elements back through `&rows[i]`;
- matching an `Option` without a `use`.

Test `reference_struct_sequence_example_runs` extracts it from the doc and
runs it (output `2`, `165`). Both executed doc examples now share one
extractor, which requires the heading to be unique and the block to sit
inside that section.

## Not in this slice

- **Allowing `rows[i].field` directly.** A field read through a sequence
  index would need the element-reference rules of ADR 0039 extended to
  projections. That is a semantic change needing its own ADR.
- **Splitting E0315 into several codes.** Codes are stable and never
  recycled, and the split needs a design across the place checker.

## Verification

Test `struct_element_projection_gets_a_note`:
- read and write forms get the note;
- a non-struct element gets none;
- following the note with scoped `&mut` then `&` borrows runs and prints
  the written value.
