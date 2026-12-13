# ADR 0118 — A2: E0602 says when an item is private; a note for `to_bytes("…")`

**Status:** Adopted (2026-12-08).

## Context

An A2 evaluation (`docs/ai/evaluations.md`, 2026-12, three modules) gave a
fresh agent on Sonnet a task: write a three-module program. It succeeded,
printing 1450 and rejecting a private helper as required. It reported the
following.
- **E0602 said only "module `money` has no public item `double_it`".**
  That reads the same whether the item is missing or merely not `pub`.
  `explain E0602` covers both cases, and only `--inspect` said which.
- **`to_bytes("a")` gave the generic E0315 with no note.** The
  string-literal note of ADR 0110 covers `&"…"` and `&str` arguments, but
  not the move-a-binding conversions.
- **The reference did not say whether struct fields are visible across
  modules.**

## Decision

1. **The private-item note.** E0602 carries a note when the item exists
   in that module but is not `pub`, both for a qualified reference and for
   a `use`: "`X` is defined in module `m` but is not declared `pub`; only
   `pub` items can be used from another module".
   - A missing item gets no note.
   - A `use` of the module's *own* private item gets "`X` is this module's
     own item: it is in scope without a `use`" instead. The `use` site
     rejects it, but the "another module" wording would be false there.
     (Review of ee44b67.)
   - It is a note, not a fix: making an item `pub` widens a module's API,
     which is the author's decision.
2. **The `to_bytes` literal note.** `to_bytes` with a string-literal
   argument reports the same E0315, with the note "`to_bytes` converts a
   binding by moving it, and a string literal is a temporary value: bind it
   first, e.g. `let s = "..."`, then `to_bytes(s)`".
   - This applies only where a `str` is wanted. `to_str` and
     `file_release` share the argument check, but a bound literal would
     still have the wrong type for them, so they keep the plain error.
3. **Docs.** The Modules section states two rules:
   - visibility is per item;
   - fields have no visibility of their own, so another module can read a
     `pub` struct's fields and build it with a literal.

## Follow-up: no E0200 cascade after a rejected function `use` (2026-12-08)

`use m::hidden` followed by `hidden()` used to report E0200 for every
call, after the E0602. The linker now binds a rejected `use` of an
*existing function* anyway, as error recovery.
- **What it changes.** Its calls resolve and are checked normally. The
  only error is the E0602, and a real error in a call (wrong argument
  count) is still reported.
- **What stays the same.**
  - The program remains invalid, because E0602 is an error.
  - A name already declared in the module, or named by any other `use`
    in it (before or after), is not bound. Otherwise a later valid `use`
    of the same name would get a false E0603 (review R1, tested).
- **Structs and enums are not bound.** Binding them would change how
  `X::Y` paths resolve. `workspace_graph_reports_loaded_modules_and_bindings`
  pins one such case: with a private enum `tls`, the path `tls::A()` must
  still bind to the module's own `fn A`. Those cases keep their follow-on
  errors.

## Verification

Test `private_item_and_to_bytes_literal_notes` covers:
- the note for a qualified call and for a `use`;
- no note for a missing item;
- cross-module field use runs;
- the `to_bytes` note, no note for `to_str`, and that the bound form checks.
