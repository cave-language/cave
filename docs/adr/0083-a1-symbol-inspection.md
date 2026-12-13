# ADR 0083 — A1: read-only package-symbol inspection through Quarry

Status: adopted. First implementation slice of the adoption program (A0/ADR 0082,
gate A1): a read-only query that, given a manifest and a qualified symbol
`alias::name`, returns the public symbol's **signature** and **defining source
span** in versioned JSON — resolved through the same package graph a build uses,
without opening package source or guessing. It extends "show me why" (ADR 0075–0078)
from *why this compiled this way* to *what am I allowed to call*.

## Context

A0 (ADR 0082) found that the agent-facing surface stops at `cave analyze`
(memory/borrow/`--explain`/`--compare`) and `quarry analyze`; there is no way to ask
the compiler for a **symbol's** signature or definition. An agent that wants to call
a package function must therefore read the package's source or guess — the exact
hallucination risk §17.2 targets. The highest-value first A1 slice is the discovery
step an agent needs *before* writing code: resolve a declared dependency's public
API from the compiler's resolved package graph.

## Decision

Add `cave analyze <entry> --inspect alias::name [--json]`, forwarded by
`quarry analyze --inspect alias::name` (one value-flag alongside
`--explain`/`--compare`/`--json`). It:

- **Resolves `alias` in the caller's declared scope.** The caller is the entry
  file's directory; `alias` resolves via the package-scoped `--dep-edge` bindings
  Quarry already forwards (ADR 0077) — the same bindings `cave build` uses — then a
  global `--dep`, then a built-in module. Quarry emits an edge per **declared**
  dependency, so a dependency is inspectable **before** the app imports it.
- **Reports the public symbol** from the resolved module's parsed source: a `pub fn`
  or `pub extern "C" fn`'s reconstructed one-line signature (parameters with types
  as written, return type), its `kind`, and `defined_at` `{file, line, col}`.
- **Is read-only.** It never loads the entry's placement, never builds, and emits no
  object — only the entry's *directory* is used, as the caller scope. Any existing
  `quarry-out` is left byte-for-byte unchanged.
- **Is versioned** (`schema_version: 1`) and **definitive**: a query always returns
  an answer and never fabricates a signature. When `resolved` is `false` it gives a
  `reason` — `not-found`, `out-of-scope`, `not-public`, `module-source-unreadable`,
  or `module-parse-error` — and a `detail`. Exit code is `0` for any well-formed
  query; non-zero only for a malformed invocation.

Hallucination resistance is structural: resolution consults **only** the caller's
declared bindings, so there is no global symbol lookup — an undeclared package is
`out-of-scope`, and two packages that both expose a module `util` stay distinct
(the caller's `util` binding decides). Documented for agents in
`docs/ai/INTERFACE.md`.

## Verification

`quarry_inspect_resolves_a_declared_api_and_resists_hallucination` (e2e): an app
declares the real `fetch` package but does **not** import it, plus two packages that
each expose a module `util` (only one declared). Pinned outcomes:

1. `fetch::get` resolves to its true signature — `fn get(url: &str, headers:
   &[bytes], opts: &Options) -> Result<Response, FetchError>` — at
   `fetch/src/fetch.cave:148`.
2. A made-up `fetch::fetch_everything` → `resolved:false, reason:not-found` (no
   fabricated signature).
3. An undeclared `ghost::thing` → `resolved:false, reason:out-of-scope`.
4. Same-alias guard: `util::in_a` resolves through the declared package `pa`;
   `util::in_b` (which exists only in the **undeclared** `pb`) is `not-found` — no
   global lookup.
5. The query leaves the built `quarry-out` byte-identical.

**Fresh-agent evaluation (A1 exit-gate flavored).** A fresh agent, given only the
manifest and the documented query (not the package source), was asked to find Fetch's
GET signature and definition. Result: see `docs/ai/evaluations.md` — the agent
resolved the exact signature and `file:line` using only the documented
`quarry analyze --inspect` query, without opening package source.

515 → 516 workspace tests; fmt + clippy clean.

## Consequences

An agent can discover a real package API — signature and definition — from the
compiler's own resolved graph, before importing it, with structural resistance to
inventing symbols. This is the seam from A1 (semantic inspection) into A2 (API
manifests, search); the same resolution + rendering core extends to listing a
module's whole public API and to richer facts (ownership/effects) in later slices.

## Deferred

Listing a module's entire public API; structs/enums/type aliases and generic
instantiation; ownership/borrow and effect summaries per symbol; type resolution
beyond the source spelling; a persistent/JSON-RPC or LSP transport; and the
`repair`/`validate`/`impact` verbs. Those are later A1/A2/A6 slices (ADR 0082,
`docs/ai/ROADMAP.md`).
