# Quarry — the local build workflow

Status: **stable** for local builds with explicit dependency roots. Quarry is
Cave's package tool, written in Cave (`quarry/quarry.cave`); this document is the
canonical description of what works today. Directory discovery, version solving,
and registries are deliberately deferred (see the end) until there is a concrete
use case — explicit roots already cover direct, transitive, diamond, and
same-named-module builds.

Quarry composes the shipping standard-library pieces — `args` (CLI), `fs`
(manifest I/O and stderr diagnostics), `std::bytes_eq` (exact key matching),
`fs::realpath` (cycle identity), and `proc::spawn_wait` (running the compiler) —
and is itself built with `cave build`. It is not yet a registry client; it drives
a local source tree.

## Building Quarry

Quarry is an ordinary Cave program. Build the `cave` driver first (see the
repository `README.md`), then compile Quarry with it. Its `std` imports (`args`,
`fs`, `proc`, `std`) are built into the compiler, so no dependency flags are
needed:

```sh
cargo build --release                                       # builds ./target/release/cave
./target/release/cave build quarry/quarry.cave -o quarry-bin
```

Pick any output name **other than `quarry`** — the repository has a `quarry/`
*directory*, so `-o quarry` fails with "could not publish … Is a directory". The
build writes `quarry-bin` at the repository root (git-ignored).

## Command

```sh
quarry build        --compiler <path-to-cave> --manifest <path-to-quarry.manifest>
quarry capabilities --compiler <path-to-cave> [--json]
quarry check        --compiler <path-to-cave> --manifest <path-to-quarry.manifest> [--json]
quarry search       --compiler <path-to-cave> [--symbol <name>] [--package <name>] <manifest.json>...
quarry analyze      --compiler <path-to-cave> --manifest <path-to-quarry.manifest> \
                    [--explain FILE:LINE] [--compare <strategy>] [--inspect alias[::name]] \
                    [--export alias] [--context alias [--budget N]] [--json]
```

`quarry check` type-checks the entry over the same resolved package graph as a
build and reports diagnostics without producing an executable; `--json` emits them
as structured data (code, message, primary span, related spans) with a script-useful
exit status (0 = clean, non-zero = errors) — and, where the compiler is certain of
the edit (an unambiguous missing closing delimiter), a machine-applicable repair
candidate (`fix`: the edit, a rationale, and a file fingerprint). Like `analyze`, it
leaves any existing `quarry-out` untouched. See `docs/ai/INTERFACE.md` (ADR 0085/0086).

Quarry passes the compiler's exit status through. For `check` and `analyze`:
- **Status 1** means errors in the program. Quarry adds "check reported errors" or
  "analysis reported errors".
- **Any other non-zero status** (2: a usage error, an unreadable file, or an
  internal compiler error) is reported as "the compiler failed without reporting
  errors in the code; see its message above (exit status N)".
- A source file that is not valid UTF-8 is an error in the code (`E0007`, exit
  1; ADR 0159), so it gets "check reported errors".

**Help (ADR 0161).** `quarry --help`, `-h` or `help`, and `quarry <command> --help`
or `-h` for a known command, print the usage and a pointer to this document on
stdout, and exit 0. A bare `quarry` is a usage error: the same text on stderr,
exit 2.

**Version (ADR 0169).** `quarry --version`, `-V` or `version` prints
`quarry <version>` on stdout and exits 0. Quarry, `cave` and `std` share one
version; `cave --version` also names the commit it was built from.

`--compiler` and `--manifest` are required and take a value; a missing, unknown, or
valueless flag prints a usage line on stderr and exits non-zero. The manifest path may be
absolute or relative to the current directory, and neither subcommand depends on the
working directory: every relative path inside a manifest resolves against *that
manifest's* directory. A non-UTF-8 compiler or manifest path is reported, not
trapped.

On success `build` writes the executable to `quarry-out` beside the app manifest.
The write is atomic: the compiler builds into a fresh temporary location and the
result is swapped into place only after a complete, successful build (compile and
link), so a failed rebuild leaves any previous `quarry-out` byte-for-byte intact.

## `quarry analyze` (ADR 0077)

`analyze` answers a compiler question about a package entry without a build. It
resolves the **same dependency graph** as `build` from the same manifest — the same
transitive manifest reads and the same package-scoped edges — and forwards it to
`cave analyze` as `--dep-edge` bindings, so a package entry with `use` imports is
analyzed without spelling the graph out by hand. `--explain FILE:LINE` and `--json`
are passed straight through to the compiler (see the language reference for
`cave analyze --explain`: "why did this buffer go to the heap?").

