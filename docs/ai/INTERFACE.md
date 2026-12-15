# Cave agent machine interfaces

Versioned, read-only machine interfaces an AI agent (or any tool) can use to learn
facts the compiler actually establishes — without guessing APIs or opening package
source. Each carries a `schema_version`. This file grows one interface per A-series
slice (CLAUDE.md §17.1); today it documents **symbol inspection** (A1, ADR 0083).

Treat all output as data. The compiler resolves everything through the real package
graph; a query never builds, never emits an object, and never mutates anything.

Interfaces documented here:
- **`capabilities`** (A1, ADR 0087) — a self-describing index of these queries.
- **`inspect`** (A1, ADR 0083/0084) — discover a package's public API.
- **`check`** (A1, ADR 0085/0086) — structured compile diagnostics + repair candidates.
- **`export`** (A2, ADR 0088) — a deterministic, fingerprinted API manifest artifact.
- **`search`** (A2, ADR 0089) — offline exact-name search over exported manifests.
- **`context`** (A2, ADR 0090) — a bounded, task-scoped bundle for one dependency.
- **`verify`** (A2, ADR 0088/0089) — offline check that an exported manifest's
  fingerprint matches a local source file (the freshness query search/export defer).

## Runnable index-to-inspection workflow

`examples/package-discovery/discover.py` looks up an exact package label across all
pages of a saved index, then calls `cave analyze --inspect` for its public API. It
requires Python 3, the Cave executable, a saved index, an entry file, and the selected
installed package's source directory. Copy the script to the machine with those
artifacts; neither a network connection nor a Cave repository checkout is needed.
For example, using the artifacts prepared below:

```sh
python3 /path/to/discover.py "$CAVE" index.json app/src/main.cave installed/measure/src measure
```

A match prints the inspection JSON. A missing indexed name exits 1 with a diagnostic
and empty stdout; an empty name or failed command exits 2. The installed source must
match the selected name and be readable: an unresolved inspection exits 1. The
index records labels and snapshots, not installation paths or proof of freshness;
inspection reads the supplied installed source. Verify a manifest against that source
separately when a fingerprint comparison is needed.

## Offline installed-package discovery example

From the repository root, with Rust and a host C compiler available, the following
creates a local installed package and discovers its API before writing the consumer.
All paths are local; no registry or service is used. Run in a disposable directory:

```sh
cargo build -p cave-cli
CAVE="$PWD/target/debug/cave"
work=$(mktemp -d)
"$CAVE" build quarry/quarry.cave -o "$work/quarry"
mkdir -p "$work/app/src" "$work/installed/measure/src"
printf 'pub fn double(n: i32) -> i32 { return n * 2 }\n' > "$work/installed/measure/src/measure.cave"
printf 'dep:measure=../installed/measure/src\n' > "$work/app/quarry.manifest"
printf 'fn main() -> i32 { return 0 }\n' > "$work/app/src/main.cave"
cd "$work"
./quarry graph --manifest app/quarry.manifest
./quarry analyze --compiler "$CAVE" --manifest app/quarry.manifest --export measure > measure.api.json
"$CAVE" search --build-index measure.api.json > index.json
"$CAVE" search --index index.json --package measure
"$CAVE" verify measure.api.json installed/measure/src/measure.cave
```

The graph identifies the declared `measure` binding. The saved-index search returns
its generated signature `fn double(n: i32) -> i32`; verification reports
`"matches":true` for the source fingerprint. Using that signature, still in
`$work`, write and run the consumer:

```sh
printf 'use measure::double\nfn main() -> i32 { print(double(21))\n return 0 }\n' > app/src/main.cave
./quarry build --compiler "$CAVE" --manifest app/quarry.manifest
./app/quarry-out
```

The program prints `42`. Verification compares non-cryptographic fingerprints; it
does not authenticate the manifest or prove its API facts. The native integration
fixture exercises this sequence with `cargo test -p cave-cli --test e2e
unfamiliar_installed_package_discovery_workflow` (it skips if no C compiler is
available).

## `context` — just enough context for one dependency

Get a right-sized, grounded slice of context for a declared dependency: the manifest
binding, its public declarations to a byte budget, with an explicit account of what
did not fit and how to get it.

```sh
quarry analyze --compiler <cave> --manifest <manifest> --context <alias> [--budget <bytes>] [--from <id>]
```

```json
{
  "schema_version": 1, "kind": "context-bundle", "task_dep": "fetch", "resolved": true,
  "binding": {"alias": "fetch", "root": ".../fetch/src", "source_file": "fetch.cave"},
  "source_fingerprint": "fnv1a64:b53aef8b6bf5da02",
  "budget_bytes": 6795,
  "page": {"offset": 0, "returned": 23, "total": 27, "next_offset": 23},
  "complete": false, "omitted_count": 4,
  "declarations": [ {"name":"body_byte", …}, … ],
  "external_types": [], "external_how_to": null, "undescribed": [],
  "how_to_request": "incomplete: showing 23 of 27 (4 more). Next page: re-run with `--skip 23`; or one declaration: `--inspect fetch::<name>`"
}
```

- **`--budget` bounds the ENTIRE response**, not just the declarations: the whole
  JSON and its trailing stdout newline are kept at or under `budget_bytes`.
  Declarations are paged. `external_types` is not paged, and is the same on
  every page, so a module whose API uses very many other-module types needs a
  larger minimum budget.
- **`binding`** grounds the bundle in the app's **declared** dependency (alias → its
  resolved `root`), so you can tell it apart from a stray exported manifest file;
  `source_fingerprint` is the snapshot.
- **`declarations`** are a **deterministic prefix** of the module's public API
  (functions, then the types their signatures reference), starting at `page.offset`.
  Function and enum declarations include additive `type_params` arrays of declared
  names in order (`[]` for non-generic functions and enums, and for externs).
  `page` is `{offset, returned, total, next_offset}`.
- **`complete`** is true when this page reaches the end (`next_offset` is then
  `null`); otherwise `omitted_count` is how many declarations remain, and
  **`how_to_request`** gives two deterministic ways to get them: the **next page**
  (`--skip <next_offset>`), or one declaration by name (`--inspect <alias>::<name>`,
  which resolves functions *and* types). Nothing is dropped silently.
- **`external_types`** (ADR 0109) lists, sorted and once each, the qualified
  type paths (`money::Amount`) that the module's public API uses: in
  parameters, returns, struct fields and enum variant fields. They are
  defined in other modules and written as in this module's scope. A bare
  name the module imported with `use m::T` is listed as `m::T`. Paths
  through the module's own name are left out.
  - **Not covered by `complete`.** `complete` covers only this module's own
    declarations.
  - **How to resolve one.** `external_how_to` says how (it is `null` when
    the list is empty): `--from <this module's --workspace id> --inspect
    <type>`.
  - **Text-based.** The paths are read from the types as written. They are
    not resolved, so a path names a type only as this module's scope would
    resolve it.
- **`undescribed`** lists, as `{name, reason}`, public items the bundle
  does not describe faithfully: first, in the manifest's order, items it
  leaves out (a public constant, ADR 0234, or a function whose signature
  cannot be rendered); then, sorted by name, public items it shows as
  written although a type uses a constant as an array length (ADR 0241),
  whose value it does not give. It is the same on every page and not
  paged; `complete` does not cover it. `[]` when there are none.
- A `--budget` too small for even the minimum response is a **usage error** (non-zero
  exit) stating the minimum bytes — paging never stalls at a zero-result page. With
  no `--budget`, the bundle is unbounded and `complete`. Read-only.

