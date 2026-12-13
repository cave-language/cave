# Pinning a Quarry dependency (0.1 beta)

A Quarry manifest names each dependency by the path of its source root.
There is no version field, lockfile or integrity check in 0.1 (ADR 0169),
so **a dependency is pinned by the source tree the path points at.** Keep
that tree fixed, and the build is fixed: the same tree, compiler and C
compiler give a byte-identical executable.

## Option 1: vendor the package into your repository (recommended)

Copy the package's source from the release archive into your repository
and commit it. The pin is then your own commit history.

```text
myapp/
  quarry.manifest        # dep:quartz=../vendor/quartz/src
  src/main.cave
vendor/
  quartz/                # copied from <archive>/packages/quartz
```

`myapp/quarry.manifest`:

```text
dep:quartz=../vendor/quartz/src
entry:src/main.cave
```

`myapp/src/main.cave`:

```cave
use quartz::append_json_string
use fs::write_all

fn main() -> i32 {
    var out: bytes = seq_new()
    let s = "Tom & Jerry"
    append_json_string(&mut out, &s)
    push(out, 10)
    if !write_all(1, &out) {
        return 1
    }
    return 0
}
```

Build and run, with the archive's `bin` on `PATH`:

```sh
quarry build --compiler "$(command -v cave)" --manifest myapp/quarry.manifest
./myapp/quarry-out        # prints "Tom & Jerry" as a JSON string
```

Record which archive the package came from (its `BUILD-INFO` names the
version and source commit), for example in a line of your README.

## Option 2: a checkout of the Cave repository at a fixed commit

Clone the Cave repository beside your project, check out the release tag
or a commit, and point the manifest into it:

```text
dep:quartz=../cave-pinned/packages/quartz/src
```

This pins every package in the tree at once, not one package. Moving the
checkout to another commit changes the dependency; nothing in Quarry
notices.

## Finding a package's API

```sh
quarry analyze --compiler "$(command -v cave)" --manifest myapp/quarry.manifest --inspect quartz
```

lists the package's public items with their signatures, from the compiler.
Each package's `README.md` describes it.

## What 0.1 does not do

- No version numbers or ranges in a manifest, and no resolver.
- No lockfile or content fingerprints: Quarry does not detect that a
  vendored package was edited. A lockfile with fingerprints is a candidate
  for 0.2.
- No registry and no download: every dependency is a local path.
