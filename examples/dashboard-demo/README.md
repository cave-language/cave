# Cave dashboard demo — a reproducible full-stack run

One command builds and runs the whole Cave mail-dashboard pipeline from a clean checkout,
over loopback TLS, and checks the result against a known fixture:

```sh
examples/dashboard-demo/run.sh
```

It ends with `OK: displayed counts match the fixture` (exit 0) or `FAIL` (exit 1).

## What it does

```
examples/dashboard-demo/sample-maillog.log   a small synthetic Postfix log (10 lines)
   │
   ▼  Maillog            count delivery events                      native Cave over std fs
   ▼  dashboard end2end  store the five counts in SQLite            Cave over std sqlite
   ▼  Granite + TLS      serve GET /counts over HTTPS on loopback   Cave HTTP, OpenSSL records
   ▼  counts TUI  show   fetch over TLS, parse JSON, print counts   Cave: Fetch + Quartz + tui
```

Every box is native Cave built with **Quarry**, the Cave package tool (itself a Cave
program the compiler bootstraps). The only non-Cave pieces are the libraries `std` binds
behind its narrow shims — OpenSSL (TLS), SQLite (storage), libcurl (the HTTP client) —
and the `openssl` CLI used once to mint a throwaway certificate.

The fixture's known counts are **sent=3, deferred=2, bounced=1, malformed=1,
oversized=0** (three `status=sent` lines, two `deferred`, one `bounced`, one line
truncated at `, status=`; an `expired` line and the non-delivery lines are ignored). The
script asserts the counts the TUI displays equal these.

## The six steps

1. `cargo build --release` — the `cave` compiler.
2. `cave build quarry/quarry.cave` — the `quarry` tool.
3. `quarry build …` — Maillog, the dashboard, and the counts TUI.
4. `dashboard end2end <log> <db> demo` — count with Maillog, store in SQLite, read back.
5. `openssl req …` + `dashboard serve … <cert> <key>` — serve `/counts` over HTTPS.
6. `counts-tui show <port> <cert>` — fetch over TLS and print the counts; compare.

## Watch the live terminal dashboard

Steps 1–5 leave a server running; point the interactive TUI at it (over the same TLS
endpoint — pass the cert as the last argument):

```sh
packages/tui/app/quarry-out <port> 300 2000 <cert.pem>
```

Keys: `r` refresh, `up`/`down` move the selection, `q` (or `Ctrl-C`) quit. A failed or
slow refresh keeps the last good numbers on screen with a `FAILED` status.

## Show me why: the compiler's reason, then the benchmark

The demo is also the substrate for the question an agent or developer actually
asks about placement: *where does this buffer live, would a different strategy
move it, and — if it would — does moving it help?* Cave answers the first two
**statically**, from the build planner, without producing an executable; a
benchmark answers the third. Two allocations show both halves of the answer.

Point `cave` and `quarry` at the binaries the demo already built
(`cave = target/release/cave`, the bootstrapped `quarry` tool); the benchmark
scripts read `CAVE` for the compiler.

### 1. A buffer the compiler proves no strategy moves (the dashboard)

`send_json` builds the `/counts` response body. Ask why it is on the heap,
straight from the dashboard's manifest — the same dependency graph a build uses,
no hand-written flags:

```sh
quarry analyze --compiler target/release/cave \
  --manifest packages/dashboard/app/quarry.manifest \
  --explain main.cave:186 --compare data-stack
```

```
  buffer         seq<u8>  (in fn main::send_json)
  allocated at   packages/dashboard/app/src/main.cave:186:23
  backing        heap
  data-stack     ineligible — mut-borrowed
  caused by      packages/dashboard/app/src/main.cave:187:19 (mut-borrow)
  reason         strategy-heap (the current build places every sequence on the heap …)
  hypothetical   under `data-stack` (not built): heap (ineligible-heap-fallback)
  would move?    would NOT move it (ineligible: mut-borrowed)
```

The buffer is `&mut`-borrowed by `build_json(c, &mut body)` at `main.cave:187`,
so it is **ineligible** for the data stack — and the comparison shows it would
stay on the heap under `data-stack` too. **There is nothing to benchmark:** the
compiler has already proved no strategy moves it. That is the point of asking
first.

