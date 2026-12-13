# ADR 0108 — A2: doc comments in `--inspect`

**Status:** Adopted (2026-12-07).

## Context

In the A2 multi-module evaluation (`docs/ai/evaluations.md`, 2026-12), the
agent had the right signatures but no way to learn what values mean:
- that `money::usd()` is the ISO 4217 code;
- that `cents` is minor units.

It inferred both from names. The library had `///` comments saying so, but
`--inspect` reported signatures only.

## Decision

`--inspect` output gains a `doc` field on:
- a single function;
- a single struct or enum;
- each function, struct and enum of a module listing.

**What counts.** The value is the contiguous `///` lines directly above the
line of the declaration's name, each without `///` and one following space, joined with
`\n`. A trailing `\r` is dropped. Otherwise it is `null`. It is not a doc
comment if:
- it uses `////`;
- a blank line separates it from the declaration;
- a non-comment line separates it from the declaration.

**How it is read.** From the source text, not the parser, which still treats
comments as trivia. The value is exactly what the author wrote.

**Rendering.**
- JSON escapes it like every other string.
- Human output prints each line as `doc …` with `render_untrusted`, so
  control and bidirectional characters are escaped.

**Compatibility.** The field is additive. `INSPECT_SCHEMA_VERSION` stays 2,
as with the earlier additive `type_params`.

## Amendment: review (G2, G3)

- **The header must start on the name's line.** A doc is reported only when
  the declaration starts on that line: the text before the name begins with
  `pub`. Otherwise it is `null`. Before this rule:
  - `pub fn` on one line and `inner()` on the next, with a `///` between,
    reported that stray comment;
  - `*/ pub fn blk()` reported a `///` line from inside the block comment.
- **Known limit.** A header split across lines (`pub fn`, then the name on
  the next line) loses its real doc comment, which is reported as `null`.
  This is conservative: no doc rather than a wrong one. Lexer comment spans
  would remove the limit.
- **Contrived case.** A block comment ending directly above a `pub`
  declaration, with `///` lines inside it, is still read as a doc comment.

## Not in this slice

`--export` manifests, `--context` bundles, search indexes and `api-diff` are
unchanged. Their manifests are validated strictly and fingerprinted, so
adding `doc` there is a schema decision with its own review.

## Safety

A doc comment is untrusted, author-written data, not a verified contract.
INTERFACE.md says so in the field description.

## Verification

Test `inspect_reports_doc_comments` covers:
- a two-line doc that keeps the second line's extra indent;
- `////`, a blank-line gap and an undocumented enum, all `null`;
- JSON escaping of a quote and ESC, and removal of CR;
- human output escaping ESC.
