# ADR 0112 — A2: a note for `break`/`continue`, and a checked read-loop example

**Status:** Adopted (2026-12-08).

## Context

An A2 evaluation (`docs/ai/evaluations.md`, 2026-12, `fs`) gave a fresh
agent on Sonnet a task: count a file's lines and words with the built-in
`fs` module, using only the docs and the compiler's queries.
- Its only compile error was `E0200 undefined name `break``. Cave has no
  `break` or `continue`, but neither the diagnostic nor the reference's
  "Not yet implemented" list said so.
- The agent also found that nothing showed how to size the buffer that
  `fs::read_file` fills (it reads up to `len(buf)` bytes), or a read loop
  that runs to end of file.

## Decision

1. **The note.** E0200 for an undefined name `break` or `continue` carries
   the note "Cave has no `break`; control a `while` loop with a flag in its
   condition, e.g. `var done = false` and `while !done { ... }`". For
   `continue` it reads "Cave has no `continue`; put the rest of the loop
   body in an `if`, e.g. `if !skip { ... }`, and still advance the loop
   counter". The same note is on E0200 for a call written `break()` or
   `continue()`. (Review of 7e36af8.)
   - It is a note, not a fix.
   - These stay ordinary names. A binding called `break` is unaffected, so
     valid programs keep their meaning.
2. **Docs.**
   - The reference's "Not yet implemented" list names `break` and
     `continue`.
   - The cross-language table gains the row.
   - A new "Reading a whole file" section gives a complete program: a
     zero-filled 4096-byte buffer, a loop until `read_file` returns 0, and
     exit 1 on a failed open or read.
3. **The example is tested.** A test extracts the code block from the
   reference, then runs it on a 10000-byte file (so it reads several
   chunks) and on a missing file. This is the first reference example the
   suite executes.

## Not in this slice

- **Making `break` and `continue` statements.** That is a grammar and
  semantics change: loop exits, cleanup of loop-scoped owners, and the
  borrow dataflow at loop exits. It needs its own ADR.
- **A public `std` helper for a zeroed buffer.** `std/digest.cave` and
  `std/password.cave` each have a private `zeroed`. Adding one to the
  public API is a separate decision.
- **Executing every reference example.** Only this one is executed.

## Verification

- `break_and_continue_get_a_note`: both words; no note for another name;
  a binding named `break` checks.
- `reference_read_whole_file_example_runs`: prints `10000` and exits 0,
  and exits 1 with no file.
