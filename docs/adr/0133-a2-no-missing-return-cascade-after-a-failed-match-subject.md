# ADR 0133 — A2: no "may finish without returning" after a failed `match` subject

**Status:** Adopted (2026-12-08).

## Context

When a `match` subject fails to check, `check_match` skips the arms and
returns an error statement. This happens when the subject is an error (an
undefined name, or ADR 0132's three-part path) or is not an enum (E0700).
Return analysis then treats the `match` as not returning. So a function
whose every path returns inside the `match` also got E0306, "function
`main` may finish without returning a value of type `i32`".

That is a cascade, anchored at the function name, *before* the real error.
It was flagged in two reviews (ADR 0132) and predates this session: on
the earlier compiler, `match nope { … }` did the same.

## Decision

**Sema keeps a flag, `match_subject_failed`**, for the function body being
checked:
- `check_match` sets it when the subject is `Ty::Error` or not an enum;
- the flag is saved and restored around each body, because a generic
  instance may be checked while another body is in progress;
- E0306 is not reported for a function whose flag is set.

**Never zero errors.** The flag is set only on a path that has already
reported an error, or whose subject error was reported by the expression
check. So the function is already invalid.

**A genuine missing return** in that function shows on the next `check`,
once the subject is fixed. This matches ADR 0130's "fix `diagnostics[0]`
first, then re-check". Other functions are unaffected.

## Verification

Test `failed_match_subject_does_not_add_a_missing_return`:
- an undefined subject, and an `i32` subject (E0700): no E0306 for
  `main`;
- a separate `fn g` missing its return still gets E0306;
- a `main` with a genuine missing return and no `match` still gets it.