### 2. A buffer the compiler says *would* move — so we measure it

A bounded per-iteration temporary that does real work is the opposite case.
`bench/cases/dead_temporary_used.cave` fills a fresh `[i32]` each inner iteration
and feeds its contents into the result:

```sh
target/release/cave analyze bench/cases/dead_temporary_used.cave \
  --explain 11 --compare data-stack
```

```
  backing        heap
  data-stack     eligible
  reason         strategy-heap (the current build places every sequence on the heap …)
  hypothetical   under `data-stack` (not built): data-stack (cost-model-data-stack (loop temporary))
  would move?    WOULD move this buffer: heap -> data-stack
```

Eligible *and* selected by the adaptive cost model (it is a reclaimed loop
temporary). The compiler says the strategy would move it — now measure whether
that helps, under two **actual** builds:

```sh
CAVE=target/release/cave bench/alloc_compare.sh bench/cases/dead_temporary_used.cave  # allocator calls
CAVE=target/release/cave bench/time_compare.sh  bench/cases/dead_temporary_used.cave  # runtime + peak RSS
```

Measured on the development machine (Gentoo Linux, gcc 16.2.1, `-O2`; min/median
of 5 runs). These are reproducible measurements, **not** a superiority claim —
re-run on your hardware:

| backing | allocator calls | runtime (median) | peak RSS (median) |
|---|---:|---:|---:|
| heap (the build) | **4,000,000** | 34.8 ms | 7636 KB |
| data-stack (adaptive) | **4** | **18.8 ms** | 7628 KB |

Moving the buffer the compiler said it would move makes the loop **~1.85×
faster** and collapses allocator traffic from four million calls (a
malloc/realloc/free per iteration) to **four** (two backing-block acquisitions,
reclaimed per iteration — ADR 0016). Peak RSS is **flat**: the win is bounded, no
memory cost. Both builds print the identical result (`-1291967296`), so this is
the same program measured two ways, not two programs.

### Why this is the distinction that matters

- **Eligibility** (can it move?) and **selection** (would the adaptive strategy
  pick it?) are program facts the compiler reports *before* any build — the
  dashboard buffer fails the first test, the loop temporary passes both.
- **The measured effect** (does moving it help?) is a separate question a
  benchmark answers — and only worth asking once the compiler says a strategy
  *would* move the buffer.

One caution the benchmark harness itself documents (`bench/README.md`): for a
temporary whose contents are *trivially* used (e.g. `loop_temporary.cave`, where
the one value read is constant-foldable), `-O2` deletes the unused heap
allocation outright, so heap measures faster even though `analyze` still reports
"would move". That deletion is a **real optimizer win for that program** — the
cheapest allocation is the one you never make — so it is not a placement error.
It is simply a poor benchmark for *isolating allocator behavior*, because the
allocation being compared no longer runs. That is why the measured case above
feeds the sequence's contents into the result: once the allocation is observably
used it cannot be elided, so the measurement reflects the placement choice rather
than the optimizer. The compiler can tell you what it *would* change; a benchmark
on an observably-used allocation tells you whether it helped.

## Requirements

`cargo`, a C compiler (`cc`), the `openssl` CLI, and the libraries the Quarries link:
`libssl`/`libcrypto`, `libsqlite3`, `libcurl`. Linux, loopback only.

## Local Linux stage

