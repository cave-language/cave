# ADR 0221 — A note naming the nearest library item or builtin

**Status:** Adopted (2026-12-11). This is a diagnostic note only: no
program's meaning or acceptance changes (ADR 0169, compatibility rule 3).

## Context

The 0.1.0-beta.1 release notes list a known gap: a misspelled library
item gets no "did you mean". Two cases are affected:

- `std::apend_str(..)` and `use std::Mapp` are E0602, "module `std` has
  no public item …", with no note.
- A bare `lenn(x)` is E0200, also with no note.

A model then searches the reference or guesses. The compiler already
gives such a note for a mistyped command-line option (`--relase`). That
note names the one option within two edits, and stays silent on a tie.

The owner's ruling for notes applies: a fix or note only when certain.
"`std` has a public item `append_str`, one edit from `apend_str`" is a
fact about `std`, not a claim about what the author meant. That is the
same footing as the option note.

## Decision

The nearest-name rule moves from `cave-cli` into `cave-diagnostics`
(`nearest_name`), and the option note uses it unchanged. A name counts
as near only under all three conditions:

- it is 1 or 2 edits (Levenshtein, in characters) away;
- the distance is at most a third of the misspelled name's length;
- no other candidate is as near.

Otherwise there is no note.

- **E0602, item missing:** this covers a qualified path (`m::name`) or a
  `use m::name` whose module exists but has no item of that name. When
  no other E0602 note applies, the note is "module `m` has a public item
  `near`, one edit from `name`". The candidates are the module's
  **public** items of the kind the position needs: functions for a call,
  structs and enums for a type, any kind for a `use`. A `use` of the
  module's own item gets no such note, since it is always rejected.
- **E0200, bare call:** this covers an undefined call with no `::` and
  no other note. The note names the nearest builtin function or public
  `std` function. The program's own function names are candidates too,
  but are never named. So no note appears when one of them is as near or
  nearer, shadows the builtin (`pop`, `swap`) or would collide with the
  suggested `use`:
  - "`len` is a builtin function, one edit from `lenn`";
  - "module `std` has a public function `append_str`, one edit from
    `apend_str`: call it as `std::append_str(...)`, or as
    `append_str(...)` after `use std::append_str`".

  Builtins and `std` resolve from every module, so the advice is true
  wherever the call is. The wording also stays true when the program
  already has that `use`; a second identical `use` would be an error.
- **E0311, bare type name:** an unknown type with no `::` names the
  nearest built-in type or public `std` struct or enum. As for calls, the
  program's own types and the type parameters in scope count as
  candidates but are never named. For example,
  "`str` is a built-in type, one edit from `sttr`", or "module `std` has
  a public type `Option`, two edits from `Optoin`: write `std::Option`,
  or `Option` after `use std::Option`".

## Not covered

- **A misspelled call to the program's own function** (`helpr` for
  `helper`). Which bare names are callable depends on the calling
  module, and the type checker does not track that after linking. A
  note there could name a function the caller cannot reach.
- **The program's own types** (`Pont` for `Point`), for the same
  reason as its own functions.
- **Misspelled variables and fields.** These are not covered yet.
- **Another language's type that Cave lacks** (`f32`, `u32`, `usize`,
  `char`, `String` and the like). The nearest Cave type is a different
  kind of number or text.

Review BN (2026-12-11) found that the first version called a private item
"public", offered a struct for a call, and named a builtin that the
program shadows. Review BO found an enum offered for a struct literal,
and a `std` note for a type in a module that does not exist. Each of
those cases now gives no note, and test `nearest_note_is_never_false`
keeps it that way.

## Consequences

- A struct literal or type in a module that does not resolve (E0601)
  keeps its written path in the error that follows: `unknown type
  \`nomod::T\`` (E0311) and `unknown struct \`nomod::S\`` (E0323),
  where they used to show the bare name. `nomod::i32` is now also E0311,
  where before it silently became `i32` after the E0601.

- Diagnostics gain notes. Codes, messages and acceptance are unchanged.
  `--json` carries the note in `notes`.
- Tests `nearest_library_item_note`, `nearest_type_note` and
  `nearest_note_is_never_false` cover all three errors, `--json`, a local
  misspelling, a distant name, and the note count. A unit test covers
  ties and the length bound.
