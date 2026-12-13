# ADR 0145 — `cave analyze`: loans carry `referent_named` (schema v8)

**Status:** Adopted (2026-12-08).

## Context

Borrow diagnostics name struct fields: "cannot grow `ix.words`"
(594edaa). `cave analyze`'s loan `referent` keeps the positional form,
`` `ix.f0` ``, so its machine output did not change. An agent reading
both could not line up a diagnostic's place with the analysis loan. The
reviewer of 594edaa suggested an additive field.

## Decision

- **Each loan in `cave analyze --json` gains `referent_named`:** the same
  place, rendered as diagnostics render it (`` `p.x` ``,
  `` `w.ps[2].y` ``). It falls back to `.fN` where the type is unknown.
- **`referent` is unchanged.**
- **The schema bumps to v8.** The existing comment says "Bump on
  incompatible changes", but v7 was bumped for an additive optional
  object, and this follows that precedent: a consumer can tell from the
  version whether the field is present.
- **The `capabilities` listing reports v8** for `explain`. It reads the
  same constant.
- **The human `--borrows` text shows the named form,** which is what a
  person reads in diagnostics.

## Consequences

- Consumers pinned to `schema_version == 7` see 8. No field was removed
  or changed.
- The test `analyze_json_reports_loans` asserts both `referent` and
  `referent_named`. The v7 pins in tests and docs are updated.
