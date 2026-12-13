# ADR 0075 — `cave analyze --explain`: why did this buffer go to the heap?

Status: adopted. Extends `cave analyze --memory` so a person or agent can ask about one
allocation by `FILE:LINE` and get the compiler's own answer to a single question —
**why did this buffer go to the heap?** — reusing the existing placement analysis and
exposing the same facts in text and JSON.

## Context

The placement analysis (ADR 0004 axis 4; ADR 0014) already decides, per sequence
allocation site, whether the data stack is *eligible* and which backing is *selected*
and why (`placement::SeqDecision`). `cave analyze --memory` dumps those decisions for
the whole program, keyed by slot id. That is a dump, not an answer: to understand one
buffer a reader had to find its slot, know the backing vocabulary, and — crucially — the
dump never said **where** a buffer escaped. The AI-first goal (§4.2) is that an agent can
"recover from / understand a compiler decision using structured evidence." A buffer's
placement is a compiler decision worth explaining directly.

## Decision

`cave analyze <file> --explain FILE:LINE` (or a bare `LINE`) focuses on the buffer
allocated at that source location and reports, for each matching allocation:

- **the allocation site** (file:line:col, element type, enclosing function),
- **data-stack eligibility** — yes, or no with the reason (`escapes-frame`,
  `mut-borrowed`, `foreign-buffer`),
- **the selected backing and why** (the `Selection` reason, in a full sentence), and
- **the escape site** — when ineligibility is `escapes-frame`, the source location of the
  use that let the buffer leave its frame, tagged `returned` / `passed-to-call` /
  `moved-out`.

It reuses the existing `placement::plan`; the only new facts captured there are two
source spans per decision — `alloc_span` (the `seq_new`) and, for an escaping component,
`escape: EscapeSite { span, kind }` (the return/call/move). Output is human text by
default and a versioned JSON object with `--json` (schema v5, a new top-level `explain`
shape: `{query, parsed, matches:[{function, alloc, backing, eligible, ineligibility,
selection, selection_reason, escape}]}`). `cave analyze` also gained `--dep name=dir`
(the same binding `cave build` uses) so a package entry file with `use` imports — such as
the dashboard app — can be analyzed.

Only facts the compiler actually establishes are reported; a line with no sequence
allocation says so. Nothing new is computed about placement — the question is answered
from the records that already drive the backend.

## Verification

- `analyze_explain_reports_why_a_buffer_is_on_the_heap` (e2e): a returned buffer → heap,
  `escapes-frame`, escape site at the `return` (`returned`); a buffer passed by value to a
  call → escape site at the call (`passed-to-call`); a non-escaping local → `eligible`,
  heap by the cost model, **no** escape site; a line with no allocation → "no buffer
  allocation found"; `FILE:LINE` resolves by basename; JSON schema v5 with the escape
  object. 512 workspace tests.
- **First real case (the dashboard):** `cave analyze
  packages/dashboard/app/src/main.cave --dep … --explain …:186` explains `send_json`'s
  `body`: *heap, ineligible — mut-borrowed* (it is `&mut`-borrowed by `build_json`), in
  text and JSON.

## Consequences

Cave can now explain a compiler placement decision directly, at the granularity a person
asks about ("this buffer, here"), in both human and machine form — the "show me why" the
demo evaluation (ADR 0074) did not need. The same decision records back the explanation
and the backend, so the explanation cannot drift from what is built. `--explain`'s shape
(a located question → located facts + the responsible use) is a template for explaining
other compiler decisions (a rejected borrow, a bounds check) the same way.

## Deferred

Explaining `mut-borrowed`/`foreign-buffer` with the *borrow/origin* source location (only
`escapes-frame` points at the responsible use today); querying non-sequence allocations;
a reverse query ("what would make this eligible?"); wiring `--explain` through a Quarry
manifest so deps need not be passed by hand.
