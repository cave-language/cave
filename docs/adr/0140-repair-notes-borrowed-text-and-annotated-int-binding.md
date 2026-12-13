# ADR 0140 — Repair notes: borrowed text to `to_bytes`, and an annotated integer binding

**Status:** Adopted (2026-12-08).

## Context

A JSON-driven repair evaluation (`docs/ai/evaluations.md`, 2026-12) gave
a fresh agent a broken program, with only `check --format=json` to work
from. It repaired everything in two checks, but rated two diagnostics
"partly":

1. **`to_bytes(*text)` with `text: &str`** gave E0405 "`to_bytes` must be
   given a whole variable to move", with no note. Borrowed text cannot be
   moved. The copy pattern, a fresh buffer plus `std::append_str`, was
   only in the reference.
2. **`let total: i64 = len(lines)`** gave E0300 "expected `i64` for this
   binding, found `i32`", with no note. That left the agent guessing
   which side to change. ADR 0134 covers only *unannotated* locals.

## Decision

1. **A note on the borrowed-text E0405.** For `to_bytes` only (where a
   `str` is wanted), when the argument is a dereference with no
   projection, E0405 gets the note "`*text` is borrowed text, which
   `to_bytes` cannot take; to copy it into a new buffer, write
   `var b: bytes = seq_new()`, then `std::append_str(&mut b, text)`".
   - It uses the name when the argument is `*name`, and `r` otherwise.
   - Behind `&mut str`, the suggested argument is the shared reborrow
     `&*text`, since `append_str` takes `&str` and an exclusive reference
     cannot be passed there (review AO1).
   - `to_str` on borrowed bytes gets no note: a copy would need UTF-8
     validation, so there is no single certain fix.
2. **A note on an annotated integer binding.** For an E0300 in the
   binding context (`let x: T = e`) between two integer types, the note
   is "the initializer has type `G`: convert it with `as T`, or declare
   the binding as `G`".
   - When `as T` narrows, it adds "(it traps at run time if the value
     does not fit)", since `as` traps on out-of-range narrowing (ADR
     0029).
   - When the initializer is an operator expression, it says "wrap it in
     parentheses and convert it: `(…) as T`", because `as` binds tighter
     than `+`.

Messages and codes are unchanged. Both notes offer options, not a fix.
Every option is checked to compile.

## Consequences

- No program changes meaning.
- Test: `repair_notes_for_borrowed_text_and_annotated_integer_binding`.