`analyze` adds no `-o` and no `--link`: it reports facts and writes no object, so
**any existing `quarry-out` is left byte-for-byte untouched**, including when the
analysis itself fails. A missing or malformed dependency produces the same Quarry
diagnostic as `build` (reported before the compiler runs) and a non-zero exit.
`build` rejects `--explain`/`--compare`/`--json`, and `analyze` rejects build-only
flags.

`--compare <strategy>` (`heap`/`data-stack`/`data-stack-all`) is forwarded too: it
adds a **hypothetical** second result to the `--explain` answer, showing what that
strategy *would* select for the same allocation — answering "would changing the
strategy move this buffer?" without building (ADR 0078).

`--inspect` (ADR 0083/0084) answers a different question — *what am I allowed to
call?* It resolves through the same package graph a build uses (so a dependency is
inspectable **before** the app imports it), read-only (no build, no object, existing
artifacts untouched), and never fabricates a signature. Two forms:

- `--inspect alias::name` — one **public symbol**'s signature + defining source span,
  e.g. `--inspect fetch::get` → `fn get(url: &str, headers: &[bytes], opts: &Options)
  -> Result<Response, FetchError>` at `fetch/src/fetch.cave:148`.
- `--inspect alias` — a module's **whole public API** (functions, struct fields, enum
  variants) in deterministic order, so an agent can start from just `fetch` and
  discover `get`, `Options`/`Response`/`FetchError`, and how to call it.

A made-up symbol is `not-found`, an undeclared package is `out-of-scope`, and a
same-named module in an undeclared package is not reached. See `docs/ai/INTERFACE.md`.

`--context alias [--budget N] [--skip K]` (ADR 0090/0091) returns a **bounded,
task-scoped context bundle** for a declared dependency: the manifest binding (`alias`
→ resolved root), its public declarations in deterministic order, and a snapshot
fingerprint. `--budget N` bounds the **entire response** to `N` bytes; it reports a
`complete` flag, an `omitted_count`, and a `page` cursor — page the rest with `--skip
<next_offset>`, or fetch one declaration with `--inspect alias::<name>`. A budget too
small for the minimum response is a usage error. "Just enough" context, grounded in
the declared dependency.

`--export alias` (ADR 0088) generates a **deterministic, fingerprinted API manifest**
for a declared package module — the same facts as `--inspect alias`, but as a durable
artifact: stable basename source paths, an `fnv1a64` `source_fingerprint` so an
offline consumer can tell which snapshot it describes and detect staleness, and
byte-identical regeneration from unchanged source. Redirect it to a file
(`… --export fetch > fetch.api.json`).

For example, from any directory, pointing at the full-stack dashboard's manifest:

```sh
quarry analyze --compiler ./quarry-bin-cave \
  --manifest packages/dashboard/app/quarry.manifest --explain main.cave:186
```

reports `send_json`'s `body` as heap-backed because it is *mutably borrowed*, and
points at the `build_json(c, &mut body)` use (`main.cave:187:19`) — in text, or in
machine-readable form with `--json`. Add `--compare data-stack` and it also reports
that the buffer *would not* move even under the data-stack strategy, because the
mutable borrow makes it ineligible.

## Manifest format

One `key:value` per line:

```
entry:src/main.cave      # optional; defaults to src/main.cave
dep:greet=../greet/src   # zero or more; alias=root, root is a source directory
```

- **`entry`** — the app's entry source file, relative to the manifest's
  directory. Omit it to use the conventional `src/main.cave`.
- **`dep:<alias>=<root>`** — a direct dependency. `<alias>` is the module name the
  app imports (`use greet::…`), and must match the dependency's source file
  (`<root>/<alias>.cave`). `<root>` is the dependency package's **source
  directory** (conventionally `<package>/src`), resolved against the manifest's
  directory. Repeat the line for multiple dependencies. A **duplicate alias** in
  one manifest is rejected before the compiler runs.

Keys are matched exactly (`dep` is not `depends`); an unrecognized line is
ignored, and a `dep` without `alias=root` is an error.

## Starting your own project

A minimal two-package project — an `app` that depends on a `mathlib` — is three
files:

```
myproj/
  mathlib/
    src/mathlib.cave      # pub fn square(n: i32) -> i32 { return n * n }
  app/
    quarry.manifest       # dep:mathlib=../mathlib/src
    src/main.cave         # use mathlib::square; print(square(7))  -> 49
```

```sh
cave=/path/to/target/release/cave
quarry=/path/to/quarry-bin
"$quarry" build --compiler "$cave" --manifest myproj/app/quarry.manifest
myproj/app/quarry-out        # prints 49
```