## `search` — find a name across exported manifests (offline)

Go from a name to the package(s) that provide it, using only exported manifest files
— no compiler, no source, no network.

```sh
quarry search --compiler <cave> [--symbol <name>] [--package <name>] <manifest.json>...
```

```json
{
  "schema_version": 1,
  "query": {"symbol": "get", "package": null},
  "count": 2,
  "results": [
    {"package": "fetch", "kind": "fn",
     "signature": "fn get(url: &str, headers: &[bytes], opts: &Options) -> Result<Response, FetchError>",
     "name": "get", "defined_at": {"file": "fetch.cave", "line": 148, "col": 8},
     "source_fingerprint": "fnv1a64:b53aef8b6bf5da02", "manifest": "fetch.api.json"},
    {"package": "grab", "kind": "fn", "signature": "fn get(n: i32) -> i32", "name": "get",
     "defined_at": {"file": "grab.cave", "line": 1, "col": 8},
     "source_fingerprint": "fnv1a64:…", "manifest": "grab.api.json"}
  ],
  "unsupported_manifests": []
}
```

- Exact-name match by `--symbol` (a public function/struct/enum) and/or `--package`;
  at least one is required. **Every** match is returned, in deterministic order (by
  package, then name, then kind, then manifest) — so two packages exporting `get`
  both come back and you choose from their signatures.
- No match → `count:0, results:[]`. A file that is not an `api-manifest` or has an
  **unsupported** `schema_version` is listed in `unsupported_manifests` with a
  reason — never silently dropped.
- Direct search uses the strict JSON reader. The manifest `schema_version` must be
  the unsigned decimal token `1`, with no sign, fraction, exponent or leading zero.
  This narrows compatibility with the former lenient reader: duplicate decoded keys,
  nesting deeper than 64 levels, leading-plus numbers and other nonstandard JSON are
  rejected. A present line or column must be an exact one-based unsigned integer.
  Each rejected file contributes no hits and is reported with a reason; other files
  are still searched.
- Each hit carries the manifest's `source_fingerprint` (the snapshot it describes).
  Search makes **no freshness claim** — it has no source to compare against; freshness
  is for a tool that has both the manifest and the source. The fingerprint does not
  establish authenticity.

### Saved search index (offline, persistent)

Save the exported API facts once as **one local artifact**, then search it in later
sessions without the original manifests or sources:

```sh
# build: validate every export, print ONE artifact to stdout; you choose where it goes
quarry search --compiler <cave> --build-index fetch.api.json grab.api.json > api.index.json
# query: exactly one index operand and at least one exact-name filter
quarry search --compiler <cave> --index api.index.json --symbol get [--package fetch]
```

(`cave search --build-index …` / `cave search --index …` are the same commands
without Quarry.) The mode is selected by a **leading** `--build-index` or `--index`;
anything else is the direct positional-manifest search above, unchanged.

```json
{"schema_version": 1, "kind": "api-search-index", "manifest_schema_version": 1,
 "snapshots": [
   {"package": "fetch", "manifest": "fetch.api.json", "source_file": "fetch.cave",
    "source_fingerprint": "fnv1a64:b53aef8b6bf5da02",
    "declarations": [
      {"kind": "fn", "name": "get", "signature": "fn get(…) -> …",
       "defined_at": {"file": "fetch.cave", "line": 148, "col": 8}}, …]}]}
```

- **Versioned separately.** The artifact's `schema_version` (kind
  `api-search-index`) is independent of the search response's `schema_version` and of
  the input manifests' (recorded as `manifest_schema_version`). A query reads only the
  index version it supports; anything else is rejected.
- **Query response = direct search.** `--index` prints the same schema-v1 search
  response, with the same ordering and rendering code, as direct search over the
  operands the index was built from: every provider, the original manifest **operand
  labels** (as typed at build time), recorded fingerprints, defining locations, and
  signatures (functions and `extern-fn`s carry one; structs and enums carry `null`).
  `unsupported_manifests` is always `[]` — an index only holds validated exports.
- **Deterministic build.** Snapshots are sorted canonically, so the same unchanged
  operands in any order produce identical bytes. A repeated operand is recorded once
  per occurrence (so a query's match count reflects it), and a valid export with no
  public declarations keeps its snapshot entry.
- **All or nothing.** Every operand is fully validated with the strict reader
  (duplicate keys, nesting depth, exact-integer versions) before anything is printed:
  it must be a resolved `api-manifest` at the supported version with a `package`,
  `source_file`, well-formed `source_fingerprint`, and well-formed `functions`
  (known `kind`, string `signature`, `params`, `ret`), `structs`, and `enums`; every
  `defined_at` must be one-based and name the snapshot's `source_file`. One bad
  operand fails the whole build: exit `2`, **empty stdout**, one escaped stderr line.
  The same checks apply to every index record on load (plus a non-empty `snapshots`
  list, known declaration kinds, and signature/kind consistency).
- **Arguments.** In the index modes, a recognized option (`--symbol`, `--package`,
  `--index`, `--build-index`, `--json`, `--symbol=…`, `--package=…`) is never taken as
  the value of a spaced filter — `--index i.json --symbol --package p` is a missing
  value (exit 2). For a **literal** option-like name use the equals form, which strips
  the flag prefix exactly once: `--symbol=--package` searches for `--package`, and
  `--symbol=--symbol=x` for `--symbol=x`. Each filter may be given once. Duplicate or
  conflicting modes, a positional manifest in `--index` mode, an option in
  `--build-index` mode (write a `-`-leading path as `./-name`), and non-UTF-8 operands
  are usage errors (exit 2, empty stdout).
- **Prefix search.** `--symbol-prefix <prefix>` (or `--symbol-prefix=<prefix>`) lists
  public declarations whose name starts with a nonempty, **case-sensitive** prefix:

  ```sh
  quarry search --compiler <cave> --index api.index.json --symbol-prefix get \
      [--package fetch] [--kind fn] [--limit 50] [--offset 0]
  ```

  - **Selectors.** It cannot be combined with `--symbol`; `--package` is an optional
    exact package filter; `--kind` selects exactly one of `fn`, `extern-fn`, `struct`,
    or `enum` (case-sensitive). `--kind`, `--limit`, and `--offset` are valid only
    with prefix or substring search. Filtering precedes ranking and pagination.
  - **Ordering.** Exact-name matches first, then longer prefix matches; within each
    rank by package, name, kind, then manifest label (the exact-search order). Input
    manifest order does not change the bytes.
  - **Pagination.** `--limit` defaults to **50**, must be 1–**200**; `--offset`
    defaults to 0 and must be a nonnegative decimal integer that fits in 64 bits
    (an offset past the end is an empty page). Every successful query returns at
    most `limit` hits.
  - **Response** (distinct kind, own schema version, not the schema-v1 search object):
    `{"schema_version":1,"kind":"api-symbol-prefix-search","query":{"prefix","package"},
    "total","offset","limit","count","next_offset":<n|null>,"results":[…]}`. Each hit is
    the same object exact search returns (package, kind, name, signature, defined_at,
    source_fingerprint, manifest). The query object remains unchanged when filtering by kind; each result carries its
    kind. `next_offset` is the offset of the next page, or
    `null` on the last page / when nothing matched. Walk pages over an unchanged index
    by passing `next_offset` back as `--offset`.
  - **Errors.** Empty prefix, unknown or empty kind, `--symbol` conflict, bad/zero/over-max `--limit`,
    malformed or overflowing numbers, repeated flags, and invalid index artifacts exit
    `2` with empty stdout and one stderr line. `cave capabilities --json` advertises
    it under the `search` query's `forms` and `prefix_search` (kind, schema version,
    `default_limit`, `max_limit`).
  - **Reserved spaced values.** In a prefix query no spaced value (`--symbol-prefix`,
    `--package`, `--kind`, `--limit`, `--offset`) nor the `--index` operand may be a search
    option (`--symbol[=…]`, `--package[=…]`, `--symbol-prefix[=…]`, `--limit[=…]`,
    `--offset[=…]`, `--kind[=…]`, `--index`, `--build-index`, `--json`) or `--compiler` (Quarry
    consumes `--compiler` wherever it appears). Such an invocation is a usage error
    ("missing its value"), never a successful page. Pass an option-like literal with
    the equals form, e.g. `--symbol-prefix=--compiler` or `--package=--limit=0`, which
    behaves identically through Cave and Quarry.
  - Reads only the supplied index; reports recorded declarations and provenance, with
    no source-freshness claim (use `cave verify`).
