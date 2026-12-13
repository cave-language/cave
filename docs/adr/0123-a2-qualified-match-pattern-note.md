# ADR 0123 — A2: a qualified `match` pattern gets one error with a note, and parsing recovers

**Status:** Adopted (2026-12-08).

## Context

An A2 evaluation (`docs/ai/evaluations.md`, 2026-12, generics on Haiku) had
a fresh agent write `match last(ra) { Option::Some(v) => ... }`. A `match`
pattern names the variant alone (ADR 0018), but construction is always
qualified, so the qualified pattern is a natural guess.

The parser expected `=>` after the first identifier. It reported "expected
`=>` after a match pattern, found `::`", with no note, then lost its place.
For two qualified arms the compiler reported six errors, including:
- E0101 "expected an item" at the next statement;
- E0705 for `None`;
- a false E0306 "`main` may finish without returning".

The agent called the follow-on errors misleading.

## Decision

The grammar is unchanged: a qualified pattern is still an error. The
parser now:
- reads the whole `A::B::C` path;
- reports one E0100 over it: "a match pattern names the variant alone,
  found `Option::Some`";
- adds the note "write `Some` here, without the enum's name". A first
  version added "the subject's type already says which enum it is". That
  is false when the subject is not an enum (E0700), so it was removed after
  review.
- carries on parsing the arm from the last segment.

The rest of the `match` and the function parse normally. Each qualified
arm gives exactly one error, and nothing else is reported for it.

The reference states the pattern rule next to the construction rule.

Accepting qualified patterns would be a grammar change, with a second
spelling of one idiom (CLAUDE.md §4.1); this ADR does not make it.

## Verification

Test `qualified_match_pattern_gets_one_error_and_a_note`:
- two qualified arms give exactly two E0100s, each with its note;
- there is no E0101, E0306 or E0705;
- the same program with bare patterns runs.
