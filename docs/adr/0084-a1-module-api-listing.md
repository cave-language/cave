# ADR 0084 — A1: list a module's public API

Status: adopted. Extends ADR 0083. `--inspect alias` (a bare module alias, no
`::`) now lists a module's whole public API — functions, structs, and enums — in
deterministic order, so an agent can start from just a dependency name, discover a
suitable function, and learn the parameter and return types it needs to write a
call. The single-symbol form (`--inspect alias::name`) is unchanged.

## Context

ADR 0083 answered *"what is `fetch::get`?"* once the agent already knew the symbol.
The next discovery step is starting from only the alias `fetch`: find a function
that does what you want and understand its types well enough to call it. That needs
the module's public functions **and** the public struct fields / enum variants their
signatures mention (`Options`, `Response`, `FetchError` for Fetch), which a single
symbol lookup does not give.

## Decision

`--inspect alias` (no `::`) lists the resolved module's public API, reusing the
exact package-scoped resolver from ADR 0083 (`resolve_module`: caller-declared
`--dep-edge`, then `--dep`, then built-in; no global lookup). The response
(`schema_version` 2; the single-symbol response keeps the same shape at the new
version) contains:

- `functions` — public `fn` / `extern "C" fn`, each with its reconstructed
  `signature`, `params`, `ret`, `kind`, and `defined_at`.
- `structs` — public structs, each with `fields` (`{name, type}`).
- `enums` — public enums, each with `variants` (`{name, fields}`, the variant's
  positional payload types).
- `unsupported` — any public declaration whose shape could not be rendered
  (`{name, reason}`); empty when everything rendered. **A declaration shape we
  cannot represent is explicit in the output, never silently dropped.**

**Determinism.** `functions`, `structs`, and `enums` are each sorted by name
(independent of source layout); struct `fields` and enum `variants` stay in
declaration order (meaningful for construction/matching and deterministic).
**Private helpers are excluded** (visibility filter); an undeclared package is
`out-of-scope`, exactly as for a single symbol. Types are the source spelling.

## Verification

`quarry_inspect_resolves_a_declared_api_and_resists_hallucination` (e2e, extended):
`--inspect fetch` lists `get` with its full signature; the `Options` struct with its
`timeout_ms` field; `Response`; and `FetchError` with its `Timeout` variant; it
excludes private helpers (`pack_headers`, `do_request`); `unsupported` is empty; and
functions are in deterministic name order (`body_byte` before `get`). The listing
leaves `quarry-out` byte-identical.

**Acceptance — fresh-agent, API discovery to working program.** A fresh agent was
given only the manifest and the documented query (not Fetch's source or README) and
asked to write a program that makes a GET request **with a timeout** and handles the
result. Result: see `docs/ai/evaluations.md` — a single `--inspect fetch` listing
(no package source opened) gave the agent the whole API, and it produced a program
that compiles on the first build (`quarry build` succeeds, i.e. passes `cave
check`), constructing `Options` with a `timeout_ms`, calling `get`, and matching
`Result<Response, FetchError>` including the `Timeout` case — verified independently.

516 workspace tests; fmt + clippy clean.

## Consequences

An agent can go from a bare dependency name to a correct call using only the
compiler's resolved view of the package — no source reading, no guessing. The
listing is the data an API-manifest generator (A2) will serve; this ADR establishes
its shape (deterministic order, explicit `unsupported`, public-only) on the existing
resolver, so A2 adds packaging/search over the same facts rather than new resolution.

## Deferred

Type aliases, generic instantiation, cross-module re-exports, ownership/effect
summaries per symbol, a persistent/JSON-RPC or LSP transport, and the exported
API-manifest / package-search / repair tooling — later A1/A2/A6 slices (ADR 0082,
`docs/ai/ROADMAP.md`).
