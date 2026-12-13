# ADR 0034 — Package-scoped module identity

Status: adopted. Supersedes ADR 0032's *enforcement* mechanism (the directory +
edge `Scope` and its `E0605`) and completes ADR 0033 by making the **compiler**,
not just Quarry, distinguish a package from the alias an importer uses for it.

## Context

ADR 0017 linked modules by their *name*: the loader deduplicated modules by
name, and the linker qualified every declaration and reference as `name::item`.
ADR 0032 added package-scoped *resolution* (a dependency alias resolves in the
importer's directory) and enforced it with a directory/edge visibility check
(`E0605`). But identity was still the bare module name, which breaks two ways:

- **Diamonds.** Two packages that both depend on a common leaf reach it under the
  same alias. Name-dedup happened to unify them, but *only* because the alias
  matched — and it silently dropped one branch's edge (e.g. a symlinked path),
  rather than proving the two were one package.
- **Same-named modules.** Two *different* packages that each expose a module
  named `util` collapse to one under name-dedup: the second never loads, and
  references in the second package silently bind to the first package's `util`
  (wrong types, or a symbol collision).

An import alias is a name chosen by the *importer*; it is not the identity of the
module it names.

## Decision

A module's **identity** is its **canonical package root plus its path within that
package** — the symlink-resolved, absolute path of the module's *directory*
(`std::fs::canonicalize` in the loader) together with the module's name — **not**
the canonical source *file*. From that identity the loader assigns one
**qualifier**: the module's source name when free, else disambiguated (`name`,
`name__2`, …, each checked unique). The qualifier is used for **loader
deduplication, nominal type identity, and generated C symbols** — everything that
was keyed on the bare name before.

### Root, not file (the shared-source distinction)

The compiler establishes *type* identity; Quarry establishes *cycle* identity by
canonical package **root** (ADR 0033). These must agree, so the compiler keys on
the root too. Keying on the canonical source *file* would be subtly wrong: two
**distinct** package roots can symlink to the **same** source file, yet each
resolves that module's `use`s and dependency bindings through its *own* root. A
file-keyed identity would merge them into one module compiled under a single
root's bindings, silently applying one package's dependencies to the other. By
keying on the canonical root + module name:

- a symlinked package **directory** still resolves to one root, so a diamond's
  shared leaf is one module and one nominal type (unchanged); but
- a source **file** shared between two distinct roots stays two modules, each
  resolving its own siblings and bindings.

Edge *resolution* still uses the textual importer directory (the `--dep-edge`
keys Quarry emits); only the dedup/type **identity** is canonicalized.

The alias stays with the importer. The loader records, for every reference, how
the importing module's alias resolves:

```
import_map[(importer qualifier, alias)] = target qualifier
```

and the linker qualifies each cross-module reference through that map, so:

- The **same package** reached under two aliases, or through a **symlinked
  directory**, canonicalizes to one root → one qualifier → one nominal type. A
  public type handed from one branch of a diamond into the other type-checks.
- **Two packages** with a same-named module have different roots →
  different qualifiers (`util`, `util__2`) → distinct nominal types and distinct
  C symbols, even though both are written `util::Thing`.

**Diagnostics keep the source-level alias** the importer wrote (`module
\`util\` has no public item …`), never the internal qualifier.

### Enforcement follows from identity

A module may reference only aliases the loader *resolved for it* (a built-in, a
scoped `--dep-edge`, a global `--dep`, or a same-directory sibling). An alias
that resolves to no file is reported by the loader as `E0600` (missing `use`,
with the "not a declared dependency" hint under scoping) or by the linker as
`E0601` (`UNKNOWN_MODULE`) for a bare qualified reference. The separate
directory/edge visibility check and its `E0605` are therefore **retired**: an
undeclared dependency simply does not resolve in the importer's scope, so it
cannot be referenced. `E0605` stays reserved (codes are never recycled) but is
no longer emitted.

## Alternatives considered

- **Keep name-based identity, disambiguate only on collision in place.** Rejected:
  it still needs a per-importer alias→identity map to know *which* same-named
  module an alias means, which is exactly `import_map`; doing it by identity from
  the start is simpler and also fixes the symlinked diamond.
- **Opaque numeric identities (`m0`, `m1`).** Rejected for diagnostics and symbol
  readability: a collision-free *source-named* qualifier keeps `geometry::Point`
  readable and only disambiguates the rare clash.
- **Canonicalize in Quarry and pass identities to the compiler.** Rejected: Quarry
  already resolves symlinks for *cycle* identity (ADR 0033), but the compiler must
  establish *type* identity itself — it is the authority on nominal types, and a
  direct `--dep` build (no Quarry) must get the same guarantee. The loader
  canonicalizes.
- **Key identity on the canonical source *file*.** Rejected (the shared-source
  distinction above): two distinct roots symlinking to one file would merge, so
  one package's bindings would leak into the other.

## Consequences

- A symlinked diamond shares one leaf type; two same-named modules from distinct
  packages stay distinct (distinct types and C symbols); and a source file shared
  by two distinct roots stays two modules, each resolving its own bindings.
  Regressions cover all three, end to end through Quarry.
- Non-colliding programs are unchanged: with no symlink and no name clash the
  qualifier equals the source name, so existing qualified names, types, and
  symbols are identical. (All prior tests pass unchanged.)
- The linker takes an `import_map` instead of a `Scope`; `E0605` is retired in
  favour of resolution-based enforcement (`E0600`/`E0601`). No new diagnostic
  codes.
- Identity requires the module's package **root to exist** (canonicalize resolves
  real paths) and the source file to exist; a `use`d file that does not exist is
  `E0600` as before.
- Still deferred (ADR 0032): directory discovery, version solving, and registries.