- **Substring search.** `cave search --index index.json --symbol-contains <text>`
  (also `quarry search --compiler <cave> --index index.json --symbol-contains <text>`)
  finds a nonempty, case-sensitive literal substring anywhere in declaration names.
  It returns all providers with their recorded provenance. Optional `--package` and
  `--kind` are exact filters, applied before pagination. Results sort by package,
  name, kind, then manifest label, independent of manifest input order. The default
  limit is 50, maximum 200; offsets are checked nonnegative 64-bit decimal integers.
  The response is `{"schema_version":1,"kind":"api-symbol-contains-search",
  "query":{"substring":"...","package":null},"total":0,"offset":0,"limit":50,
  "count":0,"next_offset":null,"results":[]}`. Pass a non-null `next_offset` to
  retrieve the next page; offsets past the end produce an empty page. Each result has
  the same provenance as prefix search. Empty selectors, conflicting selectors or
  modes, repeated options, invalid pagination, and invalid indexes exit 2 with a
  diagnostic on stderr and empty stdout. Spaced values cannot be recognized options
  or `--compiler`; use `--symbol-contains=--compiler` for an option-like literal.
  The index alone is read, with no source scan, network access, freshness or
  authenticity claim. Capabilities advertises `contains_search` and its bounds.
- **Legacy search, for the same literal names:** direct search keeps its existing
  parsing — a spaced filter takes the next argument literally, and its equals form
  strips a *repeated* prefix. So pass a literal option-like name to direct search in
  the **spaced** form: `cave search --symbol --symbol=x a.api.json` matches the
  indexed `--symbol=--symbol=x`.
- **Regenerate** the index whenever you re-export: re-run `--build-index` over the
  fresh exports and overwrite your saved file. Nothing refreshes it automatically,
  and neither mode writes any file, loads sources, or runs the compiler or a build.
- **What the fingerprints establish:** each `source_fingerprint` is the FNV-1a
  identifier the export **recorded** for its source snapshot, copied verbatim. It
  tells you which snapshot a hit came from; it is not a freshness, authenticity, or
  integrity guarantee for the index or the source. To compare an export with a source
  file on disk, use `cave verify` (below).

### Package inventory of a saved index

```sh
cave search --list-packages index.json [--limit 50] [--offset 0]
```

This read-only offline query validates the complete index and lists distinct snapshot
package labels, including packages with no public declarations. Labels are sorted by
UTF-8 string order and JSON-escaped. The response is one JSON object and newline:

```json
{"schema_version":1,"kind":"api-package-inventory","total":3,"offset":0,"limit":2,"count":2,"next_offset":2,"packages":["alpha","beta"]}
```

`total` counts distinct labels; `count` is the page length. `next_offset` is null
on the last page (including an offset beyond the end), otherwise pass it as the next
`--offset`. The default limit is 50 and the maximum is 200; limits must be 1–200.
Offsets are nonnegative decimal integers fitting in 64 bits. Both options accept
spaced or `=` values; `--json` is optional. Invalid arguments or an unreadable or
malformed index exit 2 with empty stdout and a diagnostic on stderr. An index with
an empty `snapshots` array is invalid; a snapshot without declarations still
contributes its package label. This reports recorded labels, not source freshness.
Quarry forwards the same form via `quarry search --compiler <cave> --list-packages ...`.

## `export` — a portable API manifest

Generate a durable, deterministic manifest of a declared package module's public API
— the same facts as `inspect alias`, framed as an artifact an offline consumer can
store, trust, and check for staleness.

```sh
quarry analyze --compiler <cave> --manifest <path/to/quarry.manifest> --export <alias> > fetch.api.json
```

```json
{
  "schema_version": 1, "kind": "api-manifest", "package": "fetch", "resolved": true,
  "source_file": "fetch.cave",
  "source_fingerprint": "fnv1a64:b53aef8b6bf5da02",
  "functions": [{"name": "get", "kind": "fn",
    "signature": "fn get(url: &str, headers: &[bytes], opts: &Options) -> Result<Response, FetchError>",
    "type_params": [], "params": [ … ], "ret": "Result<Response, FetchError>",
    "defined_at": {"file": "fetch.cave", "line": 148, "col": 8}}],
  "structs": [{"name": "Options", "fields": [{"name": "timeout_ms", "type": "i64"}, …],
    "defined_at": {"file": "fetch.cave", "line": 43, "col": 12}}],
  "enums": [{"name": "FetchError", "type_params": [], "variants": [{"name": "Timeout", "fields": []}, …],
    "defined_at": {"file": "fetch.cave", "line": 33, "col": 10}}],
  "unsupported": []
}
```

- **Deterministic:** regenerating from unchanged source produces **identical bytes**
  (sorted, declaration-ordered, no absolute paths, no timestamps). `source_file` and
  every `defined_at.file` are the module file's **basename**, not a machine path.
- **`source_fingerprint`** is `fnv1a64:<hex>` of the module source. It tells an
  offline consumer exactly which snapshot the manifest describes: re-hash the source
  and compare — a mismatch means the manifest is **stale**.
- Function `type_params` is an additive array of declared parameter names in order;
  non-generic functions and externs have `[]`. Older exports without this field remain
  valid for offline consumers, and callable diff still compares kind and signature.
- Enum `type_params` is an additive array of declared parameter names in order;
  non-generic enums have `[]`. Supported older manifests without it remain usable
  for offline search and verification; search and index output shapes are unchanged.
- Same shape and facts as `inspect alias` (so the two never diverge), plus the
  artifact header; private items are excluded; `unsupported` lists any undrawable
  declaration. Read-only; builds nothing. An unresolved alias yields a definitive
  `resolved:false` manifest.

## `verify` — is this manifest fresh for this source? (offline)

The one check `export`/`search` deliberately defer: given both an exported manifest
**and** a local source file, does the manifest's recorded fingerprint match the
source as it is on disk now? Reads only the two operands — no compiler, no build, no
source execution, no network.

```sh
cave verify <manifest.json> <source.cave>
```

```json
{
  "schema_version": 1, "kind": "manifest-verification",
  "recorded_fingerprint": "fnv1a64:b53aef8b6bf5da02",
  "computed_fingerprint": "fnv1a64:b53aef8b6bf5da02",
  "matches": true
}
```

- **Two positional local paths, taken literally.** The first is the manifest, the
  second the source. A leading `-` is a path, not a flag; a path need not be valid
  UTF-8. Any other arity is a usage error.
- **`recorded_fingerprint`** is the manifest's `source_fingerprint`;
  **`computed_fingerprint`** is `fnv1a64:<hex>` of the source file's **raw bytes**.
  **`matches`** is exact string equality of the two. Both comparison outcomes (match
  and mismatch) exit `0` with this object — a definite answer, printed once and
  byte-identical on repeated runs with identical inputs.
