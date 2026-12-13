# ADR 0086 — A1: one machine-readable repair candidate

Status: adopted. Extends the structured diagnostics of ADR 0085 with a **precise,
machine-applicable repair candidate** where the compiler already knows the exact
edit — the unambiguous case of a missing closing delimiter the parser expected.
`check --json` now attaches, to such a diagnostic, the proposed edit, a rationale,
the source range, and a fingerprint of the file it was generated against. The query
stays read-only; ambiguous diagnostics (e.g. a use-after-move) propose no edit.

## Context

ADR 0085 gave an agent a diagnostic's code, message, and primary/related spans — it
could *locate* an error but had to synthesise the fix itself. Where the compiler
*already knows* the precise edit, it should offer it as data the agent can apply and
verify. The clearest such case is the parser's `expect`: when it needs a specific
closing delimiter and finds another token, the edit is unambiguous — insert that
delimiter. Most diagnostics are *not* like this (a use-after-move has several valid
fixes), so a candidate must be offered only when it is certain, and must never be
applied blindly: it needs a staleness guard.

## Decision

- **A diagnostic may carry an optional `fix`.** `cave_diagnostics::Diagnostic` gains
  `fix: Option<Fix>` (`Fix { rationale, edits }`, `Edit { span, replacement }`; a
  zero-width span is an insertion). It is attached only where the edit is
  unambiguous.
- **One producer, narrowly scoped.** The parser's `expect` attaches a fix **only**
  when the missing token is a closing delimiter — `)`, `]`, `}`
  (`TokenKind::repair_insertion`) — proposing to insert it just before the token
  actually found. No other diagnostic proposes an edit in this slice.
- **`check --json` emits it** (schema **v2**): per diagnostic, `"fix"` is `null` or
  `{rationale, file, fingerprint, edits:[{start_line,start_col,end_line,end_col,
  replacement}]}`. The **fingerprint** is `fnv1a64:<hex>` of the target file's bytes
  — a non-cryptographic content hash so an agent can confirm the candidate is not
  stale (apply only if the file still hashes the same) before editing. The query
  remains read-only and builds nothing.
- **E0500 (use-after-move) is the deliberate negative case:** it keeps pointing at
  the invalid use (primary) and the move that caused it (related), and proposes **no**
  edit — the compiler cannot know which value the programmer meant to keep.

## Verification

`check_json_emits_repair_candidate_and_leaves_ambiguous_alone` (e2e): a call missing
its `)` reports `E0100` with a `fix` whose edit inserts `)` at the expected position,
a rationale, and a `fingerprint` equal to FNV-1a of the original file; **applying the
edit to the original source clears the diagnostic** (re-check `ok:true`, exit 0); a
changed file would not match the fingerprint (**stale**). A use-after-move reports
`E0500` with `fix: null` while still naming both the use and the move.

**Acceptance — fresh-agent, apply + verify.** A fresh agent, given only the broken
app and the documented `quarry check --json`, read the `fix`, confirmed the file's
fingerprint matched, applied the edit, and re-ran the check to green — using only the
structured output and `quarry check`, not its own reading of the code. See
`docs/ai/evaluations.md`.

517 → 518 workspace tests; fmt + clippy clean.

## Consequences

The diagnostics interface now carries, where the compiler is certain, an edit an
agent can apply mechanically and verify by re-checking — with a fingerprint that
makes stale candidates detectable. The `Fix`/`Edit` shape and the fingerprint
convention generalise: future slices can add more producers (other unambiguous
syntactic repairs) without changing the interface, and can keep declining the
ambiguous cases.

## Deferred

More repair producers (other unambiguous syntactic fixes); multi-edit candidates;
confidence/applicability levels; *suggested* (non-certain) fixes as a separate,
clearly-labelled channel; and automatic application (the compiler proposes, it never
edits). Later A1/A6 slices (ADR 0082, `docs/ai/ROADMAP.md`).
