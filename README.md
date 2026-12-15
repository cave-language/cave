<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://cavelang.org/assets/brand/cave-logo-dark.svg?v=282">
    <img src="https://cavelang.org/assets/brand/cave-logo.svg?v=282" alt="Cave" width="282" height="120">
  </picture>
</p>

<p align="center"><strong>Cave</strong><br>
<em>Built from bedrock, engineered for speed.</em></p>

<p align="center">
  <a href="docs/STATUS.md">Status</a> &nbsp;·&nbsp;
  <a href="docs/spec/grammar.md">Grammar</a> &nbsp;·&nbsp;
  <a href="docs/spec/semantics.md">Semantics</a> &nbsp;·&nbsp;
  <a href="docs/spec/memory.md">Memory&nbsp;model</a> &nbsp;·&nbsp;
  <a href="docs/DECISIONS.md">Decisions</a> &nbsp;·&nbsp;
  <a href="examples">Examples</a>
</p>

<hr>

Cave is an experimental, statically typed, native systems programming language
exploring **deterministic memory management without a tracing garbage
collector**: it separates semantic ownership and lifetimes from physical
allocation placement, and aims to make efficient memory management a compiler
responsibility wherever it can be proved safe, while keeping every remaining
cost and restriction visible to the programmer.

This repository implements **M0–M2 complete** and work through **M3–M5 in
progress**. See `docs/STATUS.md` for exactly what works, commit by commit, and
`CLAUDE.md` for the full vision and roadmap.

## Install the Linux beta

Download `cave-0.1.0-beta.3-linux-x86_64.tar.gz` and its `.sha256` file from
the repository’s Releases page. The archive includes the Cave compiler,
Quarry, examples, and the language reference. See the [install instructions](docs/release/INSTALL.md)
and [beta.3 release notes](docs/release/RELEASE-NOTES.md).

## Try the Linux developer preview

Two commands show what Cave is for today: it builds a **real application**, and it
**explains a compiler decision** with evidence you or a coding agent can
verify, all from a clean Linux checkout.

**1. Build and run a real app with one command.** Quarry builds the full
mail-dashboard pipeline in Cave (synthetic Postfix log → event counting → SQLite → an HTTP server over loopback
TLS → a terminal UI). The demo checks it against a known fixture.

```sh
examples/dashboard-demo/run.sh      # ends with "OK: displayed counts match the fixture"
```

**2. Ask the compiler *why*, then measure.** Point the same build at one of its
allocations to see why it lives where it does, where another strategy would
place it, and whether moving it helps.

```sh
# one-time setup (the demo above already built `cave`; this builds the quarry tool):
cargo build --release
./target/release/cave build quarry/quarry.cave -o quarry-bin

# why is the dashboard's response buffer on the heap? (asked from its manifest, no flags)
./quarry-bin analyze --compiler target/release/cave \
    --manifest packages/dashboard/app/quarry.manifest \
    --explain main.cave:186 --compare data-stack
#   -> heap; ineligible (mut-borrowed at main.cave:187); would NOT move under data-stack
```

The compiler answers from the build planner, without producing an executable; a
benchmark settles whether a move it says *would* happen is actually worth it. The
example of a bounded loop that runs **~1.85× faster** on the data stack with
a **million-fold** drop in allocator calls is in the "Show me why" section of
[examples/dashboard-demo/README.md](examples/dashboard-demo/README.md).

**Prerequisites (Linux).** Rust (`cargo`), a C compiler, the `openssl` CLI, and
the **development packages** for OpenSSL, SQLite, and libcurl. The source build
links against all three, so the runtime libraries alone are not enough. On
Debian/Ubuntu:

```sh
sudo apt-get install libssl-dev libsqlite3-dev libcurl4-openssl-dev
```

On other distributions, install the equivalent development packages (often named
`openssl-devel`/`sqlite-devel`/`libcurl-devel`). If you installed Rust with
`rustup`, a non-login shell (such as a plain `ssh` command) may need
`. "$HOME/.cargo/env"` to put `cargo` on `PATH`.

