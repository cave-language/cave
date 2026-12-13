# ADR 0106 — A2: module-scoped queries from any module the load reaches

Status: adopted (2026-12-07, during the owner-authorized unattended session;
self-approved under the owner's delegation, subject to independent review).

## Context

The workspace graph (ADR 0096) lists every module a load reaches. But
`--inspect`, `--export` and `--context` resolve a name only from the entry's
scope (ADR 0095). So the graph can show a module, such as a dependency's own
sibling or a module bound through a `--dep-edge` for another directory, that
no query can reach: it reports `out-of-scope`. ADR 0096 deferred "per-module
queries from another module's scope", and `docs/ai/ROADMAP.md` named a
module- or workspace-scoped context bundle as A2's smallest next action.

## Decision

`cave analyze <entry> … --from <id>`, forwarded by `quarry analyze --from`,
works with `--inspect`, `--export` and `--context`. It resolves their alias in
the scope of the module whose workspace-graph `id` is `<id>`:

1. The entry is loaded once, with the same loader `--workspace` uses
   (`frontend_with`). The module with that `id` gives a file: the path the
   loader read.
2. The alias is resolved by `resolve_module` with that file as the caller,
   in the loader's order (ADR 0095): a built-in, the module directory's
   scoped `--dep-edge` binding, a global `--dep`, then a sibling.

Both steps reuse existing, reviewed code, so no loader rule is reimplemented.

- **Output.** It is unchanged: the same schemas, with no new field. The
  existing `file`, `binding` and `source_fingerprint` fields show which module
  was found.
- **`--from <entry id>`** is the same as no `--from`.
- **Errors.** Each is a usage error: exit 2, with nothing on stdout.
  - An `id` the load does not reach.
  - A built-in module's `id`: a built-in has no package scope, and its own
    references are to other built-ins, which resolve the same from any scope.
  - `--from` without one of the three selectors.
  - `--from` combined with `--workspace`.
- **Load failures.** A load that fails, such as an unreadable file, is the
  same error as for `--workspace`. A program with type errors still loads, so
  queries keep working mid-change.
- **Advertising.** `capabilities` shows `[--from <id>]` in the `invoke` of
  `inspect`, `export` and `context`.

## Alternatives considered

- **Resolve through the graph's recorded `imports` only.** Rejected: an agent
  editing a module often needs a name the module does not import yet, such as
  a sibling it is about to call. Scope resolution covers that, and for names
  the module does import, the test below shows it agrees with the recorded
  bindings.
- **Accept a file path instead of an id.** Rejected: a path would let a query
  start from a file the build never loads. An id names exactly a module of
  this load, and stays distinct when two packages share a module name
  (`fx`, `fx__2`).
- **A whole-workspace context bundle.** Deferred. With `--from`, an agent can
  walk the graph and request a bounded bundle for any module. A combined
  bundle needs a budget policy across modules, and it is better designed
  from evaluation evidence.

## Review record

The review of 60af94d traced `frontend_with` against `resolve_module`.
Every import in its experiments matched the query by fingerprint:
- a global `--dep` competing with a scoped edge;
- symlinked dependency directories;
- relative paths with `..`;
- a bare-filename entry.

The one mismatch is the built-in-named entry above. The wording now says so,
where it had claimed the guarantee without exception. The review also found
that a lookup by module name instead of id survived the test, so the test
now queries from a disambiguated id (`fx__2`).

## Verification

`module_scoped_queries_from_another_module` (e2e) loads an app whose library
`money` has its own sibling `fx` and a scoped edge to `iso`. The app also has
a sibling `fx`, so two packages expose `fx`.

- **Every import binding.** For each of the five bindings in the graph,
  built-ins included, `--from <from> --inspect <alias>` resolves and reports
  the same source fingerprint as the graph's `<to>` module.
- **Scope and disambiguation.**
  - From the entry, `fx::rate` is unresolved (the app's `fx` has no `rate`),
    and `iso` is out of scope.
  - From `money`, both resolve: `--inspect`, `--context` and `--export` all
    reach the library's modules.
  - `--from main` gives byte-identical output to no `--from`.
  - A name `money` cannot reach is still out of scope.
- **Usage errors.** An unknown id, a built-in id, `--from` alone, `--from`
  with `--calls` or `--workspace`, and a missing value each exit 2 with empty
  stdout and a specific message.
- **Quarry.** `quarry analyze --from money --inspect fx::rate` works from a
  manifest's build graph.

## Consequences

Every module in the workspace graph can now be inspected, exported and given
a bounded context bundle, with one exception: an entry named like a built-in
(a `tls.cave` entry, id `tls__2`). Its self-references bind to the entry, but
a query by that name always resolves the built-in. This was already true of
entry-scope queries (ADR 0095 and 0096), and the e2e test records it as a
known limit. The remaining A2 gaps are:
- following referenced types;
- a combined workspace bundle;
- dependency versions and schemas (ADR 0096's deferred list).
