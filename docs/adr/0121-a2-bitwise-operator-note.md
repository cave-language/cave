# ADR 0121 — A2: a note for bitwise and shift operators

**Status:** Adopted (2026-12-08).

## Context

An A2 evaluation (`docs/ai/evaluations.md`, 2026-12, `caps`) gave a fresh
agent on Sonnet a byte-processing task: upper-case ASCII letters and count
vowels per argument. It succeeded. Its only compile errors came from
writing `c | 32` to fold case.
- **The error said only "unexpected character `|`" (E0001),** followed by
  an E0100 cascade.
- **Nothing said that Cave has no bitwise operators,** and the reference
  never said so either. Its precedence list simply leaves them out.

Probes confirm that Cave has none of `|`, `^`, `~`, binary `&`, `<<` and
`>>`.
- `|`, `^` and `~` are E0001 in the lexer.
- `<<` and `>>` are E0100 ("expected an expression, found `<`").
- `a & 3` is E0409, a misplaced reference.

## Decision

1. **The note.** One note text, `BITWISE_NOTE` in `cave-syntax`: "Cave has
   no bitwise or shift operators (…); use arithmetic instead; for a
   nonnegative `x`: `x * 2` for `x << 1`, `x / 2` for `x >> 1`, `x % 2` for
   `x & 1`".
   - The replacements are stated only for nonnegative `x`, because `/`
     truncates while an arithmetic shift floors.
2. **Where the note appears.**
   - **The lexer** attaches it to E0001 for `|`, `^` and `~`.
   - **The parser** attaches it to E0100 when the unexpected token is `<`
     or `>`, directly after the same symbol with no space between, which
     is how `<<` and `>>` lex. A spaced `< <` gets no note.
   - It also attaches it to `<=` or `>=` directly after `<` or `>` of the
     same direction, which is how `<<=` and `>>=` lex. (Review of
     0b43c33.)
3. **The reference** states the rule under Expressions, with:
   - the error codes;
   - the `a & 3` E0409 caveat;
   - the ASCII-case arithmetic.
   It also lists bitwise operators under "Not yet implemented".

## Follow-up: binary `&` (2026-12-08)

`a & 3` used to be E0409 ("a reference may only be created in a `let`
binding…"). The reason is that Cave allows two statements on one line, so
the statement ended after `a` and `& 3` began a new one.
- **The new error.** The parser now reports a statement that begins with
  `&` directly after another statement on the same line as E0100:
  "expected the end of the statement, found `&`; a statement cannot begin
  with a borrow".
  - The note opens "if `&` was meant as a bitwise and:", followed by the
    same note text. The wording also fits a stray borrow, such as
    `if c { return } &x`.
- **Recovery.** The parser then skips only the rest of that statement: to
  the next terminator (`;`, or the implicit one at a line end), or to the
  `}` closing the block. Brackets on the way are skipped whole. The
  following statements are parsed and checked normally.
  - The first version reused the general recovery, which skipped to the
    next keyword-led statement. That hid real errors on the following
    lines, and produced false ones in a following `match`. Review R1
    caught this.
- **Why this can't reject a valid program.** An expression statement
  beginning with a borrow is always invalid (E0409). A borrow at the start
  of a new line follows an implicit terminator, so it is not affected.
- **The same-line rule itself is not changed.** Several hundred existing
  tests and Quarry use it in one-line blocks, for example `{ print(1)
  return 0 }`.

## Verification

Test `bitwise_operators_get_a_note` covers:
- the note and code for each of `|`, `^`, `~`, `<<`, `>>`;
- no note for a spaced `< <`.
