# ADR 0089 — A2: offline search over exported manifests

Status: adopted. Builds package search on top of the exported API manifests (ADR
0088). `cave search` (forwarded as `quarry search`) does exact-name search by symbol
and/or package over a set of exported manifest files — offline, grounded only in the
manifests supplied to it — and returns every match deterministically, so two
packages that both export `get` both come back for the caller to choose between.

## Context

A2's manifests (ADR 0088) are portable, fingerprinted artifacts. The next step an
agent needs is to go from a name to the package(s) that provide it: "which package
has `get`, and what is its signature?" That is a search over manifests, not a query
against a live project — it must work offline, from stored artifacts, and must make
ambiguity explicit rather than guessing.

## Decision

`cave search [--symbol <name>] [--package <name>] <manifest.json>...` (forwarded by
`quarry search --compiler <cave> …`) reads **only** the manifest files given to it —
no compiler, no package source, no network — and emits one JSON result:

- **Exact-name match** by `--symbol` (a public function, struct, or enum name) and/or
  `--package`. At least one is required.
- **Every match**, in **deterministic order** (by package, then name, then kind,
  then manifest file). Two packages exporting `get` both appear; the caller chooses.
- Each hit: `package`, `kind`, `name`, `signature` (for functions; `null` for
  types), `defined_at`, `source_fingerprint`, and which `manifest` file.
- **Explicit non-results:** no match is `count:0, results:[]`; a manifest that is not
  an `api-manifest`, lacks a `schema_version`, or has an **unsupported** version is
  listed in `unsupported_manifests` with a reason (never silently ignored).
- **Freshness is out of scope here.** Each hit carries the manifest's
  `source_fingerprint` (which identifies the snapshot it describes), but search has
  no source to compare against, so it makes no freshness claim — that is for a tool
  that has both the manifest and the source.

A minimal, dependency-free JSON reader (`crates/cave-cli/src/json.rs`) parses the
manifests; it keeps the compiler's zero-dependency posture. `search` is listed in the
`capabilities` index (ADR 0087) as an offline query.

## Verification

`search_over_exported_manifests_resolves_by_name` (e2e): with exported manifests for
`fetch` (whose `get` takes `&Options`) and `grab` (a toy `get(n: i32) -> i32`),
`--symbol get` returns **both**, deterministically (fetch before grab), each with its
true signature and `source_fingerprint`; `--package grab` returns only grab's items;
a nonexistent symbol is `count:0, results:[]`; a manifest with `schema_version:99` is
reported under `unsupported_manifests`; and `quarry search` forwards to `cave search`
with no project manifest.

**Acceptance — offline ambiguity resolution.** A fresh agent, offline with only
three exported manifests and the search tool (no package source), searched `get`,
found the two packages that export it, and decided from the **exported signatures and
type definitions alone** which one supports an HTTP GET *with a timeout* — and
reported the nonexistent-symbol query as no match. See `docs/ai/evaluations.md`.

520 → 521 workspace tests; fmt + clippy clean.

## Consequences

A name resolves to its providing package(s) from stored artifacts alone, with
ambiguity surfaced rather than hidden — the discovery an agent needs before adding a
dependency, usable fully offline. The manifest + search pair is the substrate a
registry/index would later build on. The small JSON reader is now available for any
future manifest-consuming tool.

## Deferred

Fuzzy/substring/prefix search; ranking; cross-manifest type resolution (following a
signature's `&Options` to the `Options` definition automatically); a persistent
index over many manifests; and freshness checking (which needs manifest + source
together). Later A2 slices (ADR 0082, `docs/ai/ROADMAP.md`).