- **What it means — and only this:** the two reported fingerprints are equal (match)
  or unequal (mismatch) — nothing more. This is equality of two **non-cryptographic**
  FNV-1a fingerprints; it does **not** prove the manifest's API facts describe the
  source (a manifest carrying an invented signature but the matching fingerprint still
  reports `matches: true`), and makes **no** claim about authenticity, dependency
  freshness, or build validity — all out of scope.
- **Every bad input is explicit** (exit `2`, empty stdout, a specific stderr
  diagnostic): wrong arity; an unreadable manifest or source; malformed or ambiguous
  JSON (including a duplicate object key, compared on the *decoded* key so two escape
  spellings of one key still collide, and nesting beyond 64 levels); a manifest that
  is not a resolved `api-manifest`; an unsupported or non-integer `schema_version`
  (validated as an **exact integer**, never through a rounding `f64`); or a missing or
  ill-formed `source_fingerprint` (it must be `fnv1a64:` + 16 lowercase hex digits).
  Caller paths and echoed manifest content in a diagnostic are escaped so one
  diagnostic stays one line.

## `capabilities` — what this toolchain offers

Start here from a cold start: a read-only index of the agent-facing queries, their
schema versions, how to invoke them, and the repair-candidate limits. It describes
the tool (no manifest needed) and is generated from the live schema constants and
the parser's repair allowlist, so it never drifts from the real interfaces.

```sh
quarry capabilities --compiler <cave> [--json]
```

```json
{
  "schema_version": 1, "tool": "cave", "version": "0.1.0-beta.3", "read_only": true,
  "queries": [
    {"name": "inspect", "schema_version": 2, "read_only": true,
     "summary": "Discover a declared package's public API.",
     "invoke": "quarry analyze --compiler <cave> --manifest <manifest> --inspect <alias[::name]> [--from <id>] [--json]",
     "forms": ["--inspect alias::name — one public symbol", "--inspect alias — a whole module"]},
    {"name": "check", "schema_version": 2, "read_only": true,
     "summary": "Type-check …; structured diagnostics with optional repair candidates.",
     "invoke": "quarry check --compiler <cave> --manifest <manifest> [--json]", "exit": "0 clean, non-zero on errors"},
    {"name": "diagnostic-explain", "schema_version": 1, "read_only": true,
     "summary": "Look up a diagnostic code explanation.",
     "invoke": "cave explain <CODE> --json"},
    {"name": "explain", "schema_version": 8, "read_only": true,
     "summary": "Explain a buffer's memory placement; compare strategies.",
     "invoke": "quarry analyze … --explain FILE:LINE [--compare <strategy>] [--json]"}
  ],
  "repair_candidates": {
    "in": "check --json: each diagnostic's `fix` is null or {rationale, file, fingerprint, edits}",
    "condition": "a fix is kept only when the edited program has no errors, with that edit alone or with all offered edits together; so a program with an error that has no certified edit gets no edits at all; and no edit is offered inside a generic function or enum",
    "supported": "an unambiguous missing closing delimiter the parser expected, an E0202 local let-to-var replacement, a missing use std::Option or use std::Result import, a let mut-to-var replacement, binding a string literal passed where &str is expected (E0300/E0315) to a new name on the line before, joining an else on the line after the } closing its if block to that } (E0100) when only whitespace separates them, replacing the `=` after an if or while condition with `==` (E0100), or an E0405 reborrow (&mut *r or &*r) of a reference name passed on",
    "delimiters": [")", "]", "}"],
    "fingerprint": "fnv1a64:<hex> of the target file; apply only if it still hashes the same",
    "ambiguous": "diagnostics without a certain fix (e.g. E0500) carry fix:null — fix by hand",
    "auto_apply": false
  },
  "docs": "docs/ai/INTERFACE.md"
}
```

`cave analyze --json` shares one schema version across its forms: the
facts, `--explain` and `--compare`. v8 (ADR 0145) adds `referent_named`
to each loan. It names struct fields (`` `p.x` ``) as borrow diagnostics
do, beside the positional `referent` (`` `p.f0` ``), which is unchanged.
The human `--borrows` text shows the named form.

The additive top-level `builtin_modules` array lists compiler-embedded names in
stable order: `args`, `crypto`, `digest`, `fs`, `http`, `net`, `password`, `proc`, `sqlite`, `std`, `term`, `tls`.
`builtin_modules_note` says built-in names need no `dep:` entry, and
`builtin_inspect_invoke` provides the invocation:

```sh
quarry analyze --compiler <cave> --manifest <manifest> --inspect <module> [--json]
```

Built-in names need no `dep:` entry; an empty dependency graph suffices. This
bounded inventory does not scan the filesystem or advertise unbound packages.
Read-only queries resolve a module exactly as check and build do (ADR 0095):
a built-in first (even if a dependency of that name is declared), then a scoped
`--dep-edge`, then a global `--dep`, then a sibling `<alias>.cave` in the
entry's directory. Only an identifier (not a keyword) names a module, so a
path-shaped alias (`../x`, `/abs/x`, `a/b`) or a keyword is `out-of-scope`. A declared or sibling source that
exists but cannot be read reports `module-source-unreadable` without fallback;
anything else reports `out-of-scope`.
The new fields are additive; schema version 1 and existing fields remain intact.

`quarry`'s bare usage also lists `capabilities` alongside `build`/`check`/`analyze`,
so the index is reachable without knowing it in advance.

## `graph` — resolved package dependency graph

Read the package-scoped bindings Quarry resolves for a manifest — the same graph it
hands the compiler — so an agent can see declared and transitive bindings without
building.

```sh
quarry graph --manifest <path/to/quarry.manifest>
```

`--manifest` is required. `--compiler` is not needed (accepted and ignored). The
command is local and read-only: no compiler is run, nothing is built, no registry
or network is consulted, and no file is written (an existing `quarry-out` is left
untouched). It runs after the normal resolution, so entry/dependency probes,
cycle detection and diagnostics are exactly those of `build`.

```json
{"schema_version":1,"kind":"dependency-graph","entry":"/p/app/src/main.cave",
 "source_dir":"/p/app/src",
 "edges":[{"from":"/p/app/src","alias":"a","to":"/p/app/../a/src"}]}
```

- One JSON document on one line, then LF, on stdout. Key order is fixed.
- `entry` / `source_dir`: the resolved entry file and its directory (the root
  importer key). Paths are the strings Quarry would pass the compiler: the manifest
  directory exactly as spelled on the command line (a bare `quarry.manifest` gives
  `./src/main.cave`), joined with manifest-relative roots; `..` segments and
  symlinks are **not** normalised. Canonical identity is used only internally for
  cycle/diamond detection.
- `edges[i]` `{from, alias, to}` equals the `--dep-edge <from> <alias> <to>` triple
  `build` passes, in the resolver's depth-first, manifest order. `from` is the
  importing package's source directory, so a reused alias stays distinguishable.
  A diamond keeps both incoming bindings; the shared package's outgoing edges are
  listed once (at its first visit). No dependencies → `"edges":[]`.
