# ADR 0169 — Cave 0.1 beta: release contract

**Status:** Adopted by the owner on 2026-12-12, recorded with the fifth
release candidate. Proposed 2026-12-10; decisions D1–D3 made by the owner on
2026-12-10: D1 (b) prebuilt archive, D2 as drafted, D3 MIT OR Apache-2.0
(the owner approved the licence texts the same day; both files are in the
repository and the archive). A beta is released only when the owner
tags it (`v0.1.0-beta.N`); the tag, not this file, records the release.
The evidence is in `docs/release/beta-0.1-readiness.md` in Cave's source
repository.

## Context

The owner asked how close Cave is to a beta. No beta had been defined: no
release scope, no compatibility promise, and no install path except building
from source. CLAUDE.md puts "compatibility/release policy" in M10. This ADR
proposes moving a small part of that forward, so that the remaining work can
be measured against a finite target instead of the whole roadmap.

## Proposal

### Scope

**Cave 0.1 beta supports command-line tools, local automation and small
data-driven applications on Linux x86-64.** It is built for developers who
already use coding assistants and are comfortable with a new toolchain.

The beta does **not** promise:
- public-facing web services (Records stays loopback-only, with no TLS);
- hosting someone's business, or the founder-starter path (A4 and later);
- threads, async or a stable Magma API;
- a package registry.

### Supported platform and toolchain

- **Target:** Linux x86-64, with glibc. The reference environment is
  Debian 13 (trixie). Binaries built on a newer x86-64 level do not run
  there (see the readiness report), so release builds come from the
  reference environment.
- **Needed on the user's machine:** a C compiler (gcc 14 is tested), and
  the development packages for SQLite, OpenSSL and libcurl when a program
  uses `sqlite`, `tls`/`crypto` or `fetch`.
- **Install (owner decision D1):**
  - **(a) source build:** needs Rust. This is what works today.
  - **(b) prebuilt archive:** the compiler, Quarry, `std` and the docs,
    built in the reference environment. Users then need no Rust.
  - Recommended: (b), with (a) documented for contributors.
  - **Decided (2026-12-10): (b),** built on Debian 13. A binary built on
    the development host did not run on the reference machine, so the
    archive is built there. The C compiler prerequisite is documented,
    and (a) stays for contributors.

### Supported language and library subset

**The subset is what `docs/ai/language-reference.md` documents at the
release tag, minus anything it marks as future or experimental.** Its
"Not yet implemented" section is part of the contract. This ADR does not
repeat that list, so that the two cannot disagree; `known-limitations.md`
summarises it. A feature the reference documents with the note "for
owner review" is in the subset, under the compatibility rules below; the
note means its design record has not yet been confirmed by the owner, and
any refinement must still follow those rules. (Amended 2026-12-11: an earlier draft listed generic
structs, floats and maps as absent. All three were added before the
first candidate, and the reference documents them.)

**Packages in the beta:**

| Package | In the beta? |
|---|---|
| `std`, including `fs`, `args`, `proc`, `sqlite` and `net` | Yes |
| Quartz | Yes |
| Fetch | Yes |
| Granite, Magma, TUI, Records, Dashboard, SMTP, IMAP | No: examples, with no API promise |

### Package workflow

- **Quarry local builds,** with dependency roots given in `quarry.manifest`.
- **Pinning:** a dependency is pinned by checking its source tree out at a
  commit or release tag. A Quarry manifest has no version field, lockfile
  or integrity check in 0.1, and the beta says so. A lockfile with content
  fingerprints is a candidate for 0.2.

### Compatibility (owner decision D2)

**Decided (2026-12-10): adopted as drafted.**

Within the 0.1 beta series:

1. **A program that builds and runs keeps its meaning,** with one
   exception: a fix that brings the compiler or library into line with the
   adopted specification may change observable behavior. Precedent: the
   2026-12-07 struct-literal evaluation-order ruling.
   - Each such change is listed in the release notes, with an example.
