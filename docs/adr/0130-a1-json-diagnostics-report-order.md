# ADR 0130 — A1: `check --json` keeps report order, and documents it

**Status:** Adopted (2026-12-08).

## Context

**The two outputs use different orders:**
- **Human output** is sorted by primary span: `Diagnostics::render` sorts by
  (start, end).
- **`check --json`** emits diagnostics in the order the checker reported
  them. INTERFACE.md promised no order.

**ADR 0129 made the difference visible.** It checks a literal operand after
the other operand. So in `9999999999 + nope`, the JSON lists E0200 (column
26) before E0302 (column 13). This was raised in review of ADR 0129, with
the suggestion to sort the JSON too.

**Sorting was implemented, and three existing tests failed.** They show why
report order matters. In `match e { A or B => print(1) }`:
- the parser reports E0100 first;
- recovery cuts `main` short, which causes E0306, "may finish without
  returning", anchored at `main`'s name and so *earlier* in the file.

Sorted, the JSON would list the cascade first. Report order follows the
phases (parse, then type check, then the later checks), so it puts the root
cause at `diagnostics[0]`. Agents (and these tests) rely on that. The JSON
repair test also relied on `diagnostics[0]` being the diagnostic with the
fix.

## Decision

**Keep report order in the JSON, and document it in INTERFACE.md:**
- parse errors come first, then type-checking, then the later ownership
  and borrow checks;
- the ownership and borrow checks run only when type checking finds no
  errors;
- an earlier phase's errors come before later phases', so a parse error
  comes before the errors it causes;
- within one phase, the order follows the checker (review wording);
- fix `diagnostics[0]` first, then re-check;
- the human output is sorted by position, so the two orders can differ.

**Rejected: sorting the JSON by position.** It would put cascades ahead of
their causes.

Within one phase, the order is the order of checking. ADR 0129 is an
example: a literal operand is checked after the other operand. That order
is deterministic, but not promised to be source order.

## Verification

Test `json_diagnostics_are_in_report_order`: for the `A or B` pattern, the
JSON lists E0100 before E0306. The three tests that failed under sorting
pass unchanged.
