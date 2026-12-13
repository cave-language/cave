# ADR 0109 — A2: context bundles list other-module types

**Status:** Adopted (2026-12-07).

## Context

In the A2 multi-module evaluation (`docs/ai/evaluations.md`, 2026-12),
`--context billing` returned `complete: true`. But billing's
`invoice_total(base: &money::Amount)` uses `money::Amount`, which is
defined in billing's sibling module `money` and is not in the bundle. An
agent reading `complete: true` could reasonably conclude it has everything
it needs. ADR 0090 and ADR 0091 left following referenced types
transitively as a gap.

## Decision

A context bundle gains two fields that are the same on every page:
- **`external_types`:** the sorted, distinct qualified type paths
  (`a::B`) written in the module's public API. That covers function
  parameters and returns, struct fields, and enum variant fields. Paths
  through the module's own name (`billing::X` inside `billing`) are left
  out.
- **`external_how_to`:** `null` when the list is empty. Otherwise a fixed
  sentence saying that `complete` does not cover these types, and how to
  resolve one: `--from <this module's --workspace id> --inspect <type>`
  (ADR 0106).

**Budget.** These fields are constant across pages, and `len_for` renders
the page metadata through the same `render`, so the exact budget accounting
of ADR 0091 still holds. The unit-test shape now carries a non-empty list,
so the existing budget properties cover it. Schema version 1 is unchanged:
the fields are additive.

## Not in this slice

- **Following the types.** They are listed, not followed: the bundle does
  not include their declarations. Following them would need module
  resolution from the bundle's scope and a cross-module budget policy.
- **Resolution.** Paths are textual. A path is listed as written, even if
  it would not resolve.
- **Unqualified names.** A type imported with `use` and written bare is
  indistinguishable from a local type in the text, so it is not listed.

## Verification

Test `context_lists_external_types` covers:
- params, return, fields and variant fields, sorted and deduplicated, with
  the own-name path excluded;
- an empty list with a `null` hint;
- budgets at the response length and one byte below, where every page still
  carries the field and fits;
- following the hint resolves `money::Amount` in billing's scope.

The `ContextShape` unit tests run with a non-empty list.
