# ADR 0095 — A2: read-only queries resolve modules in the loader's order

Status: adopted (2026-12-07, during the owner-authorized unattended session).
Supersedes the read-only precedence paragraph added to `docs/ai/INTERFACE.md`
by `caa4143` ("Advertise inspectable built-in modules"). Refines ADR 0083/0084/
0088/0090, which use the shared resolver.

## Context

`--inspect`, `--export` and `--context` resolve an alias through one helper,
`resolve_module`. The build's loader (`frontend_with`, ADR 0032 §2) resolves a
module reference from a module in directory `D` in this order: a built-in, the
scoped edge `(D, alias)`, a global `--dep alias`, then the same-package sibling
`D/alias.cave`.

The read-only helper differed in two ways:

1. **It never found sibling modules.** An app's own modules (`src/billing.cave`
   next to `src/main.cave`), which `billing::charge(…)` builds against, were
   reported `out-of-scope`. An agent therefore could not inspect, export or get
   a bounded context bundle for the module it is most likely to be editing. This
   is the "module-scoped context" gap in `docs/ai/ROADMAP.md` (A2).
2. **It preferred a declared dependency over a built-in.** With `--dep fs=dir`,
   inspection described `dir/fs.cave`, while every build of `fs::value(…)`
   loads the built-in `fs` and reports E0602 for `value`. The documentation
   recorded the mismatch. But it means a query can describe an API that the
   build will reject, which is exactly the invented-API failure the A1/A2
   gates are meant to prevent.

## Decision

`resolve_module` resolves in exactly the loader's order:

1. a built-in module, always, even when a dependency of that name is declared;
2. the scoped `--dep-edge` binding for the entry's directory;
3. a global `--dep`;
4. a sibling `<alias>.cave` in the entry's directory, when it exists.

A sibling binding reports `root` = the entry's directory and `source_file` =
`<alias>.cave`, like a dependency binding. Only `pub` items are listed or
inspected, as for dependencies. Resolution stays scoped: there is still no
global lookup. A module in another directory that the caller did not declare is
`out-of-scope`, and two packages exposing the same module name stay distinct
(ADR 0083's hallucination guarantees are unchanged). The `out-of-scope` detail
now names all three possibilities: built-in, declared dependency or sibling
module. A declared binding, or a sibling that exists, whose source cannot be read
reports `module-source-unreadable` (a build hard-errors on it). A missing
sibling is not a binding, so it is `out-of-scope`. Only an identifier names a
module, because a module reference in source is always one: any other alias
(`../x`, an absolute path, `a/b`, `foo-bar`) is `out-of-scope` before any
lookup, so the sibling step can never become a path lookup.

## Alternatives considered

- **Keep dependency-over-built-in for inspection.** Rejected: it reports facts
  the build contradicts. A declared dependency named like a built-in is
  unusable under the build rules, so inspecting it has no legitimate use.
- **Require siblings to be declared in the manifest.** Rejected: the loader
  and linker treat same-directory modules as one package (ADR 0032 §2). An
  extra declaration would add a rule the build does not have.

## Consequences

- Agents can get `--inspect`, `--export` and `--context` for the app's own
  modules, through `cave analyze` and the unchanged `quarry analyze` forwarding.
- Two existing tests that relied on a dependency named `fs` overriding the
  built-in were renamed to the non-built-in alias `files`, keeping their intent
  (path spellings and binding precedence). One `capabilities` test now asserts
  that the built-in wins. The `unbound` fixture moved out of the entry's
  directory, because it is meant to be an undeclared package.
- Schema versions are unchanged. Resolution is still read-only and builds nothing.

## Review record

- First independent review (on `a4eeebe`, fresh Claude reviewer; Codex was at
  its usage limit): REQUEST CHANGES. A path-shaped alias such as
  `../elsewhere/pkg` or an absolute path reached any `.cave` file through
  the sibling step, including through Quarry. Fixed by requiring an
  identifier, and the regression test now covers relative, absolute and
  nested paths and non-identifiers for `--inspect`, `--export` and
  `--context`. The reviewer also confirmed that inspection matches
  `cave check` across entry spellings, symlinked entries and directories,
  dangling and cross-package sibling symlinks, an empty or nonexistent
  `--dep`, and unreadable siblings.

## Verification

- New e2e test `readonly_queries_resolve_sibling_modules_in_loader_order`. A
  sibling `billing.cave` checks with the app, and its symbol, module listing,
  context bundle and export are all resolved, with the canonical file and the
  source fingerprint. Its private helper is `not-public`. A `--dep billing`
  shadows the sibling, as it does in the build. An unknown module is
  `out-of-scope`, with the new detail.
- Updated tests:
  - `capabilities_builtin_inventory_and_inspection` (the built-in wins over
    `--dep fs` and `--dep-edge … fs`);
  - `readonly_entry_path_spellings_share_scoped_binding`;
  - `inspect_fingerprints_parsed_source_snapshots`.

## Deferred

- A workspace-wide graph query (every loaded module and its import edges).
- Sibling resolution from a module other than the entry. Read-only queries are
  scoped to the entry's directory, as before.
