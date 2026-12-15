# Cave 0.1 beta

Cave is a statically typed, native systems programming language with
deterministic memory management and no tracing garbage collector. It
compiles through C. This archive is the 0.1 beta for Linux x86-64: the
`cave` compiler with `std` built in, the `quarry` package builder, the
Quartz and Fetch packages as source, examples and documentation.

The 0.1 beta is for command-line tools, local automation and small
data-driven applications, for developers who use coding assistants. It
is not for public-facing web services.

## Start here

- `INSTALL.md`: prerequisites (a C compiler, and some development
  libraries for SQLite, TLS and HTTP), installing, and
  `check-install.sh`.
- `RELEASE-NOTES.md`: what is in this release and what changed.
- `docs/release/getting-started-cli.md`: a complete command-line tool,
  step by step.
- `docs/ai/quick-reference.md`: a short tour in tested programs,
  and the common errors. Read this first.
- `docs/ai/language-reference.md`: the supported language and library.
  Give this file to a coding assistant. Its "Not yet implemented"
  section lists what to avoid.
- `docs/release/known-limitations.md`: what 0.1 does not do.
- `docs/release/0169-beta-0-1-release-contract.md`: the release
  contract, including the compatibility rules for the 0.1 series.
- `docs/ai/INTERFACE.md`: machine-readable diagnostics (`cave check
  --json`), `cave analyze`, and Quarry's package queries.
- `docs/quarry-workflow.md` and `docs/release/pinning.md`: building
  with packages, and pinning a dependency.
- `docs/spec/`: the language specifications.
- `examples/`: small programs, and two SQLite examples.

`BUILD-INFO` names the source commit this archive was built from, and
`MANIFEST.sha256` lists a checksum for every file.

## Licence

Cave is licensed under the Apache License, Version 2.0. See `LICENSE`.
