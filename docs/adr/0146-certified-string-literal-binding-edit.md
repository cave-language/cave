# ADR 0146 — Certified edit: bind a string literal passed where `&str` is expected

**Status:** Adopted (2026-12-08).

## Context

The most frequent first compile error in the evaluations is a string
literal passed where `&str` is expected (`docs/ai/evaluations.md`: SQLite,
header parsing ×3, the domain report and others):
- `f("abc")` is E0300;
- `f(&"abc")` is E0315.

The note always gives the fix ("bind it first, e.g. `let s = "..."`,
then pass `&s`"), but the JSON interface offered `"fix": null`. The
owner's question 12 asked about machine-applicable fixes; the edit
schema, fingerprint and certification policy already exist (ADR 0086).

## Decision

For an E0300 or E0315 diagnostic whose primary span is exactly one
string-literal token, and which carries the shared-borrow literal note
(not the `&mut` one), attach a candidate fix with two edits:
1. **Insert** `let <name> = "<literal>"` at the start of the literal's
   line, with that line's indentation.
2. **Replace** the literal with `&<name>`. For E0315, `&"…"` is replaced
   as a whole.

**The name** is the first of `text`, `text2`, `text3`, … that occurs
nowhere in the file, as a plain substring, and is not used by another
fix in the same check. It therefore shadows nothing, and nothing else can
refer to it.

**The candidate is certified like every fix** (`validate_fixes`): it is
kept only if the edited program checks with no errors. That covers the
edit alone, or all offered edits together when each one alone removes its
own diagnostic.

## Why certification is enough here

- **A `let` is legal only as a statement.** An insertion that still
  checks clean is therefore at a statement boundary of a block, and the
  name is in scope at the use. Otherwise `&text` is an unknown name and
  the edit is withheld.
- **Insertions in the wrong place fail to check:**
  - `} else if f("a") {`: the `let` lands inside the previous block, and
    the name is out of scope at the use;
  - a continuation line of a multi-line call: a parse error;
  - a one-line function `fn g() -> i32 { return f("a") }`: a top-level
    `let`;
  - a `match` arm line: a parse error.
- **Moving the literal's construction to just before the statement**
  changes nothing observable. A literal is a pure value, the new binding
  is fresh, and it lives at least until the end of the statement that
  uses it.
  - In a `while` condition, the literal is built once instead of per
    iteration, with the same value. The binding is owning and is dropped
    at the end of its block.

## Amendment (review of 47b1726)

**A certified edit could turn literal text into code.** When the
literal's line starts inside a block comment, the inserted
`let text = "*/ print(12345) //"` sits in the comment, the literal's `*/`
closes it, and its text runs. The original call ends up commented out,
so the re-check passed.

- **The token-exact rule.** The candidate is now kept only if the edited
  file lexes to exactly the original tokens, with `let <name> = <lit>`
  and a statement end inserted before the line's first token, and the
  literal (or `&` and the literal) replaced by `&<name>`. Any change of
  lexical context fails this, and the edit is withheld.
- **Offered fixes are certified as a set.** `validate_fixes` re-checks
  every set of more than one offered fix as a whole. Identical edits
  across fixes count once. A set that does not re-check clean is cut down
  to its first fix that is certain alone, or to none.
- **A fully determined application order,** shared by `recheck` and
  INTERFACE.md: start descending, then end descending, then report
  position descending. Same-start cases are then unambiguous:
  - two literals on one line: the earlier binding comes first;
  - a zero-indent `let` that also gets the E0202 `var` edit: the
    replacement is applied before the insertion.

  An agent applying the documented order gets exactly the certified
  text, so "apply every offered fix in one pass" holds.
- **CRLF.** The inserted line ends like the line it precedes.
- **Tests:**
  - the two comment attacks;
  - two literals on one line, and zero indentation with the `var` edit,
    both applied in the documented order and run;
  - CRLF;
  - `offered_fixes_are_certified_together` (duplicate E0202 edits).

## Alternatives

- **Accept a literal where `&str` is expected:** a language change to
  temporary lifetimes (ADR 0007), and owner question 10. Not taken.
- **Insert at the enclosing statement's start found from the AST:** more
  precise (it would cover `match` arms and `else if` by rewriting
  further), but it needs statement spans threaded to the CLI. The
  line-start rule is simpler, and certification makes it safe.

## Consequences

- **`fix` is non-null for these diagnostics** where certified. The
  capabilities `repair_candidates.supported` string and INTERFACE.md
  list the new kind. Nothing else in the schema changes.
- **Test:** `string_literal_argument_gets_certified_binding_edit`.
  - **Offered:** four edits (a plain argument, `&"…"`, a `while`
    condition with an escape, an `if` condition, and an existing `text`
    name). Applying them all gives a program that checks clean and runs
    with the same result.
  - **Withheld:** a one-line function, `else if`, a multi-line call, a
    `match` arm, and `&mut "x"`.
