# ADR 0079 — A small Linux developer preview

Status: adopted. Frames the near-term deliverable: make Cave **easy to try from a
clean Linux checkout**, led by two one-command experiences that already exist and
are verified — the full-stack dashboard demo (ADR 0074) and the "show me why"
placement walkthrough (ADR 0075–0078). It is a packaging/experience milestone, not
a language change: it adds no semantics and no flags.

## Context

The ecosystem now has the two things the preview needs:

- a **real application** that runs from one command — the mail-dashboard pipeline
  (synthetic log → counting → SQLite → HTTP over loopback TLS → a terminal UI),
  all native Cave built with Quarry (ADR 0074); and
- a way for a developer or a coding agent to **ask the compiler why** a buffer got
  its backing, compare a different placement strategy, and measure whether a move
  the compiler says *would* happen actually helps (ADR 0075–0078, with the
  end-to-end workflow written up in `examples/dashboard-demo/README.md`).

What was missing is framing: the top-level `README.md` led with a feature list,
not an experience, so a newcomer had no obvious "try this" path. Together the two
showcases make a concrete, honest pitch — **Cave can build a real application and
explain a compiler decision using evidence anyone can verify** — without any
performance or production-readiness claim.

## Decision

- **The preview surface is exactly those two one-command experiences, from a clean
  checkout, on Linux:** `examples/dashboard-demo/run.sh` (builds the compiler and
  Quarry, builds the packages, runs the pipeline, checks the fixture) and the
  placement walkthrough (`quarry analyze … --explain … --compare …`, then the
  `bench/` measurement scripts). The top-level `README.md` now **leads** with both,
  immediately after the one-paragraph intro.
- **Linux first.** The preview targets Linux with `cargo`, a C compiler, the
  `openssl` CLI, and the libraries `std` binds (`libssl`/`libcrypto`,
  `libsqlite3`, `libcurl`). No other platform is claimed.
- **Scope discipline.** New analysis flags and package-manager features are
  **parked** while the clean-checkout experience is made easy and kept reliable.
  This records the owner's direction; it is not a freeze on bug fixes or on the
  documentation/verification that keeps the two showcases honest.
- **No renamed roadmap milestone.** The preview rides on the existing M3–M5
  progress (CLAUDE.md §14); it does not rename or re-gate M0–M10. It is a
  cross-cutting "make it tryable" deliverable, consistent with the AI-first and
  real-workload goals already in the constitution.

## Verification

Run end to end on the development machine (Gentoo Linux) for this slice:

- `examples/dashboard-demo/run.sh` → serves `/counts` over loopback TLS and the
  headless TUI reads back `3 2 1 1 0`, printing
  `OK: displayed counts match the fixture` (exit 0). The CI test
  `dashboard_demo_tui_shows_fixture_counts_over_tls` exercises the same pipeline.
- The README's step-2 command, verbatim —
  `./quarry-bin analyze --compiler target/release/cave --manifest
  packages/dashboard/app/quarry.manifest --explain main.cave:186 --compare
  data-stack` — reports the response buffer as heap, ineligible (mut-borrowed at
  `main.cave:187:19`), **would NOT move** under `data-stack` (exit 0).
- The full walkthrough's measured case (`bench/cases/dead_temporary_used.cave`,
  gcc 16.2.1, `-O2`, min/median of 5 runs): heap → data-stack runtime median
  **34.8 ms → 18.8 ms**, allocator calls **4,000,000 → 4**, peak RSS flat; identical
  output under both.

513 workspace tests pass; this slice changes only documentation.

**Second-machine rehearsal (Debian 13).** The two README commands were then run
**verbatim on a second, clean Linux machine** — a different distro and toolchain
from the development box — from an empty build directory (a `git bundle` of
`a8839c2`, cloned fresh; the machine has no access to the git server). Environment:
Debian GNU/Linux 13 (trixie), x86-64; gcc 14.2.0 (Debian 14.2.0-19); cargo 1.100.0
(rustup); OpenSSL 3.5.9. `examples/dashboard-demo/run.sh` built the compiler,
Quarry, and the three packages, served `/counts` over loopback TLS, and the
headless TUI read back `3 2 1 1 0` → `OK` (exit 0). The step-2 command, verbatim,
reported the response buffer as heap, ineligible (mut-borrowed at
`main.cave:187:19`), **would NOT move** under `data-stack` (exit 0). The run
exposed **one** missing prerequisite the original README did not name: a minimal
Debian 13 has the runtime libraries (`libssl.so.3`, `libcrypto.so.3`,
`libsqlite3.so.0`, `libcurl.so.4`) but **not** the unversioned `.so` linker
symlinks the build links against — fixed by naming the development packages
(`libssl-dev libsqlite3-dev libcurl4-openssl-dev`) in the prerequisites, with the
other-distro equivalent and the `rustup` → `. "$HOME/.cargo/env"` note for
non-login SSH shells. With that one `apt-get install`, both commands produced the
documented output on the first try. **Debian 13 (trixie) x86-64: verified.**

## Consequences

A newcomer or agent landing on the repository has a verifiable first experience:
build and run a real app, then watch the compiler justify a memory decision and a
benchmark confirm (or decline) it. The pitch rests on reproducible evidence, not
assertion. Because the preview is documentation and sequencing over existing,
tested features, it carries no new safety surface.

## Deferred

A single installer or prebuilt binaries; a hosted or one-click "try it"; non-Linux
support; and any additional showcases. New analysis flags and package-manager
features are parked (not cancelled) until the preview experience is solid.
