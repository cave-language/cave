# ADR 0078 — Placement comparison in `cave analyze` / `quarry analyze`

Status: adopted. Extends ADR 0075/0076/0077: for a selected allocation,
`--explain` reports what the **current build** selects and, with `--compare
<strategy>`, what an explicitly requested strategy **would** select — a
hypothetical, labelled in text and JSON. It answers "would changing the strategy
move this buffer?" without changing the build or producing an executable.

## Context

`cave analyze --explain FILE:LINE` (ADR 0075/0076) answers "why did this buffer go
to the heap?" and `quarry analyze` (ADR 0077) makes it answerable from a manifest.
But a developer or agent reading the answer still had to *infer* the next question
from the docs: the current build puts everything on the heap, so the eligibility
line ("eligible" / "ineligible — mut-borrowed") only hints at whether opting into
`--experimental-placement data-stack` would actually change anything. Eligibility
is necessary but not sufficient — the adaptive cost model also has to choose the
data stack. The tool should show the contrast directly.

## Decision

`--explain` now reports the allocation under the **current build's** strategy —
`Strategy::Heap`, the shipped default (`cave build` with no `--experimental-placement`).
The eligibility facts (and the responsible sites from ADR 0076) are unchanged, as
they are a program property independent of the strategy.

`cave analyze … --explain FILE:LINE --compare <strategy>` adds a second,
**hypothetical** result for the *same* allocation under the requested strategy
(`heap` / `data-stack` / `data-stack-all`, the same spellings as
`--experimental-placement`). Both results come from the same planner
(`placement::plan`) run under the two strategies; the two plans share slot ids, so
the hypothetical decision is paired to the build decision by slot. The tool then
states whether the backing differs:

- **Text:** a `hypothetical` line (`under \`data-stack\` (not built): …`) and a
  `would move?` line — `WOULD move this buffer: heap -> data-stack`, or `would NOT
  move it (ineligible: mut-borrowed)` / `would NOT move it`.
- **JSON:** a `hypothetical` object per match — `{strategy, backing, selection,
  selection_reason, moves}` — present only when `--compare` is given. Schema **v7**.

`--compare` requires `--explain` (it compares one allocation) and plans but never
builds: no object is written. `quarry analyze` forwards `--compare <value>`
verbatim alongside `--explain`/`--json`, so the comparison is answerable from a
manifest too (ADR 0077). Counterfactual placement is otherwise unchanged — this
adds no new strategy and does not alter selection.

## The two cases

Run from one command, the contrast makes eligibility *and* selection concrete:

- **The dashboard buffer** (`send_json`'s `body`, `--explain main.cave:186
  --compare data-stack`): heap under the build, and heap under `data-stack` too —
  `would NOT move it (ineligible: mut-borrowed)`. Its `&mut` borrow makes it
  ineligible, so no strategy moves it.
- **An eligible bounded loop temporary** (`--explain <line> --compare data-stack`):
  heap under the build, `data-stack (cost-model-data-stack (loop temporary))` under
  the requested strategy — `WOULD move this buffer: heap -> data-stack`.

## Verification

`analyze_explain_reports_why_a_buffer_is_on_the_heap` (e2e) gains a loop-temporary
function and asserts: the eligible temp is heap under the build and moves under
`--compare data-stack` (text `WOULD move … heap -> data-stack`; JSON
`hypothetical.strategy=data-stack`, `backing=data-stack`, `moves=true`); the
mut-borrowed buffer stays on the heap (`would NOT move it (ineligible:
mut-borrowed)`; JSON `moves=false`, `backing=heap`); no `hypothetical` appears
without `--compare`; and `--compare` without `--explain` is a usage error. Schema
bumped to **v7**. `quarry_analyze_reuses_build_graph_and_leaves_output` asserts
`--compare` forwards through the manifest. 513 workspace tests; fmt + clippy clean.

## Consequences

The placement question is now self-contained: one command shows where a buffer
lives today, whether a different strategy would move it, and — when it would not —
why (ineligibility, with the ADR 0076 site). The current-build result being heap
makes the comparison the meaningful signal, which matches how the default build
actually behaves. The `hypothetical` shape generalizes to future strategies.

## Deferred

Per-strategy *cost* estimates (how much a move would help) and multi-strategy
comparison in one call remain out of scope; automatic manifest discovery and
`foreign-buffer` parameter origins (ADR 0076/0077) are unchanged.
