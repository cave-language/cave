# ADR 0096 — A2: the workspace graph of one load

Status: adopted (2026-12-07, during the owner-authorized unattended session).

## Context

§17.7 calls for a versioned workspace graph built from live compiler facts.
`docs/ai/ROADMAP.md` (A2) records that the workspace graph query is still
pending. `quarry graph` exports the *package* graph from manifests. An agent also
needs the *module* graph of the program it is changing:
- which modules a build actually loads;
- how each alias was resolved;
- which file each module is, and whether that file has changed;
- each module's public names;
- who imports whom.

Before this ADR, an agent could learn these facts only by reproducing the
loader's rules (ADR 0032/0034) by hand. ADR 0095 made per-module queries
(`--inspect`, `--export`, `--context`) follow the loader. This ADR adds the
overview that tells an agent which module to query.

## Decision

`cave analyze <entry> --workspace`, forwarded by `quarry analyze --workspace`,
prints one JSON object:

- `schema_version` 1, `kind` `"workspace-graph"`;
- `entry`: the entry path as given;
- `errors`: the number of error diagnostics a check of this load reports. The
  graph is reported even when the program does not check, because that is when
  an agent most needs it. The diagnostics themselves come from `check --json`.
- `modules`: every module the load reached, in load order. Load order is the
  loader's deterministic worklist order: the entry first, then breadth-first
  over references in source order. Each module has:
  - `id`: the program-unique qualifier. It differs from `name` when two
    distinct packages expose the same module name (ADR 0034), or when the
    entry is named like a built-in (`std.cave` is `std__2`). An `id` is not a
    query name.
  - `name`: the module name.
  - `resolved_by`: one of `entry`, `built-in`, `scoped-edge`, `global-dep`,
    `same-package`. This is the loader's resolution step for the first binding
    that loaded the module.
  - `file`: the path the loader read, or `<name>` for a built-in.
  - `source_fingerprint`: `fnv1a64:` of exactly the text the loader read.
  - `parsed`: whether the module parsed.
  - `public`: the names of its `pub` functions, structs and enums, or `null`
    if it did not parse.
- `imports`: every binding `(from, alias, to)`, by module `id`, sorted. Each
  says that module `from` refers to `alias` and the loader bound it to module
  `to`. This includes an entry's reference to itself by its own name,
  such as `main::f` in `main.cave`, or `tls::ready` in a `tls.cave` entry
  (bound to `tls__2`). The linker resolves a renamed entry's alias per item:
  items the entry declares bind to the entry, and the rest bind to the
  built-in. So one `(from, alias)` can appear twice, with two targets. If
  the alias also names an enum in scope (the entry's own `enum tls`, or one
  that a successful `use m::tls` imports; a private, colliding or duplicate
  import does not count), a call or path `tls::X` is a variant and binds no
  module. Types and struct literals still bind. The self-binding is the one
  the linker reports making, so these rules are never re-derived. A binding
  is reported even when the linker then rejects that reference, for example
  with E0602 (private item) or E0603 (collision), or when a later check
  rejects it (for example E0200, a call to a struct name): the alias was
  still resolved to that module, and the graph is reported for programs with
  errors.

The facts are recorded inside `frontend_with`: module facts and imports by the
loader while it loads, and the entry's self-binding by the linker
(`link_reporting`).
The query then cannot disagree with a build of the same entry and dependency
arguments. It builds nothing and writes nothing. It exits 0 whenever a graph is
printed, including when the program has errors. It exits 2 for a usage error,
such as combining `--workspace` with another analysis selector, and when the
load itself fails, such as an unreadable file.

## Alternatives considered

- **Re-derive the graph from the sources in a separate pass.** Rejected: a
  second implementation of the loader's rules could drift from it. ADR 0095
  fixed exactly that kind of drift.
- **Include full signatures.** Rejected for this slice: `--inspect`,
  `--export` and the budgeted `--context` already provide them per module.
  Names keep the overview small and tell the agent what to ask for next.
- **Fail when the program has errors.** Rejected: the graph is most useful
  while a change is in progress.

## Consequences

- An agent can see the whole loaded program in one response that contains
  names only, then call `--inspect` or `--context` for a module it needs.
  Those queries resolve a name *from the entry's scope* (ADR 0095): a
  built-in, a dependency declared for the entry, or a sibling of the entry.
  The graph also lists modules reached further away, such as a dependency's
  own sibling. A query for one of those names reports `out-of-scope` rather
  than the module the graph shows. Per-module queries from another module's
  scope are deferred.
- `capabilities` lists the `workspace` query, and `cave --help` lists
  `--workspace`.

## Review record

- First independent review of `951d343` (fresh Claude reviewer): REQUEST
  CHANGES, docs only.
  - The docs claimed that every listed module could be queried by name. Only
    modules in the entry's scope can.
  - An `id` also differs from `name` for an entry named like a built-in.
  - A renamed entry's self-binding was missing from `imports`.
  - A nit: a `pub fn` whose signature cannot be rendered was dropped from
    `public.functions`.
  
  All four are fixed. A second review found that the self-binding was missing in
  the mixed case, where `tls::ready` is the entry's own and `tls::close_tls`
  is the built-in's. The binding now follows the linker's per-item rule. A
  third review found a spurious self-binding when the alias also named an
  enum in scope, because the linker's `enum_qualifier` takes precedence.
  A fourth review found that re-deriving the rule still drifted from the
  linker for private, colliding and duplicate imports. The self-binding is
  now reported by the linker itself (`cave_sema::link_reporting`), which
  records when a module's own name resolved to itself, so the CLI no longer
  copies the linker's precedence.

  The first reviewer confirmed that the graph matches the loader across
  many shapes: siblings of siblings, scoped-edge cycles with
  `c`/`c__2`, global deps, built-ins, `/dev/stdin`, symlinked aliases and
  diamonds, parse errors and unreadable deps. Output is byte-identical
  across runs, and the JSON is valid for odd paths. `check`, `ir`, the other
  analyses and `--emit-c` are byte-identical to the parent.

## Verification

`workspace_graph_reports_loaded_modules_and_bindings` (e2e) covers an app
with:
- a sibling `billing` that imports its own sibling `tax`;
- a scoped-edge dependency `money`.

It checks:
- each module's `resolved_by`;
- the exact module count;
- the source fingerprints;
- the public names (private helpers excluded);
- the exact sorted import bindings;
- byte-identical repeated output;
- that a program with an error still reports its graph with `errors ≥ 1`;
- that combining `--workspace` with another selector exits 2;
- the same graph through `quarry analyze --workspace` from a manifest.
- a `tls.cave` entry:
  - its `tls__2` id;
  - its self-binding;
  - the mixed case, where one alias binds both the entry and the built-in;
  - an own enum, an imported enum and a private (unimported) enum named
    `tls`;
  - a type position;
  - the built-in `term`'s `pub extern` names.

## Deferred

- Per-module queries from another module's scope: done by ADR 0106
  (`--from <id>`).

- A byte budget and pagination for very large workspaces.
- Per-module diagnostics counts.
- Following a module's referenced types.
- Dependency versions, schemas, contracts and capabilities (§17.7). These
  need the corresponding facts to exist first.
