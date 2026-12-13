# ADR 0091 — A2: `--budget` bounds the whole context response (pagination)

Status: adopted. Refines ADR 0090. The context bundle's `--budget` now bounds the
**entire JSON response**, not just the declarations. The unbounded `omitted` list
(which grew with the module and could push the response past the budget) is replaced
by a fixed-size `omitted_count` plus a deterministic page cursor (`page.next_offset`
/ `--skip`). A budget too small for even the minimum response is a clear usage error.

## Context

ADR 0090 measured `used_bytes` over the included declarations, but the response also
carried an `omitted` list with one entry per dropped declaration — so under a tiny
budget on a large module, the omitted list alone could blow the total response far
past `budget_bytes`. The budget did not bound what it claimed to. It also had no way
to retrieve the *next* slice deterministically, and could emit a zero-declaration
page that a paging agent could not advance past.

## Decision

- **`--budget` bounds the full response.** The bundle is rendered whole and kept at
  or under `budget_bytes`. Nothing in it grows unboundedly with the module.
- **`omitted_count` replaces the `omitted` list.** The response reports how many
  declarations remain after this page (a single integer), not their names — so its
  size is independent of the module size.
- **Deterministic pagination.** `page` is `{offset, returned, total, next_offset}`.
  Re-running with `--skip <next_offset>` returns the next contiguous slice; declared
  order is stable, so paging walks the whole API exactly once. `complete` is true
  when this page reaches the end; `next_offset` is then `null`.
- **Recovery is unchanged and explicit.** `how_to_request` (when incomplete) gives
  both the next-page command (`--skip <next_offset>`) and the single-declaration
  path (`--inspect <alias>::<name>`) — and `--inspect` now resolves types too (ADR
  0090), so an omitted struct/enum is retrievable by name regardless of the budget.
- **Too small is an error, not a bad bundle.** If `--budget` cannot fit the minimum
  response (the skeleton), or cannot fit even the next declaration to page, the query
  returns a clear usage error stating the minimum bytes — so paging never stalls at a
  zero-result page. Without `--budget`, the bundle is unbounded and complete.

## Verification

`context_bundle_is_bounded_and_grounded` (e2e, updated): a full bundle is
`complete:true` / `omitted_count:0`, grounded in the binding + fingerprint; a
truncating budget keeps **the entire response ≤ budget**, is `complete:false` with
`omitted_count > 0` and a numeric `page.next_offset`, and `how_to_request` names both
`--skip` and `--inspect`; `--skip <next_offset>` continues from the cursor and
finishes; and a budget of 50 is a non-zero usage error.

**Acceptance.** With a large module under a tight budget, an agent can still tell the
result is incomplete (`complete:false`, `omitted_count`), page the rest with `--skip`,
and retrieve an omitted declaration (`get` / `Options`) directly by name with
`--inspect` — verified in `docs/ai/evaluations.md`.

522 → 522 workspace tests (the context e2e was rewritten, not added); fmt + clippy clean.

## Consequences

`--budget` now means what it says: a hard cap on the response an agent receives,
with explicit, bounded metadata about what was left out and two deterministic ways to
get it. This is the honest "just enough context" guarantee §17.7 asks for, and the
pagination generalizes to the whole-module/workspace bundles a later slice will add.

## Deferred

A token (vs byte) budget; relevance-ordered (vs declaration-ordered) paging; and the
module/workspace-scoped bundle. Later A2 slices (ADR 0082, `docs/ai/ROADMAP.md`).