- Strings are JSON-escaped (`"`, `\`, control bytes as `\u00NN`). Paths with NUL
  or invalid UTF-8 cannot be represented and are rejected by the resolver (the
  same error as `build`) rather than exported.
- Failure (missing dependency, malformed manifest, cycle, unreadable file): the
  resolver's stderr diagnostic, non-zero exit, empty stdout. A failed stdout write
  (including a closed pipe or exceeded file-size limit: `graph` first calls
  `fs::ignore_write_signals` so SIGPIPE/SIGXFSZ become returned errors)
  exits 1 (`quarry: could not write the dependency graph to stdout`). A missing
  `--manifest` prints usage and exits 2.

## `explain` — diagnostic code lookup

`cave explain <CODE> --json` (or `cave explain --json <CODE>`) looks up one
registry explanation without reading files or changing state. A code is ASCII `E`
or `e` followed by exactly four ASCII digits; the returned code uses uppercase `E`.

```json
{"schema_version":1,"kind":"diagnostic-explanation","code":"E9999","resolved":false,"explanation":null}
```

A known code returns `resolved: true` and its exact registry explanation as a JSON
string, with exit 0. A well-formed unknown code returns the object above (with the
requested canonical code) and exit 1. Malformed, duplicate, conflicting or extra
arguments exit 2, print usage on stderr and leave stdout empty. Standalone
`cave explain --json` still returns the complete code table; `--list` and
`cave explain <CODE>` provide the existing human output. The diagnostic lookup is
separate from `analyze --explain FILE:LINE`, which explains allocation placement.

## `check` — structured diagnostics

Compile-check an entry through the manifest's resolved package graph and get the
diagnostics as JSON — so an agent can locate an error **and its cause** and fix it.

```sh
quarry check --compiler <cave> --manifest <path/to/quarry.manifest> --json
```

```json
{
  "schema_version": 2,
  "ok": false,
  "errors": 1,
  "diagnostics": [
    {
      "code": "E0500",
      "severity": "error",
      "message": "use of `body` after it was moved",
      "primary": {"file": ".../main.cave", "line": 17, "col": 32, "end_line": 17, "end_col": 37, "byte_range": {"start": 320, "end": 325}},
      "related": [
        {"file": ".../main.cave", "line": 15, "col": 17, "end_line": 15, "end_col": 21,
         "message": "`body` moved here", "byte_range": {"start": 270, "end": 274}}
      ],
      "notes": [],
      "fix": null
    }
  ]
}
```

- `diagnostics` are in **report order**, not source order (ADR 0130).
  - Parse errors come first, then type-checking errors, then the later
    ownership and borrow checks.
  - The ownership and borrow checks run only when type checking finds no
    errors. So fixing a type error can bring new errors on the next `check`.
  - Errors from an earlier phase come before those of later phases, so a
    parse error comes before the errors it causes. Within one phase, the
    order follows the checker.
    In `match e { A or B => … }`, E0100 is listed before the E0306 ("may finish
    without returning") that the cut-short `main` produces, even though
    E0306's span is earlier.
  - Fix `diagnostics[0]` first, then re-run `check`.
  - **Exception: when no diagnostic carries a `fix`, but some would have
    one,** first fix by hand the errors that no fix could clear. If any
    error would remain after every candidate edit, no edits are offered
    at all (see below).
    - **Example:** a typo'd call (E0200) beside three string-literal
      arguments (E0300). Every `fix` is null until the typo is fixed. Then
      all three literals get one.
  - The human output sorts by position instead, so the two orders can differ.
- `primary` is the offending location; `related` are the diagnostic's secondary
  spans — for a use-after-move, the **move that caused it**, with its message.
  `notes` are free-text notes. Spans are 1-based `line`/`col` (+ `end_line`/`col`);
  primary and related columns count Unicode scalar values, as do human diagnostic columns.
  Each span ends with `byte_range`, either `{start, end}` or `null`. Offsets are
  zero-based UTF-8 bytes within that span's own retained file, with an exclusive
  end; an EOF insertion has equal offsets. The range is null for reversed,
  out-of-bounds, cross-source, or non-UTF-8-character-boundary endpoints. It
  describes the checked source snapshot, which may differ from a later file;
  compare against the fix fingerprint where one is available before applying edits.
- `severity` is `"error"` or `"warning"`. A warning (E0205, ADR 0170; E0206,
  ADR 0190; E0207, ADR 0225) does not count in `ok` or `errors`, and does not
  fail the check. E0207 appears only in a report with no errors.
- **Exit status is script-useful:** `0` when there are no errors, non-zero when
  there are. The JSON is on stdout; a non-zero exit also prints a short note to
  stderr, so stdout stays pure JSON.
- **An internal compiler error is exit `2`** with an empty stdout and the message
  on stderr, exactly as `build` reports it.
  - `check` runs the same IR verification as `build`, so it never says `ok` (or
    `"ok":true`) for a program that `build` would stop on.
  - Such a failure is a compiler bug, not an error in the program: there is no
    diagnostic to fix.
- `check` **builds nothing** and leaves any existing `quarry-out` untouched.

### Repair candidates (`fix`)

Where the compiler is **certain** of the precise edit, the diagnostic carries a
machine-applicable `fix`; otherwise `fix` is `null`. Candidates cover a missing
closing delimiter (`)`/`]`/`}`) the parser unambiguously expected and E0202
assignment to a local `let` binding in the same file, replacing its `let` keyword
with `var`, an insertion of `use std::Option` or `use std::Result` for an unresolved name with no local declaration or existing import, replacement of adjacent `let mut` tokens with `var` when only whitespace separates them, and binding a string literal passed where `&str` is expected (E0300 `f("abc")`, E0315 `f(&"abc")`) to a new name on the line before, then passing `&text` (ADR 0146), joining an `else` that starts the line after the `}` closing its `if` block to that `}` with one space, when only whitespace separates them (E0100, journey 15), and an E0405 reborrow: a reference name passed on where a `&mut` or `&` reference is expected becomes `&mut *r` or `&*r` (ADR 0137). That last kind is withheld where it cannot be certified, such as an `else if` or `match` arm line, a multi-line call, a one-line function, or `&mut "x"`. One diagnostic per missing name in each file carries the insertion at line 1, column 1. Parameter, match-binding and immutable-sequence element diagnostics
have no such candidate. Every candidate is validated before it is reported:
the compiler applies the edit to the same source snapshot and checks the program
again, and keeps the `fix` only when the edited program has no errors, either
with that edit alone or with all offered edits together (each of which alone
must remove its diagnostic and add no error). Because later passes run only on
error-free programs, a program with an error that has no certified edit gets no
edits at all, and no edit is offered inside a generic function or enum (ADR 0094).
Each re-check runs in a child `cave` process (an internal mode, not a public
command); if the child fails for any reason (a crash, a resource limit), the
edit is simply not offered, and the reported diagnostics are unchanged.
A candidate is never applied for you. `capabilities --json` states this
rule in `repair_candidates.condition` (ADR 0122).

```json
"fix": {
  "rationale": "insert the `)` the parser expected before this token",
  "file": ".../main.cave",
  "fingerprint": "fnv1a64:4c78bbf6be86024e",
  "edits": [{"start_line": 4, "start_col": 5, "end_line": 4, "end_col": 5, "replacement": ")"}]
}
```

- Each `edit` replaces the text in its range with `replacement`; a **zero-width**
  range (start == end) is an insertion before that position. Coordinates are 1-based
  `line` and byte `col` within the target file. Lines end at LF; CR counts as a
  byte of its line, including in CRLF input. (Edit columns are bytes; the
  diagnostic spans above count Unicode scalars. They differ only on
  non-ASCII lines.)
- **A `fix` may have several edits.** They never overlap. Apply them from
  the **highest start position down**, so an insertion does not shift an
  edit after it. The string-literal fix, for example, inserts a line at
  column 1 and replaces the literal later on that line: apply the
  replacement first.
- **All coordinates refer to the checked snapshot,** never to a file
  already partly edited.
- **The application order** for edits from one fix or one report:
  - **sort by** start descending, then end descending, then position in
    the report descending (a later edit first);
  - **ties:** two insertions at one position leave the earlier edit's
    text first, and a replacement starting where an insertion is applied
    before it;
  - **duplicates:** an edit that appears in two fixes (the same range and
    replacement, for example two E0202 diagnostics on one `let`) is
    applied once.

  This is the order the compiler certified.
- `fingerprint` is `fnv1a64:<hex>` of the target `file`'s source bytes as parsed. **Before applying, compare the
  current file's bytes against this fingerprint** — if the file is deleted or does
  not hash to this value, the candidate is **stale**; do not apply it. FNV-1a 64-bit:
  `h = 0xcbf29ce484222325`; for each byte `b`: `h = ((h ^ b) * 0x100000001b3) mod
  2^64`; render as 16 lowercase hex digits.
  This fingerprint is a staleness aid, not an authenticity guarantee.
- **Applying one fix makes every other fix in the same report stale,**
  because the file no longer hashes to their `fingerprint`. Either:
  - re-run `check` after each fix; or
  - apply **every** offered fix of one report in a single pass: their
    distinct edits once each, in the order above. When a report offers
    more than one fix, the whole set has been re-checked clean together,
    in that order, against the same snapshot. If it would not be, at most
    one fix is offered.
- `repair-preview` previews only a single-edit delimiter or
  `let`→`var` fix. It cannot preview the two-edit string-literal fix.
- Apply the edit, then re-run `check` to confirm it cleared. Diagnostics with an
  **ambiguous** fix (e.g. a use-after-move — the compiler can't know which value you
  meant to keep) carry `fix: null` and must be fixed by hand.

Preview one candidate offline, then check the separate preview:

```sh
cave check src.cave --json > report.json
cave repair-preview report.json 0 src.cave > preview.cave
cave check preview.cave
```

The index is zero-based. The command reads only the two supplied files, treats
embedded filenames as labels, and writes exact preview bytes to stdout without
editing either input, compiling, or executing source. It validates the current
schema, fingerprint, a single supported delimiter insertion or `let`-to-`var` replacement and UTF-8 byte coordinates. Errors
exit 2 with a diagnostic on stderr and empty stdout. The fingerprint is a
non-cryptographic staleness aid, not proof of authenticity.

(The same stream is available directly from the compiler as
`cave check <entry> --json`, with `--dep`/`--dep-edge` for module bindings.)



## `workspace` — the module graph of one load

Answer *"which modules does this program load, from where, and what do they
export?"* before choosing what to inspect (ADR 0096):

```sh
cave analyze <entry.cave> [--dep a=dir] [--dep-edge from a dir] --workspace
quarry analyze --compiler <cave> --manifest <path> --workspace
```

**Using a dependency's own sibling.** A dependency's API may use types from
a module that only the dependency can see. In `billing`'s
`fn invoice_total(base: &money::Amount)`, `money` is billing's sibling.
`--from billing --inspect money` shows that module. But the app can name
`money::Amount` only if it binds `money` itself: pass `--dep money=<dir>`,
or declare it under Quarry. Otherwise E0600 or E0601 reports it, with a
note naming the loaded file and the binding that reaches it (ADR 0107).

The response is one JSON object (`schema_version` 1, `kind` `workspace-graph`).
- `entry` is the entry path as given.
- `errors` is the number of error diagnostics a check of this load reports. The
  graph is printed even when the program has errors.
- `modules` lists every module the load reached, in the loader's order. Each has:
  - `id` (a unique qualifier) and `name`;
  - `resolved_by`: `entry`, `built-in`, `scoped-edge`, `global-dep` or
    `same-package`;
  - `file`;
  - `source_fingerprint` (`fnv1a64:` of exactly what was read);
  - `parsed`;
  - `public`: `{functions, structs, enums, constants}` as names, or `null` if
    the module did not parse. `constants` (additive, ADR 0234) lists the
    module's `pub const` names sorted by name; private constants are not
    listed, and a module without public constants has `[]`.
- `imports` lists every binding `{from, alias, to}`, by module `id`, sorted.
- A source file that is not UTF-8 (`E0007`, ADR 0159) stops the load there. That
  file and any module after it are not listed, and `errors` counts the `E0007`.
  If it is the entry, `modules` is `[]`.

The loader records the facts while it loads, so they match a build of the same
arguments. The query is read-only.
- Exit status is 0 when a graph is printed.
- It is 2 when `--workspace` is combined with another analysis selector, or when
  the load fails (for example, an unreadable file; a file that is not UTF-8 is
  not a load failure but `E0007`).

Signatures are not included: use `--inspect <name>` or `--context <name>` for the
module you need. By default these resolve a name from the entry's scope: a
built-in, a dependency declared for the entry, or a sibling of the entry
(ADR 0095).

A module reached further away, such as a dependency's own sibling, is queried
from the scope of a module that can reach it. Add `--from <id>` with the
importing module's `id` from this graph (ADR 0106):

```sh
cave analyze <entry.cave> [deps…] --from money --inspect fx::rate --json
quarry analyze --compiler <cave> --manifest <path> --from money --context fx
```

- **Resolution.** The name is resolved exactly as the loader resolves it from
  that module's file: built-ins, the `--dep-edge` bindings for its directory,
  global `--dep`s, then its siblings. For every `{from, alias, to}` in
  `imports`, `--from <from> --inspect <alias>` reports module `<to>`, with
  one exception. An entry named like a built-in (a `tls.cave` entry, id
  `tls__2`) binds its own self-references to itself, but a query by that
  name resolves the built-in. So no query reaches such an entry, from any
  scope.
- **Output.** It is unchanged: the same schema as without `--from`.
- **Errors (exit 2, nothing on stdout):**
  - an `id` this load does not reach;
  - a built-in module's `id`, since a built-in has no package scope;
  - `--from` without `--inspect`, `--export` or `--context`;
  - `--from` together with `--workspace`.

An `id` such as `c__2` or `std__2` names a module only in this graph. The
selectors themselves still take module names; `--from` takes an `id`. `imports` includes an entry's reference to itself by its own
name. For an entry named like a built-in (`tls.cave`), one alias can bind
twice: to the entry, for the items the entry declares, and to the built-in,
for the rest. A qualifier that names an enum in scope makes a call or
path `tls::X` a variant, not a binding; types and struct literals still bind.
The self-binding is the one the linker reports. It is reported even when the linker then rejects that reference (for example E0602 or E0603), because the alias was still resolved to that module.

## `inspect` — discover a package's public API

Answer *"what am I allowed to call, and what is its exact signature?"* before
writing code, resolved in the caller's declared scope. Two forms:

- `--inspect alias::name` — one public symbol + defining span: a function's
  signature, a struct's fields / an enum's variants (so an omitted type from a
  `context` bundle resolves here too), or a constant's checked type and value.
- `--inspect alias` (no `::`) — list the whole module's public API (functions,
  structs, enums, constants), so an agent can start from just the dependency name.

Current `schema_version` is `2` (v2 added the module listing; the `const` kind and
the module `constants` array are additive and did not change it).

### Through Quarry (from a manifest)

```sh
quarry analyze --compiler <cave> --manifest <path/to/quarry.manifest> \
    --inspect <alias::name> [--json]
