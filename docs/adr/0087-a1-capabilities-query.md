# ADR 0087 — A1: a read-only capabilities query

Status: adopted. Closes the A1 workstream with a self-describing index: `cave
capabilities`, forwarded as `quarry capabilities`, reports the agent-facing queries
this toolchain ships — their schema versions, how to invoke them, and the current
limits on repair candidates — derived from the live schema constants and the
parser's repair allowlist, so it stays accurate as those change.

## Context

A1 shipped three agent-facing queries across ADR 0083–0086 (`inspect`, `check` with
structured diagnostics, and repair candidates), plus the older `explain`. An agent
still had to be *told* they exist. Before A2, the workflow should be **discoverable
from the tool itself**: one query that lists what is available and how to call it, so
a fresh agent needs no task-specific briefing. The capabilities handshake is the
first item in CLAUDE.md §17.1.

## Decision

`cave capabilities [--json]` emits a read-only capabilities document; `quarry
capabilities --compiler <cave> [--json]` forwards it (no manifest, no package graph —
it describes the tool, not a project). The document reports, for each query
(`inspect`, `check`, `explain`), its `schema_version`, a one-line summary, the exact
`quarry` invocation, and `read_only: true`; and a `repair_candidates` section giving
where candidates appear (`check --json`), the supported case, the delimiter set, the
`fnv1a64` fingerprint/staleness rule, the ambiguous→`fix:null` rule, and
`auto_apply: false`.

**It is derived, not hand-maintained:** the schema versions come from the live
constants (`INSPECT_SCHEMA_VERSION`, `CHECK_SCHEMA_VERSION`, `analyze::SCHEMA_VERSION`)
and the repair delimiter list from the parser's own `TokenKind::repair_insertion`
allowlist — so it cannot drift from the interfaces it describes. It is read-only and
builds nothing. `quarry`'s bare usage now lists `capabilities` alongside
`build`/`check`/`analyze`, so the index is reachable from a cold start.

## Verification

`capabilities_lists_the_agent_queries` (e2e): `cave capabilities --json` reports
`read_only:true`, the `inspect`/`check`/`explain` queries with their schema versions
(2/2/7), their invocations, and the repair limits (`delimiters` `) ] }`,
`auto_apply:false`, the fingerprint rule); `quarry capabilities --compiler <cave>`
forwards the same with no manifest.

**Acceptance — fresh-agent, cold start, no briefing.** An agent given only the
`quarry`/`cave` binaries and a project manifest (and no explanation of the commands)
discovered the available queries from the tool, used `inspect` to find the
dependency's real GET function and signature without reading its source, and used
`check` to diagnose a compile error and apply the offered repair candidate (checking
the fingerprint first) until the project passed. See `docs/ai/evaluations.md`. This
shows the A1 workflow — discover → inspect → diagnose → repair → verify — is
discoverable end to end from the tool itself.

518 → 519 workspace tests; fmt + clippy clean.

## Consequences

The A1 agent interface is now self-describing: an agent can bootstrap from a single
`capabilities` call rather than a prewritten briefing, and the document cannot
silently misstate a schema version or a repair limit because it is generated from
the same constants and allowlist the queries use. This is the natural handoff into
A2 (API manifests and package search), which will add its own entries to the same
index.

## Deferred

The `context` bundle and `validate` verbs (CLAUDE.md §17.1); a machine-readable
capabilities *schema* for the document itself beyond its version field; and a
persistent/JSON-RPC or LSP transport that would advertise the same capabilities.
Later A1/A2/A6 slices (ADR 0082, `docs/ai/ROADMAP.md`).
