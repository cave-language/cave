# ADR 0043 — Quarry native-link requirements (`link:`)

Status: adopted. Builds on ADR 0032 (package-scoped dependencies), ADR 0024 (the
C FFI and `cave build --link`), ADR 0041 (owning `[bytes]`), and the Quarry
manifest. Scope: a Quarry package may **declare the native libraries and link
inputs it needs**, and Quarry passes them to the compiler, collected transitively
across the dependency graph. A package registry, version solving, and automatic
discovery of system libraries remain deferred.

## Context

Cave's C FFI already lets a program call `extern "C"` functions and link their
definitions with `cave build --link <file|flag>` (ADR 0024). But Quarry had no way
for a *package* to say it needs a native library: an app that depended on a
package wrapping, say, libcurl had to know to pass `--link -lcurl` itself, and
Quarry never forwarded it. The flagship first standalone package — an HTTP client
over a small libcurl adapter — needs exactly this: the package declares its native
requirement once, and any app that uses it links correctly without repeating the
flag.

## Decision

A manifest may contain zero or more `link:` entries:

```
link:-lcurl            # a linker flag, passed through as-is (`-l…`, `-L…`)
link:adapter.c         # a link-input file, resolved against this manifest's dir
```

- **Flag vs. file.** A value beginning with `-` is a linker flag passed to the
  compiler verbatim (`-lcurl`, `-L/opt/lib`). Any other value is a link-input
  **file** (`.c`/`.o`/`.a`) resolved against the **declaring manifest's
  directory**, so a package can ship a C adapter beside its sources and name it by
  a relative path (the same resolution rule as `dep:` roots).
- **Transitive.** `link:` requirements are collected across the whole dependency
  graph, not just the app's own manifest: a dependency that needs a native library
  adds it to the link line of any app that uses the dependency. They are gathered
  during the same single graph walk as the edges.
- **De-duplicated.** Identical resolved values are emitted once, so two packages
  that both need `-lcurl` pass it once and a shared adapter file is not linked
  twice (which would be a multiple-definition error).
- **Passed through, not interpreted.** Quarry forwards each value as `cave build
  --link <value>`; it does not inspect or validate libraries. Whether a library
  exists is the C toolchain's decision, surfaced as a build error.

### Missing system dependency → actionable error

When a declared library is not installed, the linker fails with a "cannot find
`-l<lib>`" error. The compiler now recognizes this across common linkers (GNU ld
`cannot find -l…`, lld `unable to find library -l…`, macOS `library not found for
-l…`) and reports it as a **missing system dependency** — naming the library and
telling the user to install it (or point at it with `-L<dir>`) — rather than the
generic "C compiler failed on generated code" message, which wrongly implies a
problem with Cave's output. Quarry surfaces the failure and, as always, leaves any
previous `quarry-out` byte-for-byte intact (atomic `cave build -o`).

### What stays deferred

A package registry, fetching packages over the network, version solving, and any
automatic discovery or probing of system libraries (e.g. `pkg-config`). A `link:`
value is taken as given.

## Consequences

Quarry gains a `links` accumulator (an owning `[bytes]`, ADR 0041) threaded
through `collect` alongside the edges, filled from every package's `link:` lines
and emitted as `--link` arguments (de-duplicated) before `-o`. The compiler gains
a missing-library diagnostic. No new manifest *syntax* beyond the `link:` key, and
no change to the dependency-graph rules.

Verified end to end: a package that ships a C adapter and declares
`link:adapter.c` is consumed by a **separate app** from a **clean workspace** and
built from a **different working directory** — the native requirement propagates
transitively and the app runs (a value computed through the C adapter). A
**missing system dependency** (`link:-l<absent>`) fails with the actionable
missing-library error and produces no executable; and after a successful build, a
rebuild whose native requirement has become unsatisfiable fails while the **last
working executable is preserved**. The Quarry build path (including the `links`
accumulator) is sanitizer-clean (ASan+UBSan+Leak).

## Deferred

Registry, network fetch, version solving, and system-library discovery.
