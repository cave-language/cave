# ADR 0088 — A2: exported API manifests

Status: adopted. Opens A2 (discoverable ecosystem). `quarry analyze --export <alias>`
(over `cave analyze --export`) generates a **deterministic, fingerprinted API
manifest** for a declared package module from the same compiler data that powers
`--inspect`: public signatures, type definitions, and source locations, plus a
schema version and a fingerprint of the source it was generated from. Regenerating
from unchanged input produces identical bytes; an offline consumer can tell which
source snapshot it describes and detect when it is stale.

## Context

A1's `--inspect alias` (ADR 0084) already lists a module's public API, but as an
*interactive* query: its output carries the module's absolute path (machine-specific)
and no source fingerprint, so it is neither reproducible as a stored artifact nor
self-describing about which source it reflects. A2 needs a durable artifact an agent
(or a registry, offline) can keep and trust — the substrate the later package search
will index.

## Decision

`cave analyze <entry> --export <alias>`, forwarded by `quarry analyze --export
<alias>`, emits one JSON manifest for the module `alias` resolves to in the caller's
declared scope (the same package graph a build uses). It reuses the exact collection
that backs `--inspect alias` (`collect_public_api`: public functions, structs with
fields, enums with variants; private items excluded; unsupported shapes listed), and
adds artifact framing:

- `schema_version` (**1**), `kind: "api-manifest"`, `package` (the alias).
- `source_file`: the module file's **basename** (e.g. `fetch.cave`), not an absolute
  path — so the bytes do not depend on where it was generated. Every `defined_at`
  uses the same basename.
- `source_fingerprint`: `fnv1a64:<hex>` of the module source bytes — content-based,
  so it is identical across machines for the same source and changes when the source
  changes.
- Deterministic: categories sorted by name, fields/variants in declaration order, no
  absolute paths, no timestamps. Regeneration from unchanged input is byte-identical.

It is read-only and builds nothing. An unresolved alias yields a definitive
`resolved:false` manifest (reason/detail) rather than no output. `export` is listed
in the `capabilities` index (ADR 0087).

## Verification

`quarry_export_api_manifest_is_deterministic_and_fingerprinted` (e2e): exporting
Fetch twice is byte-identical; the manifest carries `schema_version` 1,
`kind:"api-manifest"`, `package:"fetch"`, `source_file:"fetch.cave"` (never an
absolute path), and a `source_fingerprint` equal to FNV-1a of the module source; it
contains `get`'s true signature, `Options` with `timeout_ms`, and `FetchError` with
`Timeout`, and excludes private helpers; `get`'s signature matches live
`--inspect fetch::get`; it builds no artifact; and changing the source yields a
different fingerprint (stale detectable) and an updated API.

**Acceptance — offline consumer.** A fresh agent, given **only the exported manifest
file** (no compiler, no package source), read off `get`'s signature and source
location, `Options`'s fields, `FetchError`'s variants, and the manifest's schema/
package/source-file/fingerprint — and those declarations match live inspection. See
`docs/ai/evaluations.md`.

519 → 520 workspace tests; fmt + clippy clean.

## Consequences

A package's public API is now a portable, reproducible, fingerprinted artifact an
offline tool or agent can read, trust, and check for staleness — generated from the
compiler's own resolved view, never hand-written. Because it shares
`collect_public_api` with `--inspect`, the manifest and live inspection cannot
diverge. This artifact is the index A2's package search will build on next.

## Deferred

Package **search** over exported manifests (the next A2 slice); aggregating a
multi-module package into one manifest; signing/provenance beyond the content
fingerprint; and a registry format. Later A2 slices (ADR 0082, `docs/ai/ROADMAP.md`).