2. **A safety fix may reject a program that was accepted.** Safe Cave's
   guarantees come first (CLAUDE.md §1). The release notes name the
   pattern and the rewrite.
3. **Diagnostics:**
   - Codes are never reused or renumbered, as today.
   - Message wording, notes and the `--json` structure may change. The
     JSON keeps its schema versioning (`INTERFACE.md`).
4. **Language changes that accept more programs** go through an ADR.
   Examples are the three open language questions in the readiness report.
   They may land in a later beta, and must not change the meaning of a
   program that was already valid.
5. **The language is not frozen for 1.0.** A later minor release, such as
   0.2, may change the language. It ships with migration notes.

### Versioning

- **Compiler, Quarry and `std` share one version,** starting at
  `0.1.0-beta.1`.
- **Reporting it:** `cave --version` prints it with the commit it was
  built from, and Quarry gains a `--version`. Quarry is a Cave program and
  cannot read its build commit, so it prints only the version; the
  archive's `BUILD-INFO` records the source commit for both. (Amended
  2026-12-10 in review: this first said both report the commit.)
- **Tags:** each beta is a signed or annotated git tag, `v0.1.0-beta.N`.
- **Implemented (2026-12-10):** `cave --version` prints
  `cave <version> (commit <12 hex>)`, from `git rev-parse` at build time,
  or `CAVE_BUILD_COMMIT` for a build from a tree with no `.git`
  (`unknown` otherwise). `quarry --version` (also `-V`, `version`) prints
  `quarry <version>`; a test keeps it equal to the compiler's. The number
  stayed `0.0.1` until the release commit set `0.1.0-beta.1`
  (2026-12-11).
- **Release archive (D1), implemented (2026-12-10):**
  `tools/release/build-archive.sh <new-dir>` writes
  `cave-<version>-linux-<arch>.tar.gz` and its `.sha256`: a release
  `README.md` (`docs/release/ARCHIVE-README.md`), `bin/cave`,
  `bin/quarry`, Quartz and Fetch as source, examples, the language
  reference, `INTERFACE.md`, the specs, the Quarry workflow, this ADR,
  `INSTALL.md`, `BUILD-INFO`, `runtime-dependencies.txt`,
  `MANIFEST.sha256` and `check-install.sh`. The tarball is reproducible
  for a given tree, toolchain and `SOURCE_DATE_EPOCH` (default: the
  commit time). It is built on the reference environment; nothing is
  published by the script.

### Licensing (owner decision D3)

**Decided (2026-12-10): MIT OR Apache-2.0,** matching the README and the
Cargo metadata. The owner approved the licence texts on 2026-12-10, and
`LICENSE-MIT` and `LICENSE-APACHE` are at the repository root. The release
archive ships both.

## Release gates

The beta is ready when all of these pass at the release tag, with the
commands and outputs recorded:

1. **Fresh install.** The documented install, on a reference-environment
   machine that has never had Cave or its build state, builds and runs a
   CLI example and a SQLite example.
2. **Supported applications.** Each one passes both its success and its
   error cases:
   - a file-processing CLI tool;
   - Records on loopback, including persistence across a restart and
     backup;
   - a Quarry consumer.
3. **Package consumption.** A separate repository consumes a pinned
   package and rebuilds to an identical executable.
4. **AI-assisted change.** At least two models from different size
   classes, given only the shipped documentation and compiler, complete a
   representative feature against a held-out grader. Their interventions
   and guesses are recorded.
5. **Policy and docs:** the compatibility policy, a "known limitations"
   page, release notes and licence files are in the tag.

## Consequences

- Part of M10 (the release policy) moves forward. Self-hosting, native
  backends and the A4–A8 gates stay where they are.
- Language questions become entries on a blocker list with evidence,
  rather than open-ended.
- The cost is release engineering: a build of the archive, a version
  scheme, and docs. The readiness report orders the work.