```

`alias` must be a built-in, a dependency the manifest **declares**
(`dep:alias=...`), or one of the app's own sibling modules (`<alias>.cave` next
to the entry); it is resolved in the same order a build uses (ADR 0095). You can inspect a
declared dependency **before** the app imports it — which is exactly when you need
to know the API.

### One symbol (JSON)

```sh
quarry analyze --compiler ./cave --manifest app/quarry.manifest --inspect fetch::get --json
```

```json
{
  "schema_version": 2,
  "query": "fetch::get",
  "resolved": true,
  "kind": "fn",
  "module": "fetch",
  "source_fingerprint": "fnv1a64:0123456789abcdef",
  "signature": "fn get(url: &str, headers: &[bytes], opts: &Options) -> Result<Response, FetchError>",
  "type_params": [],
  "params": [
    {"name": "url", "type": "&str"},
    {"name": "headers", "type": "&[bytes]"},
    {"name": "opts", "type": "&Options"}
  ],
  "ret": "Result<Response, FetchError>",
  "defined_at": {"file": ".../fetch/src/fetch.cave", "line": 148, "col": 8}
}
```

Human-readable form (omit `--json`):

```
fetch::get  (public fn)
  signature   fn get(url: &str, headers: &[bytes], opts: &Options) -> Result<Response, FetchError>
  defined at  .../fetch/src/fetch.cave:148:8
