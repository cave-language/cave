# ADR 0032 — Package-scoped dependencies (transitive local deps)

Status: adopted. Extends ADR 0017 (modules) and the Quarry slices (ADR 0030/0031).
Adds a compiler interface for *package-scoped* dependency bindings so Quarry can
resolve a transitive local-dependency graph while the compiler enforces the
dependency boundary. Directory discovery, version solving, registries, and
diamond/duplicate-name dependencies stay deferred.

## Context

Before this, `cave build --dep alias=dir` registered a **global** binding: once a
module was loaded, *any* module in the combined program could reference it,
because module resolution and the linker share one flat qualified-name space.
That proves a multi-module build works, but it cannot enforce a boundary: in
`app → greet → format`, `greet` legitimately imports `format`, yet `app` could
also import `format` even though it never declared it, simply because `format`
was loaded for `greet`.

The resolver, checked first, is global-only: it keys resolution by module name
with dedup-by-name and links everything into one namespace. Enforcing the
boundary therefore needs a *scoped* interface — and the scope has to be known to
both the loader (what file to read for a reference) and the linker (whether a
reference is permitted).

## Decision

### 1. Smallest compiler interface: scoped dependency edges

A new build flag supplies one **package-scoped edge** per dependency:

```
cave build <entry> --dep-edge <importer-src-dir> <alias> <dep-src-root> … -o <out>
```

Each `--dep-edge` takes three *separate* arguments (so paths may contain spaces,
`=`, or `:` with no ambiguity): the directory of the module doing the import, the
imported alias, and the directory the dependency's `<alias>.cave` lives in.
Quarry resolves the whole graph and emits these; the compiler receives only
source roots and resolved bindings. The global `--dep alias=dir` stays for direct
single-level builds (and keeps existing behaviour), and is not enforced.

### 2. Resolution and enforcement are scoped by source directory

A module's **package** is the directory its source file was loaded from. When a
module in directory `D` references module `A`, the loader resolves `A` by, in
order: a built-in module; a scoped edge `(D, A)`; a global `--dep A`; a
same-directory sibling `D/A.cave`. The loader tracks each module's directory.

The linker then **enforces** the boundary (when any `--dep-edge` is present): a
module may reference another module only if the target is a built-in, is itself,
is in the same directory (same package), or its package declared the target via
an edge `(D, target)`. A violation is **E0605** (`UNDECLARED_DEPENDENCY`). An
undeclared import is also caught earlier, as a plain unresolved module (E0600),
when the importing package's scope offers no way to find the file; either way the
build fails with a message pointing at the missing dependency declaration. So
`app` importing `format` without declaring it is rejected even though `format` is
loaded for `greet`.

### 3. Quarry builds the graph (in Cave)

Quarry reads the app manifest, then transitively reads each dependency's own
manifest, found beside its source root under the conventional `<package>/src`
layout (at `<package>/quarry.manifest`; a dependency whose root is not a `src`
directory, or which has no such manifest, is a leaf). Every relative path
resolves against the directory of the manifest that declared it. Quarry emits one
`--dep-edge` per graph edge, keyed by the importing package's source directory.

Quarry (not the compiler) reports graph errors, each **before** the compiler
runs: a **missing dependency source** names the declaring manifest and the
resolved path; a **dependency cycle** reports the alias chain
(`greet -> format -> greet`); a duplicate alias within one manifest is rejected.
The traversal is a recursive collector returning `Result<bytes, _>` (edges
accumulate through the return value; the ancestor alias chain passes down by
shared reference), which fits Cave's current constraint that an exclusive
reference cannot be reborrowed (so an accumulator cannot be threaded by
`&mut` through calls). Cycle detection keys on **canonical package identity**
(each package's path-normalized source directory), not on the alias, because an
alias names an edge: the same package can be reached under different aliases, and
unrelated packages can reuse an alias. So a cycle that returns to a package under
a *different* alias is caught, while the reported chain keeps the aliases for
readability. (Normalization collapses `.`/`..` textually, using owning-`var`
reassignment, which ADR 0011's owning-assignment fix made correct; absolute paths
canonicalize fully, so a relative `--manifest` has weaker identity — acceptable
for this slice.)

## Alternatives considered

- **Keep global `--dep` and just build the graph.** Rejected: it cannot enforce
  the boundary — the central requirement.
- **Per-(importer, alias) edges keyed by module name.** Rejected: it breaks
  same-package sibling resolution (siblings share a directory, not an edge) and
  needs the entry module's name. Keying by source directory handles siblings
  naturally and needs no entry-name convention.
- **A resolved-bindings file passed to the compiler.** Rejected for this slice:
  Quarry would need a truncating-write/`unlink` story it does not have; three
  CLI arguments per edge need none and keep paths unambiguous.
- **Alias-chain cycle detection.** Rejected (used briefly in the first cut):
  an alias names an edge, not a package, so it both misses cycles that revisit a
  package under a different alias and can false-positive on reused aliases.
  Canonical (path-normalized) package identity is the correct key.
- **Rewriting modules into per-package namespaces.** Over-general; scoped
  resolution + a linker visibility check is far smaller.

## Consequences

- Transitive local dependencies build and run; the dependency boundary is
  enforced (E0605 / E0600).
- One new append-only diagnostic (**E0605**); `--dep-edge` is additive and the
  global `--dep` is unchanged, so direct builds and prior tests are unaffected.
- A dependency's transitive manifest is recognized only under the `<package>/src`
  layout; a flat source-root dependency is a leaf. Diamonds and two packages
  providing a same-named module remain deferred (the flat module namespace).
- Still deferred: directory discovery, version solving, registries, diamonds /
  two packages providing a same-named module, and `&mut`-forwarding (which would
  let Quarry's graph code be decomposed into accumulator-passing helpers).