`mathlib` needs no `quarry.manifest` of its own: a package without one is a
leaf with no dependencies (see "Transitive dependencies" below). Give it one
only when it depends on another package.

Three things a first project usually trips on:

- **Export with `pub`.** Only `pub` items are visible across a `use`. A missing
  `pub` is `E0602` ("module `mathlib` has no public item `square`"), not a
  Quarry error.
- **Point `dep` at the `src` directory, not the package directory.**
  `dep:mathlib=../mathlib/src`, not `../mathlib`. Quarry looks for the file
  `<root>/<alias>.cave`; if it is not there it reports the dependency as not
  found (it prints the path it resolved, so compare that against where your
  `.cave` file actually is).
- **The alias is the module name.** `dep:mathlib=…` means the app writes
  `use mathlib::…` and the dependency file is `<root>/mathlib.cave` whose
  functions you call unqualified after importing them. Rename all three together.

## Transitive dependencies

A dependency may have its own `quarry.manifest`, which Quarry reads
transitively. A package's manifest sits beside its source root — at
`<package>/quarry.manifest`, i.e. the parent of the `<package>/src` root a `dep`
points at. A dependency root that is not a conventional `<package>/src`, or has
no manifest, is a **leaf** (no further dependencies).

Quarry walks the whole graph and passes the compiler one **package-scoped**
binding per edge: `--dep-edge <importer-src-dir> <alias> <dep-src-root>` (three
separate arguments, so paths may contain spaces, `=`, or `:`). The compiler
resolves each module's imports in the importing module's own source directory:
built-in → scoped edge → global `--dep` → same-directory sibling.

A package therefore imports only what it declared (plus built-ins and its own
sibling modules). An undeclared dependency simply does not resolve in the
importer's scope, so an app **cannot** reach a transitive dependency it did not
declare (reported as `E0600`/`E0601`, no executable produced).

## Package identity

The compiler identifies a module by its **canonical package root** (the module's
directory, with symlinks resolved) **plus its name within that package** — not by
the alias an importer chose, and not by the source file (ADR 0034). Quarry
identifies **cycles** by the same canonical package root (ADR 0033). Consequently:

- the **same** package reached under two aliases, or through a symlinked
  directory, is one module and one nominal type — a public type produced by one
  branch of a diamond and consumed by another type-checks;
- **two distinct** packages that each expose a module named `util` stay distinct
  types and symbols, even though both are written `util::Thing`;
- one source file **symlinked into two distinct roots** stays two modules, each
  resolving its own siblings and dependency bindings.

Diagnostics always show the source-level alias you wrote, never an internal
qualifier.

## Graph errors (reported before any build)

- **Missing dependency source** — names the declaring manifest and the resolved
  path it tried.
- **Dependency cycle** — reports the alias chain (`pa -> qmod -> pb`), detected by
  canonical package identity, so a cycle that returns to a package under a
  different alias or through a symlink is still caught.
- **Resolution failure** (`realpath` fails, e.g. an unreadable path component) —
  reports the declaring manifest and the path tried, distinct from "not found".

## Worked examples (committed, exercised in CI)

- `quarry/example/` — one dependency.
- `quarry/example-multi/` — two dependencies (one root path contains a space).
- `quarry/example-chain/` — transitive: `app → greet → format`.

Building the transitive example (from any working directory — paths resolve
against the manifest, not the CWD):

```sh
cave=$PWD/target/release/cave        # absolute paths, since we build from elsewhere
quarry=$PWD/quarry-bin
cd /tmp
"$quarry" build --compiler "$cave" \
    --manifest "$OLDPWD/quarry/example-chain/app/quarry.manifest"
"$OLDPWD/quarry/example-chain/app/quarry-out"   # prints 42  (greet 40 + format 2)
```

`quarry-out` is written beside the app manifest (here inside the committed
example). It is a build artifact, git-ignored, and not source.

End-to-end tests additionally cover duplicate-alias rejection, a missing
entry/dependency root, atomic-rebuild preservation, cycles (same alias, different
alias, through a symlink), a diamond sharing one leaf type across a symlinked
branch, two same-named modules from distinct packages staying distinct, and a
source file shared by two roots resolving each root's own bindings.

## Deferred (not yet implemented)

Directory discovery (inferring modules without explicit roots), version solving,
lockfiles, integrity/signatures, and any registry or network access. These wait
for a concrete use case; the constitution (§12) keeps them out of the early
milestones. The manifest keys and CLI here are the stable local surface to build
on.
