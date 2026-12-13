# ADR 0090 — A2: bounded, task-scoped project context

Status: adopted. Adds a bounded context query over the same compiler facts as
inspect/export: `quarry analyze --context <alias> [--budget <bytes>]` returns, for
one **declared** dependency, the manifest binding, its public declarations with
source locations, and the snapshot fingerprint — truncated to an explicit byte
budget in deterministic order, with an explicit `complete` flag, the names of any
`omitted` declarations, and how to request them. It gives an agent *just enough*
context without encouraging it to guess.

## Context

A2 can export and search a package's API, but an agent working a narrow task needs a
*bounded* slice of context: the facts about the one dependency it is touching,
sized to a budget, and honest about what it left out. Dumping a whole API wastes an
agent's context; omitting silently makes it guess. §17.7 calls for a context bundle
with an explicit token budget, deterministic prioritization, and explicit truncation
with references to omitted detail.

## Decision

`cave analyze <entry> --context <alias> [--budget <bytes>]`, forwarded by `quarry
analyze --context <alias> [--budget <bytes>]`, resolves `alias` in the manifest's
declared scope (the same package graph a build uses) and emits one JSON bundle
(`schema_version` 1, `kind: "context-bundle"`):

- **`binding`**: `{alias, root, source_file}` — the resolved dependency (alias → the
  root it is bound to in *this* manifest), so the bundle is grounded in the app's
  declared dependency, not an arbitrary file.
- **`source_fingerprint`**: `fnv1a64:<hex>` of the module source (the snapshot).
- **`declarations`**: public declarations (functions, then the struct/enum types
  their signatures reference), in deterministic order, reusing the exact per-item
  rendering shared with the export manifest (`api_fn_json`/`api_struct_json`/
  `api_enum_json`), included **as a prefix** up to `budget_bytes`.
- **`budget_bytes`** / **`used_bytes`** / **`complete`**: the budget (or `null` for
  unbounded), the bytes used, and whether everything fit.
- **`omitted`**: `{kind, name}` for every declaration dropped by the budget — so the
  agent knows exactly what is missing — and **`how_to_request`**: raise `--budget`,
  or fetch one omitted declaration with `--inspect <alias>::<name>`.

Truncation is a **deterministic prefix**: once one declaration does not fit, it and
everything after it are omitted, so a larger budget is a strict superset. Read-only;
builds nothing.

## Verification

`context_bundle_is_bounded_and_grounded` (e2e): a full bundle for `fetch` is
`complete:true` with the binding (`alias:fetch`, `root` = the declared dependency's
path, `source_file:fetch.cave`), the source fingerprint, `get`'s signature, and
`omitted:[]`/`how_to_request:null`; with `--budget 600` it is `complete:false`,
`budget_bytes:600`, `used_bytes` ≤ 600, `get` appears in `omitted`, and
`how_to_request` points at `--inspect fetch::<name>`.

**Acceptance — the dashboard's Fetch integration.** A fresh agent, given the
counts-TUI app (which declares `fetch`) and a small budget, got a context bundle,
saw it was **incomplete** and which declarations were omitted, **requested the
omitted `get`/`Options` directly** (per `how_to_request`) to find the GET signature
and the `timeout_ms` field, and **distinguished the app's declared `fetch`** (the
context's binding + fingerprint) from an unrelated loose exported manifest that
described a different `fetch` snapshot (a different fingerprint) — without reading the
package source. See `docs/ai/evaluations.md`.

**Also in this slice (a gap the acceptance eval surfaced):** `context`'s
`how_to_request` points an agent at `--inspect <alias>::<name>` for an omitted
declaration, but omitted declarations include *types*, and symbol inspection
resolved only functions. Fixed: `--inspect alias::Type` now resolves a public struct
(its fields) or enum (its variants), so the context→inspect recovery path works for
types too (regression-tested in the inspect e2e).

521 → 522 workspace tests; fmt + clippy clean.

## Consequences

An agent can get a right-sized, grounded slice of context for the dependency it is
working on, know whether that slice is complete, and pull exactly the missing piece
rather than guessing — the "just enough context" §17.7 aims for. The binding makes
the bundle verifiably about the app's *declared* dependency, not a stray artifact.

## Deferred

Relevance ranking by an actual task description; a module/workspace-scoped bundle
(beyond one dependency); following a signature's referenced types transitively; a
token (vs byte) budget; and freshness checking. Later A2 slices (ADR 0082,
`docs/ai/ROADMAP.md`).