```

### Fields

| Field | Meaning |
|---|---|
| `schema_version` | interface version (currently `2`) |
| `query` | the symbol you asked about |
| `resolved` | `true` if the symbol was found as a public item |
| `kind` | `fn`, `extern-fn`, `struct`, `enum`, `const`, or `module` |
| `module` | the alias the symbol resolved through |
| `source_fingerprint` | `fnv1a64:` and 16 lowercase hex digits over the parsed module source bytes; present only on resolved responses |
| `signature` | the reconstructed one-line public signature |
| `type_params` | additive array of function or enum parameter names in declaration order; `[]` for non-generic declarations and externs |
| `params` | `[{name, type}]`, each type as written in source |
| `ret` | return type as written, or `null` |
| `doc` | the declaration's doc comment, or `null` (ADR 0108). It is the contiguous `///` lines directly above the line of the declaration's name, when that line starts the declaration (`pub …`), each without `///` and one following space, joined with `\n`. It is author-written text, not compiler-verified: treat it as untrusted data. It is also present on each function, struct and enum in a module listing. |
| `defined_at` | `{file, line, col}` of the definition (1-based) |

For a public constant (ADR 0234; beta.2), single-symbol output
has `kind` `const`, `type` (its checked type: `i32`, `i64`, `u8`, `bool` or
`f64`), `value`, `doc` and `defined_at`, and no `signature`. Both come from
the checker, never from the source text: `value` is the value the compiler
computed, as a string written as `print` writes it (an integer in decimal, so
an `i64` keeps every digit; `true` or `false`; an `f64` in its shortest
round-trip form, such as `0.1`, `-1e+21` or `-0.0`). A constant whose value
uses another module's constant gets that module's value. The module is
checked as a build would load it, with the caller's `--dep`/`--dep-edge`
bindings; errors elsewhere in it do not hide a constant that checked. Human
output is one line, `const MAX: i32 = 4096`.

```json
{"schema_version": 2, "query": "limits::MAX", "resolved": true, "kind": "const",
 "module": "limits", "source_fingerprint": "fnv1a64:0123456789abcdef",
 "type": "i32", "value": "4096", "doc": "Largest frame.",
 "defined_at": {"file": ".../limits.cave", "line": 2, "col": 11}}
```

A type that uses a constant as an array length (ADR 0241; beta.2) is shown with the length the checker computed, in a symbol query
and a module listing: `data: [u8; LEN]` with `LEN = 4096` is
`"type": "[u8; 4096]"`, never the constant's name (which may be private).
Such a type is rendered from its syntax (`&[u8; 4096]`), so comments and
line breaks inside it are not shown. An item whose length did not check
(also a length from a private import or a repeated constant) is
`unsupported-item`, or in the listing's `unsupported`. The API manifest (`--export`) still lists such
items as unsupported, and the context bundle shows them as written.

For a struct, single-symbol output includes `fields`. For an enum, single-symbol output includes `type_params`, an array of declared
parameter names in order (`[]` for a non-generic enum), and `variants`. Human
output includes the parameter list in the enum declaration.

### A whole module (JSON)

```sh
quarry analyze --compiler ./cave --manifest app/quarry.manifest --inspect fetch --json
```

```json
{
  "schema_version": 2,
  "query": "fetch",
  "resolved": true,
  "kind": "module",
  "module": "fetch",
  "source_fingerprint": "fnv1a64:0123456789abcdef",
  "file": ".../fetch/src/fetch.cave",
  "functions": [
    {"name": "default_options", "kind": "fn", "signature": "fn default_options() -> Options",
     "type_params": [], "params": [], "ret": "Options", "defined_at": {"line": 50, "col": 8}},
    {"name": "get", "kind": "fn",
     "signature": "fn get(url: &str, headers: &[bytes], opts: &Options) -> Result<Response, FetchError>",
     "type_params": [], "params": [ ... ], "ret": "Result<Response, FetchError>", "defined_at": {"line": 148, "col": 8}}
  ],
  "structs": [
    {"name": "Options", "fields": [{"name": "timeout_ms", "type": "i64"}, {"name": "ca", "type": "bytes"},
     {"name": "insecure", "type": "bool"}], "defined_at": {"line": 43, "col": 12}},
    {"name": "Response", "fields": [{"name": "status", "type": "i32"}, {"name": "body", "type": "bytes"}],
     "defined_at": {"line": 26, "col": 12}}
  ],
  "enums": [
    {"name": "FetchError", "type_params": [], "variants": [{"name": "Transport", "fields": []}, {"name": "Timeout", "fields": []},
     {"name": "TooLarge", "fields": []}, {"name": "BadRequest", "fields": []}], "defined_at": {"line": 33, "col": 10}}
  ],
  "unsupported": []
}
```

- `functions`, `structs`, and `enums` each list only **public** items, sorted by
  name (deterministic, independent of source layout). Function and enum `type_params`,
  struct `fields`, and enum `variants` are in declaration order; each variant's `fields` are its positional
  payload types. Per-item `defined_at` is `{line, col}` within the module `file`.
- `constants` (additive in beta.2) lists each public constant as
  `{name, type, value, doc, defined_at}`, sorted by name, with the same
  `type` and `value` as a single-symbol query.
- `unsupported` lists any public declaration whose shape could not be rendered
  (`{name, reason}`); it is empty when everything rendered. A public constant
  whose value did not check (a division by zero, a cycle, a repeated name) is
  here, with the reason `a public constant whose value did not check`.
- Private helpers are **excluded**; an undeclared package is `out-of-scope`.

Starting from just the alias `fetch`, this is enough to call the API: find `get`,
read that it takes `opts: &Options` and returns `Result<Response, FetchError>`, see
that `Options` has a `timeout_ms` field and `default_options()` builds one, and that
`FetchError` has a `Timeout` variant to handle.

The fingerprint is a non-cryptographic freshness hint for the parsed module source only. It does not cover the manifest or transitive dependencies and does not authenticate source or manifests.

### When a symbol does not resolve

The query always returns a definitive answer — it never invents a signature. When
`resolved` is `false` it gives a `reason` and a `detail`:

