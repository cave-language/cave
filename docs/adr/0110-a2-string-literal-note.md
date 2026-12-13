# ADR 0110 — A2: a note for a string literal where `&str` is wanted

**Status:** Adopted (2026-12-07).

## Context

An A2 evaluation (`docs/ai/evaluations.md`, 2026-12) gave a fresh agent on
Sonnet a task with the built-in `sqlite` module, using only the docs and
the compiler's queries. Its only compile errors were nine E0300s:
`expected &str for this argument, found str`, from calls like
`sqlite::open("people.db")`.
- The message named the types but not the idiom.
- `cave explain E0300` gave one generic sentence.
- The agent found the fix (bind the literal, then pass `&s`) in the
  language reference's `fs` examples.

`f(&"text")` fails the same way, as E0315 ("not a place").

## Decision

Both diagnostics now carry the same note when the offending expression is a
string literal: "a string literal is an owning `str` value, not a reference
or a place: bind it first, e.g. `let s = "..."`, then pass `&s`".
- **E0300:** in `expect_ty`, when the found expression is a string literal
  of type `str` and the wanted type is `&str`.
- **E0315:** only when the string literal is the direct operand of a
  borrow. `&"text"` gets the note above. `&mut "text"` gets "bind it to a
  mutable variable first, e.g. `var s = "..."`, then pass `&mut s`". A
  literal used as an assignment target (`"a" = …`) or an index base
  (`"abc"[0]`, `&"abc"[0]`) gets no note, because the advice would not
  apply there. (Review of 24df116.)

**A note, not a fix.** The repair adds a statement before the call, and the
binding's name is the author's choice. The JSON `fix` stays null, as the
owner's ruling requires when a repair is not certain.

The language reference's "Coming from Rust, Go, Python or C" table gains a
row for this.

## Alternatives

**Accept `f("text")` for `&str` (an implicit borrow of a temporary).**
Rejected for this slice. It would change the language's ownership surface:
a temporary `str` would be created and dropped around the call. That needs
its own ADR on temporaries and cleanup order.

## Verification

Test `string_literal_for_str_ref_gets_a_note` covers:
- the note on E0300 and on E0315 in JSON, with `fix` null;
- no note when the argument is not a literal (`f(1)`);
- `&mut "a"` gets the `var`/`&mut` wording, and following it checks;
- no note for `"a" = "b"`, `"abc"[0]` or `&"abc"[0]`;
- the bound form checks.