From an empty working directory, invoke the checkout's
`examples/dashboard-demo/stage.sh /path/to/new-stage`. The destination must not
exist and its parent must already exist. The script builds the compiler in a
temporary directory and stages `bin/maillog`, `bin/dashboard`, `bin/counts-tui`,
`assets/sample-maillog.log`, `run.sh`, and `runtime-dependencies.txt`. It needs
the source-build prerequisites below and does not install or publish anything.
Run `/path/to/new-stage/run.sh` from any working directory to exercise the
fixture over loopback TLS. It creates and removes a temporary database and TLS
credentials. The executable layout depends on the host loader and libraries;
`runtime-dependencies.txt` describes them and `ldd bin/*` shows the actual
resolved dependencies. The launcher diagnoses missing libraries before starting.
Before inspecting dependencies, it checks that `bin/maillog`, `bin/dashboard`,
and `bin/counts-tui` are executable regular files. If one is missing or not
executable, it identifies the path on stderr; restore it from a fresh stage.
This permission check does not establish that a binary can actually run, is
compatible with the host, or has not been changed after the check.
If `assets/sample-maillog.log` is missing or unreadable, it exits before invoking
the dashboard and identifies the asset on stderr; restore it from the dashboard
demo fixture in the checkout. The staging integration test checks this missing
fixture case; it does not establish that every staged asset is valid or readable.
The launcher needs an `openssl` CLI whose `req` command supports `-addext`. If
certificate generation fails, it exits nonzero without starting the dashboard
server, removes its temporary directory, and prints on stderr:
`stage: certificate generation failed; check the OpenSSL installation and that it supports req -addext`.
OpenSSL's own output stays suppressed, and any nonzero exit of that command gets
this message, so it does not identify the underlying cause. Fixture counting and
storage have already run at that point. This check covers only that command; it
does not establish general runtime or target compatibility.
The staging integration test (`crates/cave-cli/tests/dashboard_stage.rs`) also
moves a completed stage to a new path, removes its original path, and runs the
moved `run.sh` from an unrelated working directory. Build-tool names (`cargo`,
`rustc`, `cc`, `gcc`, `clang`, `make`, `ld`, `cave`, `quarry`) are intercepted by
stand-ins that record any invocation and fail; the launch must succeed without
them. The test uses the host runtime libraries and tools (`ldd`, `openssl`, and
the system loader and libraries) from the normal PATH. It does not establish
isolation from the source tree, compatibility on other hosts, or completion of
the Linux packaging gate. The loopback launch is skipped if sockets are
unavailable, which is incomplete verification.

With the same source, toolchain, libraries and build environment, independent
stages are checked for identical file bytes on the build host. This is not a
cross-distribution or cross-toolchain binary reproducibility guarantee; no
libraries are bundled. The layout is an experimental local artifact, not an
installer or a supported binary distribution.

## Linux packaging inventory

From an empty working directory, run the checkout's
`examples/dashboard-demo/check-prerequisites.sh` by path. It checks `cargo`,
`rustc`, `openssl`, and `${CC:-cc}`; compiles and links small C11 probes for
OpenSSL (`-lssl -lcrypto`), SQLite (`-lsqlite3`), and libcurl (`-lcurl`).
It reports each missing tool or failed header/link probe and exits 1 on failure,
0 on success, or 2 if it cannot create scratch space. It writes only temporary
probe files and removes them; it installs nothing and does not run the demo.
A successful probe is not a full build, runtime loader, version compatibility,
or network test. `CC` is one executable name or path, as for Cave's build.
Cargo and rustc must support the workspace's Rust 1.74 minimum; the probe checks
availability, not versions. The demo also needs Bash, standard Unix utilities,
a writable checkout and scratch directory, and loopback networking. The optional
measurement scripts have additional requirements documented in `bench/README.md`.

The source build produces `target/release/cave`, a temporary Quarry executable,
and `quarry-out` executables in the three app directories. Cave embeds its built-in
C shims; programs using the relevant bindings link the system libraries above,
and dynamically linked builds also need their runtime libraries and loader.
The demo reads `sample-maillog.log` and the package sources/manifests; it creates
its SQLite database, loopback certificate, private key and port file in scratch
space. Those generated files are disposable, not assets to ship. The fixture is
synthetic; the demo's certificate is created locally for that run.

ADR 0079 records complete preview rehearsals on Gentoo Linux and Debian 13
(trixie) x86-64, including gcc 14.2.0 and OpenSSL 3.5.9 on Debian. The
prerequisite probe itself was also run from an empty directory on Gentoo Linux
x86-64 (gcc 16.2.1, cargo/rustc 1.99.1, OpenSSL 3.5.9, glibc 2.43).
This is a source-build inventory, not a claim of a portable binary distribution.
Installer or archive format, binary distribution, supported distributions and versions,
and upgrade/uninstall policy remain owner decisions.

## Verified in CI

`crates/cave-cli/tests/e2e.rs::dashboard_demo_tui_shows_fixture_counts_over_tls` runs the
same pipeline (build → count → store → serve TLS → TUI `show`) and asserts the displayed
counts equal the fixture.
