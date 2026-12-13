# ADR 0077 — `quarry analyze`: manifest integration for `cave analyze`

Status: adopted. Adds a `quarry analyze` subcommand that accepts the same manifest
as `quarry build`, resolves the identical dependency graph, and forwards the query
to `cave analyze` so a package entry file can be analyzed from one command — with
no hand-written `--dep` flags and without disturbing any built executable. Builds
on ADR 0075/0076 (`cave analyze --explain`) and ADR 0032/0039 (Quarry's package-
scoped dependency graph).

## Context

`cave analyze --explain FILE:LINE` (ADR 0075/0076) answers "why did this buffer go
to the heap?" and points at the exact use that caused the placement. But a package
entry file with `use` imports does not type-check without its dependency bindings,
so answering the question for the dashboard meant spelling the package graph out by
hand:

```
cave analyze packages/dashboard/app/src/main.cave \
  --dep dashboard=packages/dashboard/src \
  --dep maillog=packages/maillog/src \
  --dep granite=packages/granite/src --explain …:186
```

That is brittle (a hand-written flat `--dep` list can diverge from the real build
graph), and `--dep` is a *global* alias map, not the package-scoped binding a real
`quarry build` resolves. The decision should be answerable from the same manifest a
build uses, resolved the same way.

## Decision

Quarry (`quarry/quarry.cave`) gains an `analyze` subcommand alongside `build`:

```
quarry analyze --compiler <path> --manifest <path> [--explain FILE:LINE] [--json]
```

It shares every step of `build` up to and including the dependency-graph walk
(`collect`): the same manifest read, the same transitive dependency manifests, the
same package-scoped edges. It then builds `cave analyze <entry> (--dep-edge <from>
<alias> <root>)… [forwarded flags]` instead of `cave build … -o <out>`:

- The **same `--dep-edge` edges** the build would pass. `cave analyze` now accepts
  `--dep-edge <importer-dir> <alias> <root>` (the package-scoped form `cave build`
  already took), so analysis resolves modules exactly as a real build does — not
  via a flattened global `--dep` map.
- `--explain <value>` and `--json` are **forwarded verbatim**, each as its own argv
  token. Nothing else analysis-specific is interpreted by Quarry.
- **No `-o` and no `--link`.** The compiler reports facts and writes no object, so
  any existing `quarry-out` is left exactly as it was — including when analysis
  fails. (`build` still emits its object atomically as before.)

`build` rejects `--explain`/`--json` (usage), and `analyze` rejects build-only
flags, so each subcommand's surface stays honest. Placement behavior is unchanged;
this is a wiring slice only.

## Verification

`quarry_analyze_reuses_build_graph_and_leaves_output` (e2e): a project whose app
imports a dependency (`lib::fill`) and hands a freshly allocated buffer out by
`&mut` — the dashboard's shape. Launched from a different working directory with an
absolute manifest path and no `--dep` flags:

- `quarry analyze … --explain main.cave:3` reports `heap`, `mut-borrowed`, and the
  borrow site on line 4 (the `&mut buf` use); `--json` carries the same as schema
  v6 with one `mut-borrow` site on line 4.
- A build run first leaves `quarry-out`; the executable is **byte-identical** after
  the analyze run, and after a *failed* analyze.
- An invalid dependency (`dep:lib=nope`) produces the usual Quarry diagnostic
  (`dependency 'lib' … not found (looked for …/nope/lib.cave)`) and a nonzero exit,
  resolved by the shared graph walk before the compiler runs.

`quarry_usage_on_missing_or_bad_args` also covers `analyze` with missing flags, a
`--explain` with no value, `build` rejecting `--json`, and an unknown subcommand.
513 workspace tests; fmt and clippy clean.

**The dashboard question is now one command from any directory:**

```
quarry analyze --compiler <cave> \
  --manifest packages/dashboard/app/quarry.manifest --explain main.cave:186
```

reports `send_json`'s `body` as *heap, mut-borrowed, caused by main.cave:187:19
(mut-borrow)* — `build_json(c, &mut body)` — in text and JSON.

## Consequences

Analysis and build now share one source of truth for the dependency graph, so an
agent or person can ask a placement question about any package entry using only its
manifest. The `--dep-edge` surface on `cave analyze` mirrors `cave build`, so the
two stay in step as the graph model evolves.

## Deferred

Counterfactual placement in `analyze` (what the buffer *would* do under a different
strategy) remains a separate slice, as does automatic manifest discovery (so the
manifest path need not be passed) and parameter origins for `foreign-buffer`
(ADR 0076).
