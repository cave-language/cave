# ADR 0001 — Workspace layout and M1 scope

- Status: Accepted
- Date: 2026-11-24

## Context

The repository began with only `CLAUDE.md`. We need a buildable M0 foundation
(workspace, docs, spec) and a first vertical slice of the compiler (M1) that
compiles a real program to a native executable, per `CLAUDE.md` §10 and §12.

## Decision

**Workspace.** A Cargo workspace with five focused crates, matching the spirit
of the proposed layout in `CLAUDE.md` §5 without creating empty crates:

- `cave-diagnostics` — spans, source map, diagnostics, stable error codes.
- `cave-syntax` — lexer, parser, AST.
- `cave-sema` — name resolution, type checking, and the typed AST (TAST).
- `cave-codegen-c` — the C backend.
- `cave-cli` — the `cave` binary.

A dedicated `cave-ir` crate and CFG are **deferred** to M2, when ownership and
region analysis need them. For M1 the TAST produced by `cave-sema` is the typed
intermediate representation and is sufficient. This avoids speculative
structure.

**M1 language subset.** Scalars `i32`, `i64`, `bool`; `let`/`var`; arithmetic,
comparison, logical, unary operators; `if`/`else`/`while`; functions with
parameters, returns, and recursion; a `print` builtin. No aggregates, no
references, no heap (those are M2+). See `docs/spec/`.

**No external dependencies.** The compiler uses only the Rust standard library.
This keeps builds reproducible and offline, and satisfies "dependencies
sparingly."

**Rust safety.** Compiler crates use `#![forbid(unsafe_code)]`.

## Consequences

- A working, testable end-to-end compiler exists immediately, giving every
  later feature an execution oracle.
- Splitting `cave-ir` later is a mechanical refactor once its shape is driven by
  real analysis needs.
- Avoiding dependencies means re-implementing small utilities (e.g. a temp
  directory), which is acceptable at this scale.

## Verification

`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -D
warnings`, and `cargo test --workspace` all pass. Example programs in
`examples/` build and run via `cave run`.
