# Installing Cave from the release archive

This is the install path chosen for the 0.1 beta (ADR 0169, decision D1):
a prebuilt archive for Linux x86-64 with glibc, built on Debian 13. Rust is
not needed. Contributors who build from source should follow `README.md`
in Cave's source repository instead.

## 1. Prerequisites

Cave compiles through C, so every machine that builds Cave programs needs a
C compiler. On Debian 13, as root:

```sh
apt install gcc
# only for programs that use sqlite, tls/crypto or fetch:
apt install libsqlite3-dev libssl-dev libcurl4-openssl-dev
```

gcc 14 is the tested compiler. `runtime-dependencies.txt` in the archive
lists the system libraries `bin/cave` and `bin/quarry` were linked against.

## 2. Check and unpack

```sh
sha256sum -c cave-0.1.0-beta.3-linux-x86_64.tar.gz.sha256
tar xzf cave-0.1.0-beta.3-linux-x86_64.tar.gz
cd cave-0.1.0-beta.3-linux-x86_64
./check-install.sh
```

`check-install.sh` checks every file against `MANIFEST.sha256`, then builds
and runs two examples with your C compiler. It prints a line starting with
`OK:` when the install works.

The directory can live anywhere. Put its `bin` on your `PATH`:

```sh
export PATH="$PWD/bin:$PATH"
cave --version      # cave <version> (commit <hex>)
quarry --version
```

## 3. First program

```sh
cat > hello.cave <<'CAVE'
fn main() -> i32 {
    print(42)
    return 0
}
CAVE
cave run hello.cave           # prints 42
cave build hello.cave -o hello && ./hello
cave check hello.cave --json  # structured diagnostics for tools and agents
```

`cave explain E0300` explains any diagnostic code.

## 4. Packages in the archive

`std` is built into `cave`. The beta packages ship as source under
`packages/`, and a program names them with `--dep`:

```sh
cave run --dep quartz=packages/quartz/src examples/quartz_json_object.cave
```

Quartz (reading and writing JSON, escaping HTML) and Fetch (an HTTP/HTTPS client) are in the beta.
For multi-package projects, `quarry` builds from a `quarry.manifest`; see
`docs/quarry-workflow.md`. That document also describes paths in the
Cave source repository, such as `quarry/example`, which are not in this
archive. A dependency is pinned by keeping its source at a
fixed commit or release, as `docs/release/pinning.md` shows; there is no
registry.

## 5. Where to read next

- `docs/ai/language-reference.md`: the supported language, including its
  "Not yet implemented" list. This is also the reference to give a coding
  assistant.
- `docs/ai/INTERFACE.md`: the machine-readable interfaces (`check --json`,
  `analyze`, Quarry queries).
- `docs/release/0169-beta-0-1-release-contract.md`: what the beta promises,
  including the compatibility rules.
- `docs/release/getting-started-cli.md`: a complete command-line tool,
  explained.
- `docs/release/known-limitations.md`: what 0.1 does not do.
- `docs/release/pinning.md`: keeping a dependency fixed.
- `BUILD-INFO`: the version, source commit and build toolchain of this
  archive.
