# ADR 0082 — A0: adoption-program inventory and first-slice plan

Status: adopted. Opens the owner-approved AI-native application adoption program
(CLAUDE.md §§17–18) with its A0 gate: a reconciliation of every A-gate against the
*actual* repository, recorded as a living document, plus the selected first slice.
This ADR is the decision record; the living detail is `docs/ai/ROADMAP.md`.

## Context

CLAUDE.md gained §§17–18: a committed program to make Cave a practical platform for
a solo founder working with an AI agent, with an A0–A8 gate series parallel to the
M0–M10 compiler roadmap. §18 requires A0 to "reconcile actual status, ADRs, existing
agent interfaces, Granite/Magma/Quarry and std capabilities; map gaps, dependencies,
threats and acceptance tests," maintained in `docs/ai/ROADMAP.md`, and to pick the
smallest high-value next slice — without inferring implementation from CLAUDE.md.

## Decision

- **`docs/ai/ROADMAP.md` is the A0 artifact and the living A-series inventory.** It
  records, per gate, what works today (with ADR/test evidence), what blocks the next
  step, and the smallest next action, and reconciles the §17.3 founder-stack rows
  against the real `packages/` and `std`. It reuses existing living docs
  (`evaluations.md`, `features.json`, `language-reference.md`, STATUS, DECISIONS)
  rather than duplicating them.
- **Findings (summary).** The agent-facing compiler surface that exists today is
  `cave analyze` (memory/borrow/`--explain`/`--compare`, JSON schema v7) and
  `quarry analyze` (same, through a real package manifest, ADR 0077). Absent: a
  symbol-inspection query, `capabilities`/`repair`/`validate`/`impact` verbs,
  API manifests, package/symbol search, and a context bundle — so A1 has a partial
  foundation and A2+ are unbuilt. The ecosystem (Granite, Magma, Fetch, Quartz,
  SMTP/IMAP, SQLite) is real but has no auth, templating, migrations toolkit,
  Postgres, jobs, billing, storage, or observability. Security/capability
  enforcement (A5) does not exist and must be designed early, not after features.
- **Reference founder app = the mail dashboard** (`packages/dashboard`, ADR 0074),
  which works end to end **unauthenticated**. Its **first missing prerequisite for
  authenticated use is a secure password-hashing capability in `std`** (none exists;
  OpenSSL is linked via `std/tls` but its KDFs are not exposed) — the root of the
  auth dependency chain, with session cookies in Granite as the immediate dependent.
- **Selected first slice (A1): machine-readable inspection of a real package API
  through Quarry.** Confirmed missing. Give a fresh agent a manifest and a symbol
  name; return the symbol's signature and defining source location from the
  compiler's resolved package graph (ADR 0077) + the analyze symbol/span core,
  read-only, with a versioned JSON schema — e.g. find a real `fetch` function, its
  signature, and `packages/fetch/src/fetch.cave:<line>`. It extends "show me why"
  from *why this compiled this way* to *what am I allowed to call*, and is the seam
  from A1 (semantic inspection) into A2 (API discovery).

## Acceptance tests (for the A1 slice this ADR plans)

A real exported symbol resolves to its true signature + exact source location; a
nonexistent symbol returns an explicit not-found (never a fabricated signature); a
symbol in a package the manifest does not declare is not resolvable in that scope;
output carries a schema version and is deterministic. (Implementation and its tests
land in the A1 slice, not here.)

## Consequences

The program has a single reconciled source of truth for gate status that future
sessions advance without relying on chat memory. No capability is claimed that the
inventory did not verify. The first slice is scoped to read-only semantic inspection
over interfaces that already exist, keeping the security surface small while
delivering the discovery step agents need before writing code.

## Deferred

Everything past the A1 inspection slice: the repair/validate/impact verbs, API
manifests and search (A2), the founder stack and auth (A4, starting with `std`
password hashing), contracts and capability enforcement (A5), maintenance tooling
(A6), deployment (A7), and the comparative benchmark suite (A8). This ADR starts the
program and plans one slice; it does not implement any gate.
