# ADR 0127 — A2: a "borrow it" note on E0300; a builtin-function table

**Status:** Adopted (2026-12-08).

## Context

An A2 evaluation (`docs/ai/evaluations.md`, 2026-12, config parser on
Haiku) used `Result`, `?` and its own error enum. It succeeded with one
compile error:

> E0300: expected `&str` for this argument, found `str`

The message carried no note. The agent rated it "partly": it names the
type, not the `&`. The `args` recipe's comment, `let path = to_str(buf) //
now safe to open/spawn with`, suggested passing `path` directly.

The agent also reported that the reference never gives the builtins'
signatures, and found by trial that `len` returns `i32`.

## Decision

1. **The note.** E0300 adds "this expects a reference: borrow the value by
   writing `&` before it" (`&mut` for `&mut T`). All of these must hold:
   - a reference `&T` or `&mut T` is expected;
   - the expression has exactly type `T`;
   - the expression is a place: a variable, field or element, read or
     moved.
   - It is given only for an argument or a `let` binding. For an assignment
     to a `var` reference, which is itself E0413, a borrow cannot help
     (review).
   - It is a note, not a fix, because whether the place may be borrowed
     mutably is decided later.
   - **In a generic call** a borrow written in the call is E0409, and a
     generic function cannot take `&mut` at all. So there the note says
     instead to bind the reference first (`let r = &x`, then pass `r`), or,
     for `&mut`, that a generic function cannot take one and to make it
     non-generic (reviews AE1, AF1).
2. **The recipe comment** reads "pass `&path`".
3. **A "Builtin functions" section** gives each builtin's call form,
   result and key behaviour, each checked, and is linked from the
   Start-here map. It covers `print`, `seq_new`, `push`, `pop`, `len`,
   `is_utf8`, `to_str` and `to_bytes`.

No rule changes.

## Verification

Test `reference_argument_gets_a_borrow_note` checks:
- the `&` note for a `str` variable passed to `&str`;
- the `&mut` note for a `[i32]` passed to `&mut [i32]`;
- that following both notes runs.
