# ADR 0017 — Module system (M5)

- Status: Accepted
- Date: 2026-11-24
- Builds on: the single-module compiler (M1–M4). Enables, but does not
  implement, Quarry (M8): the bootstrap compiler gains multi-module resolution
  and an explicitly-supplied dependency-root interface that Quarry will later
  call. Manifests, dependency solving, lockfiles, registries, and publishing
  stay Cave-native in M8 (CLAUDE.md §12).

## Context

Cave compiles a single file into one flat namespace. There is no way for a name
defined in one file to be used in another, which blocks both multi-file programs
and packages. M5 adds a module system. The package *manager* is out of scope;
what M5 provides is the language feature (modules, imports, visibility,
module-qualified type identity) and a minimal multi-source build driver.

## Decision

### One file is one module

Each `.cave` file is a module. A module's name is the path by which other
modules address it, resolved under an explicit **source root**: module
`geometry` is the file `<root>/geometry.cave`; a dotted path `a::b::c` is
`<root>/a/b/c.cave`. The source root of a `cave build main.cave` /
`cave run main.cave` invocation is the directory containing the entry file, and
`main.cave`'s own module is the program root (holding `fn main`). These entry
points are preserved unchanged for single-file programs.

Additional **dependency roots** may be supplied explicitly to the compiler as
`name=path` bindings (a `--dep` flag). A `use name::...` then resolves `name`
under that dependency's root instead of the local source root. This is the
interface Quarry will drive; the bootstrap compiler does no manifest parsing or
dependency solving.

### Visibility: private by default, `pub` to export

A top-level declaration (`fn`, `struct`) is **private to its module** unless
marked `pub`. Only `pub` declarations are visible to other modules. `pub`
precedes the declaration keyword: `pub fn`, `pub struct`.

### Imports and qualified references

- `use geometry::Point` brings the exported name `Point` into the importing
  module's scope, usable unqualified (`Point`).
- A **direct qualified reference** `geometry::mag2(...)` / `geometry::Point` is
  also permitted without a `use`.
- A `use` of a non-existent or non-`pub` name is an error naming the module and
  item. Importing from a module not reachable under any root is an error.
- **Glob imports and re-exports are deferred** (no `use geometry::*`, no
  `pub use`).

### Name collisions are errors

If a `use` binds a name that collides with a local declaration or another
`use` in the same module, it is an error that reports **both** locations.
Within a module the existing single-namespace rules apply (functions and
structs each unique by name). Across modules, qualification disambiguates.

### Type identity includes the defining module

A struct's identity is `(defining module, name)`, not just its name. Two modules
may each declare `Point`; they are **distinct types**, and importing either
preserves its original identity (a `geometry::Point` value is never
interchangeable with a `physics::Point`). `Ty::Struct` therefore carries the
module path, the struct table is keyed by the qualified name, and the backend
mangles types and functions with their module so symbols stay unique.

### Compilation model

`cave` loads the entry module, then transitively loads every module named by a
`use` or qualified reference, under the appropriate root, with cycle detection
(a module import cycle is reported, not infinitely loaded). All loaded modules
are checked together and lowered into one program whose functions and structs
carry module-qualified names. Ownership, borrow, placement, and all existing
analyses are unchanged — they operate on the combined program.

## Sequencing

1. **Two-file, one package**: `pub`/`use`/`::` syntax, source-root module
   loading, module-qualified resolution and type identity, collisions.
   Verify a two-file program builds and runs.
2. **Two packages**: the same resolver driven by an explicit dependency root
   (`--dep name=path`). Verify a two-package example builds and runs. This
   exercises the compiler interface Quarry (M8) will call, with a small
   bootstrap driver.

## Deferred

Glob imports, re-exports (`pub use`), visibility finer than module (`pub(crate)`
etc.), nested inline modules (`mod { }`), manifests, dependency solving,
lockfiles, registries, publishing — all later (M8 for the package manager).

## Alternatives rejected

- **Flat link-time namespace** (merge all top-level names): collision-prone, no
  provenance, and no module-qualified type identity — rejected for a principled
  `use`/path model.
- **Module-name-qualified access only** (`geometry.item`, no `use`): fewer
  keywords but verbose at every use site and still needs the same resolution and
  identity machinery; `use` + paths is the adopted, more general model.