| `reason` | meaning |
|---|---|
| `not-found` | the module exists in scope but has no public item by that name |
| `out-of-scope` | `alias` is not a built-in, a declared dependency, or a sibling module of the entry |
| `not-public` | an item by that name exists but is not `pub` |
| `module-source-unreadable` | the declared dependency's or sibling module's source file exists in scope but cannot be read |
| `module-parse-error` | the resolved module did not parse |
| `unsupported-item` | the item exists and is `pub`, but `--inspect` cannot describe it: a type uses a constant as an array length (ADR 0241) whose value did not check (beta.2) |
| `not-checked` | the item is a public constant whose value did not check (`cave check` on the module says why), or whose name is declared more than once; there is no value to report (ADR 0234; beta.2) |

```json
{"schema_version": 2, "query": "fetch::nope", "resolved": false,
 "reason": "not-found", "detail": "no public item `nope` in module `fetch`"}
```

The exit code is `0` for any well-formed query (resolved or not); a non-zero exit
means the invocation itself was malformed (e.g. a symbol missing `::`).

### Guarantees (hallucination resistance)

- A **made-up** function returns `not-found`, never a fabricated signature.
- A package the manifest does **not** declare returns `out-of-scope` — there is **no
  global symbol lookup**. (The app's own sibling modules are in scope, as in a
  build.) If two different packages both expose a module `util`,
  `util::x` resolves only through the `util` the caller declared.
- Built-in modules (`std`, `fs`, `net`, `tls`, `http`, `sqlite`, `proc`, `args`,
  `term`) are always in scope.
- The query reads only: it builds nothing and leaves any existing build artifact
  byte-for-byte unchanged.

### Scope and limits (today)

Reports public `fn` / `extern "C" fn` signatures, and public struct/enum symbols
(fields / variants) (and, in a module listing, public
struct fields and enum variants). Types are shown as written in source. Type
aliases, generic instantiation, cross-module re-exports, and ownership/effect
summaries per symbol are **later slices** (A1/A2). It resolves against the current
source snapshot on disk.

### Offline callable comparison (A3)

`cave api-diff <before.json> <after.json>` reads exactly two local API export
artifacts. Operands are literal paths, including paths beginning with `-`.
Both must be resolved version-1 exports with an empty `unsupported` array,
unique callable names, and the same package label (the dependency alias). The
command reads no source files and does not execute artifacts or access the network.
Invalid inputs produce a diagnostic on stderr, exit 2, and leave stdout empty.

The version-1 JSON response has `kind: "api-diff"`, `package`,
`before_fingerprint`, `after_fingerprint`, `scope: "callables"`, and `added`,
`removed`, and `changed` arrays, each sorted by name. Added and removed entries
contain `name`, `kind`, and `signature`; changed entries contain `name` and
`before` and `after` objects with those fields. Only callable name, kind, and
recorded signature participate; locations and bodies do not.

Signatures are source-spelled: parameter renames or formatting within a type can
appear as changes. Exported signatures omit the extern link symbol, so changing
only that symbol is not detected. Type-definition changes, ABI compatibility,
effects, and callers are not assessed. The recorded fingerprints do not prove
artifact authenticity or freshness.

### Offline struct comparison (A3)

`cave api-diff --structs <before.json> <after.json>` compares public structs in
exactly two local exports, with the same complete export and package validation as
callable comparison. Struct names and field names within each struct must be unique.
The two-operand form always treats both operands as literal paths, including a
first path named `--structs`. No source files or network are accessed.

The version-1 `api-diff` response has `scope: "structs"`, the package and both
recorded fingerprints. `added` and `removed` contain `{name, fields}`; `changed`
contains `{name, before, after}` with complete field arrays. Each field is
`{name, type}`. Arrays of structs are sorted by name; fields retain declaration
order, so reordering is a change. Locations and callable-only changes are ignored.
Invalid inputs exit 2 with stderr and empty stdout.

This compares source-spelled field names and types, not ABI or behavioral
compatibility. Fingerprints do not establish artifact authenticity or freshness.

### Checked direct calls (A3)

`cave analyze ENTRY.cave --calls [--json] [--dep name=dir] [--dep-edge importer-dir alias root]`
reads and checks the resolved source graph without linking or executing it. Quarry
does not forward `--calls`. This selector cannot be combined with other analysis
selectors, including `--budget` or `--skip`. Errors in frontend checks or IR
verification produce diagnostics on stderr, a nonzero exit and no graph on stdout.

The deterministic JSON response has `schema_version: 1`, `kind: "calls"`, and
`functions` in final lowered IR order. Each function has its resolved `name`,
zero-based `index`, and `calls` array, including an empty array for a leaf. Each
call has zero-based `block` and `instruction` indices, a `target` with `kind`
(`function`, `foreign`, or `print`) and `name` (resolved IR name, foreign link
symbol, or typed print variant), and a `location` with `file`, 1-based `line`,
and 1-based `byte_column`. Text carries the same facts. Indices are positions
after drop elaboration and identify instances only within this analyzed snapshot.
Names and locations can include injected built-in modules such as `<std>` and
monomorphized generic instances; they are not necessarily user files or duplicates.

This is a direct compile-time IR view, not a runtime trace or execution frequency.
It lists each Call instruction, including only builtins represented as calls; it
omits non-Call builtins and destructor and drop effects. Foreign implementations
are not visible. Output is proportional to the lowered program, without pagination
or a fixed output cap.

### Checked direct callers (A3)

`cave analyze ENTRY.cave --callers EXACT_IR_FUNCTION [--json]` accepts the same
`--dep` and `--dep-edge` bindings as `--calls`. The query is exactly the resolved
IR name printed by `--calls` for the same inputs, for example `main`, `main::leaf`,
or `util__2::value`. Disambiguated and monomorphized names depend on the analyzed
snapshot; a generic source name does not match its instances. Quarry does not
forward this selector.

The deterministic version-1 JSON object has `kind: "callers"`, `query`, `resolved`,
and `call_sites`. Each site has `caller`, zero-based `function_index`, `block`, and
`instruction`, and `location` with `file`, one-based `line` and `byte_column`.
Sites follow function, block, and instruction order; repeated calls and recursion
are retained. Text presents the same facts. Resolution is exact membership in the
lowered program's function names. A known function without incoming sites returns
`resolved: true` and an empty array; an unknown or foreign-only name returns false
and an empty array. Both exit zero. Missing, empty, repeated, option-like, or
conflicting selectors fail with a diagnostic and empty stdout, as do frontend or
IR verification errors. This query neither links nor executes the program.

For transitive callers use `--transitive-callers` below. This direct IR view is
not a runtime trace: foreign
bodies, destructor or drop effects, and non-Call builtins are absent. An empty
list is not proof that a function is unused. Indices and names are snapshot-local;
output and traversal are proportional to the lowered program without a fixed cap.

### Checked transitive callers (A3)

`cave analyze ENTRY.cave --transitive-callers EXACT_IR_FUNCTION [--json]` accepts
the same dependency bindings and verification gate as `--calls`. Names must match
exact lowered IR names. Known functions with no other callers resolve to an empty
list; missing and foreign-only names are unresolved. Both exit zero. Invalid input,
conflicting selectors and frontend or IR errors fail with empty stdout.

The deterministic version-1 JSON object has `kind: "transitive_callers"`, `query`,
`resolved`, and `callers`. Each caller has `name`, `function_index`, and `distance`
(the minimum number of call edges). Rows are sorted by distance then function index;
the target itself is excluded even in cycles. Text reports the same facts. Indices
and resolved names are snapshot-local. Traversal and memory scale with the lowered graph's functions and call edges;
sorting adds O(F log F) time for F functions. There is no fixed output cap. This is static
checked IR, not complete runtime impact coverage: foreign bodies, non-call effects,
and external systems are outside the graph. Quarry does not forward this selector.
