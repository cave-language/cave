# ADR 0085 — A1: structured diagnostics for `quarry check`

Status: adopted. Extends A1 (ADR 0083/0084) from *discovering* an API to
*recovering from a mistake*: `cave check --json`, forwarded by `quarry check --json`,
emits the compiler's diagnostics as a single JSON object — code, message, primary
span, and related spans (e.g. the move that invalidated a later use) — over the
manifest's resolved package graph, with a script-useful exit status, building
nothing.

## Context

A0 (ADR 0082) noted there is no JSON diagnostics stream — only `analyze --json`.
ADR 0083/0084 let an agent discover an API; the complementary step is reading a
compile error in a form it can act on: not just "what went wrong" but *where the
invalid use is* and *what caused it*. The compiler already produces exactly that —
each `Diagnostic` has a primary span, secondary `labels` (the related spans), and a
stable `id`/code — but only as human text. Exposing the same facts as JSON, resolved
through the real package graph, is the A1 diagnostics deliverable (CLAUDE.md §4.2,
§17.1).

## Decision

`cave check --json` (alias `--format=json`) renders `fe.diags` as one JSON object:

```json
{"schema_version": 1, "ok": <no errors>, "errors": <n>, "diagnostics": [
  {"code": "E0500", "severity": "error", "message": "...",
   "primary": {"file","line","col","end_line","end_col"},
   "related": [{"file","line","col","end_line","end_col","message"}],
   "notes": ["..."]}]}
```

- `primary` is the offending location; `related` carries the diagnostic's secondary
  labels (for a use-after-move, the move site with its "moved here" message); `notes`
  the free-text notes. Spans are 1-based `line`/`col` with `end_line`/`end_col`.
- **Exit status is script-useful:** `0` when there are no errors, non-zero when
  there are — so a gate can branch on it.
- It **builds nothing** and writes no object.

`quarry check --compiler … --manifest … [--json]` is a new subcommand that resolves
the **same** package graph as `quarry build`/`analyze` (the shared `collect` walk,
ADR 0077) and forwards it to `cave check` as `--dep-edge` bindings, so a package
entry with `use` imports is checked exactly as a build resolves it. Like `analyze`,
it adds no `-o` and no `--link`: it reports diagnostics and leaves any existing
`quarry-out` byte-for-byte unchanged. The JSON goes to stdout; a non-zero exit also
prints a short note to stderr, so stdout stays pure JSON for an agent to parse.

Diagnostic contents (codes, messages, spans, labels) are unchanged — this exposes
the existing compiler facts, it does not invent new ones.

## Verification

`quarry_check_reports_structured_diagnostics` (e2e): a Fetch app with a
use-after-move (`let saved = body` then `&body`). `quarry check --json` reports
`code` `E0500`, the primary "use of `body` after it was moved", and a **related**
span "`body` moved here" — i.e. both the invalid use and its cause — with
`ok:false`, exit 1, and no `quarry-out` produced. After removing the erroneous move,
`--json` reports `ok:true`, exit 0; building then checking again leaves `quarry-out`
byte-identical.

**Acceptance — fresh-agent, diagnose → repair → re-verify.** A fresh agent was given
only the broken app and the documented `quarry check --json` command (the earlier
binary-POST-with-timeout task, now with a seeded use-after-move). Result: see
`docs/ai/evaluations.md` — the agent read the structured diagnostic to locate both
the invalid use and the move that caused it, removed the move, re-ran the check to
green, and built; the repaired program still sends the exact binary payload
(`00 ff 2a 07`, server-confirmed) and hits the typed `Timeout` (exit 2 at its
deadline) — verified independently against a stalling server.

516 → 517 workspace tests; fmt + clippy clean.

## Consequences

An agent can now close the loop on A1: discover an API, write a call, and — when it
makes a real mistake — read a machine diagnostic that points at both the error and
its cause, fix it, and confirm the fix, all through the same resolved package graph
and without touching build artifacts. The JSON shape (code, primary, related, notes)
is the substrate a repair-suggestion interface (later A1/A6) will build on.

## Deferred

Machine-readable *repair candidates* (suggested edits with applicability); `check`
over a whole workspace rather than one entry; warning/lint streams; and a
persistent/JSON-RPC or LSP transport — later A1/A6 slices (ADR 0082,
`docs/ai/ROADMAP.md`).