Before building, run `examples/dashboard-demo/check-prerequisites.sh` from any
directory to check the local toolchain and development libraries without installing
software. See the [preview inventory](examples/dashboard-demo/README.md#linux-packaging-inventory)
for runtime assets, tested platforms, and unresolved packaging decisions.

New analysis flags and package features are parked while this clean-checkout
experience is made easy to try (see ADR 0079).

## What works today

A working compiler for `i32`/`i64`/`u8`/`bool`, `let`/`var`, arithmetic/
comparison/logical operators, `if`/`else`/`while`, functions (with recursion),
and a `print` builtin, with the following features.

- **Aggregates** include nominal structs and fixed arrays `[T; N]` with field access,
  bounds-checked indexing, mutation, and value-copy semantics.
- **References** use `&T`/`&mut T` with independently verified borrow
  checking (no use-after-free, aliasing, or double-free in safe code).
- **Dynamic sequences, bytes, and strings** are owning values with move/drop
  tracking and **adaptive memory placement** (heap, or a function-scoped data
  stack when the compiler proves it eligible, ADR 0014).
- **Tagged unions** support exhaustive `match`, and `Option`/`Result` support
  `?` error propagation.
- **Modules** use one file per module and `use` for imports. The C FFI uses `extern "C"`.
- **Quarry** is Cave's package tool, itself written in Cave, for local
  dependency builds (see [docs/quarry-workflow.md](docs/quarry-workflow.md)).

Everything lowers through a verified typed control-flow-graph IR
(`cave ir <file>`) to a native executable via a portable C backend.

```cave
fn fib(n: i32) -> i32 {
    if n < 2 { return n }
    return fib(n - 1) + fib(n - 2)
}

fn main() -> i32 {
    print(fib(10)) // prints 55
    return 0
}
```

## Build and use

Requirements: a stable Rust toolchain and a C compiler (`cc`, or set `$CC`).

```sh
cargo build --release                      # build the `cave` driver
./target/release/cave run examples/fib.cave   # compile and run
./target/release/cave check examples/hello.cave
./target/release/cave build examples/widths.cave -o widths
./target/release/cave explain E0302        # explain a diagnostic code
```

CLI summary:

| Command | Purpose |
|---|---|
| `cave check <f.cave>` | parse + type-check, report diagnostics |
| `cave build <f.cave> [-o out] [--emit-c] [--release] [--keep-c]` | compile to a native executable (or emit C) |
| `cave run <f.cave> [options] [-- args...]` | compile and run; forwards arguments and the exit code |
| `cave explain <CODE>` | explain a diagnostic code |

For example, `cave run app.cave --release -- "a b" --release` passes two
arguments to the program. Without `--`, arguments are compiler options or the
input file; an empty tail passes no arguments. Option operands can themselves be
`--`. Arguments after the delimiter pass directly as OS arguments without a
shell or UTF-8 conversion (raw bytes on Unix); `args::get` copies those bytes
into the caller-owned buffer. Argument zero is the generated executable path.

(Also: `cave ir <f.cave>` dumps the typed IR, and `cave analyze` reports memory/
borrow facts. `cave build --help` lists all options, including `--no-direct-locals`
and the experimental `--experimental-placement data-stack`.)

## Quarry (local package builds)

Quarry is Cave's package tool, written in Cave. Build it with the `cave` driver,
then use it to build a multi-package project from manifests:

```sh
./target/release/cave build quarry/quarry.cave -o quarry-bin   # not `-o quarry` (a directory)
./quarry-bin build --compiler ./target/release/cave \
    --manifest quarry/example-chain/app/quarry.manifest        # transitive app → greet → format
./quarry/example-chain/app/quarry-out                          # prints 42
```

See [docs/quarry-workflow.md](docs/quarry-workflow.md) for the manifest format,
transitive dependencies, and package identity.

## Repository layout

```
crates/
  cave-diagnostics/  spans, source map, diagnostics, error codes
  cave-syntax/       lexer, parser, AST
  cave-sema/         name resolution, type checking, typed AST (TAST)
  cave-ir/           typed control-flow-graph IR, verifier, printer
  cave-codegen-c/    C backend
  cave-cli/          the `cave` binary
docs/
  STATUS.md          current progress, limitations, next steps
  DECISIONS.md       index of architectural decisions
  adr/               individual decision records
  spec/              grammar, semantics, memory model
  quarry-workflow.md the Quarry local-build workflow
std/                 embedded stdlib modules (std, fs, proc, args) + C shims
quarry/              the Quarry package tool (quarry.cave) and worked examples
examples/            runnable Cave programs
assets/              branding (logo images)
```

## Developing

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The test suite includes compile-and-run end-to-end tests (which need a C
compiler and skip when none is present) and compile-fail tests that assert
stable diagnostic codes.

## Status and caveats

Cave is early and experimental. Aggregates, references with borrow checking,
owning sequences/strings, enums with `match`, modules, C FFI, and the adaptive
heap/data-stack placement that is the point of the language are implemented,
as are generic structs and functions, `f64` and hash maps; traits,
concurrency/async, native backends, and the package registry are future
milestones (see `docs/STATUS.md` and `CLAUDE.md`). No performance claims
are made beyond the documented, reproducible micro-benchmarks in `bench/`.

## License

Cave is licensed under the [Apache License, Version 2.0](LICENSE).
