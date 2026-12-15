# Cave 0.1 beta — readiness assessment (2026-12-10)

This assesses the release contract of ADR 0169 (proposed 2026-12-10,
adopted by the owner 2026-12-12). The fifth candidate shipped as `v0.1.0-beta.1`.

## Verified release 0.1.0-beta.3 (2026-12-15)

The Apache-2.0 release was reviewed at Gitea source commit
`cf4ca78386471707798b2c94f045a52e928621a5`. Gitea received the source
first. The incremental GitHub mirror published 219 source changes as
`c7a2ce209476c008aac27c49db5f16b59cd6d818`. The public tree differs
only by the two repository-internal agent instruction files. Clean clones
of both commits passed formatting, strict workspace clippy and the full
workspace suite (1,271 passed, 0 failed, 1 existing SQLite test ignored).

The Debian 13 reference build used the public commit, rustc 1.100.0 and
GCC 14.2.0. The archive is `cave-0.1.0-beta.3-linux-x86_64.tar.gz`.
Its SHA-256 is
`0c4a223a0e777c5c1da54c54687bb721f081980477645f550cb3db134f24efa5`.
`BUILD-INFO` names the full public commit and records a clean source tree.

| ADR 0169 gate | Observed result |
|---|---|
| 1. Fresh install | The published compiler source produced Cave `0.1.0-beta.3 (commit c7a2ce209476)` and Quarry `0.1.0-beta.3`. The install check printed 45. SQLite returned rows 1 and 3, and exited 2 for a missing binding. |
| 2. Supported applications | The worked CLI counted 3 and 85 lines, passed its tests and exited 1 for a missing file and 2 on usage. Quartz's exact UTF-8 output matched, and omitting its dependency produced E0600. Records served, persisted data across restart and backed up. |
| 3. Package pinning | Two independent pinned Quartz builds produced identical binaries with SHA-256 `528df2cde9df2fb1bd475d1a3b937c6c3ed6dc4c44b569e7c4086b5cfcbc36fc`. The missing dependency exited 1. |
| 4. AI-assisted change | Both independently rebuilt two-module inventory CLIs passed 40/40 held-out checks for stdout, stderr and exit status. Neither model received a human intervention. |
| 5. Policy and docs | All 36 manifest entries verified and covered every payload file. The release notes, limitations, ADR 0169 and Apache `LICENSE` matched the public commit byte for byte. |

Gates 1–3 used five fresh Debian 13.8 containers, uid 65534, without
Rust and with networking restricted to loopback. Each verified the archive
against the companion checksum. Gate 4 reused the frozen Stocktake task
and grader from beta.2 with fresh model sessions and separate archive
copies. The grader SHA-256 was
`0d0907045a3d985f1a1a0c54a8bb379ce253dbbf7c2a75c42030e00102435e69`.

The larger model (`gpt-6.3-astra`) reported two E0300 errors in its
first check after assuming `&bytes` accepted slices. It changed its
parameter to `&[u8]`, then checked, built and tested the result.
The smaller model (`gpt-6-luna`) reported four type errors from using
byte-slice helpers with text literals. It switched to the text helpers
and verified the parsing and map APIs with the shipped docs and compiler.
These development details are self-reported. The scores above come from
independent rebuilds using fresh copies of the verified archive.

The annotated tag `v0.1.0-beta.3` resolves to the public source commit on both forges.
On 2026-12-15, `ghpush release` published the [GitHub prerelease](https://github.com/cave-language/cave/releases/tag/v0.1.0-beta.3).
The archive and companion checksum downloaded without authentication and matched
the verified local files byte for byte. The downloaded archive passed `sha256sum -c`.

## Verified release 0.1.0-beta.2 (2026-12-15)

The candidate is based on stabilization commit `5c3bfcf`. Its source is
`0a90d3a54bba74d63df24bc7258f85b56680ac86`. A clean clone of that
exact commit passed format, strict workspace clippy and the full test suite
on Rust 1.99.1 (1,271 passed, 0 failed, 1 existing SQLite test ignored).
Independent source review approved it.

The Debian 13 x86-64 reference machine built
`cave-0.1.0-beta.2-linux-x86_64.tar.gz` from a clean clone of the Git
bundle with rustc 1.100.0 and GCC 14.2.0. The archive's SHA-256 is
`bfe350a31378aa4bce8e6949746bfc02f53e92586c619b8d4a738b27c032250d`.
`BUILD-INFO` records the full source commit and a clean build. The
downloaded archive and its companion checksum verified.

| ADR 0169 gate | Observed result for this archive |
|---|---|
| 1. Fresh install | Debian 13.8, uid 65534, no installed Rust or Cave. `check-install.sh` verified the manifest, built the examples, and reported Cave `0.1.0-beta.2 (commit 0a90d3a54bba)` and Quarry `0.1.0-beta.2`. The SQLite example returned rows 1 and 3. A missing binding exited 2. |
| 2. Supported applications | The documented file CLI returned counts 3 and 85, exited 1 on a missing input and 2 on usage, and passed its two tests. Quartz emitted the expected UTF-8 JSON bytes, and omitting its dependency produced E0600. Records built using the shipped compiler, served on loopback, denied unauthenticated access, retained its user across restart and backed up. The Quarry consumer produced the expected JSON string. |
| 3. Package pinning | Two independent checkouts built the vendored Quartz consumer. Both executables had SHA-256 `528df2cde9df2fb1bd475d1a3b937c6c3ed6dc4c44b569e7c4086b5cfcbc36fc`. A missing dependency exited 1. |
| 4. AI-assisted change | Two model size classes independently implemented a two-module inventory CLI using their own unpacked copies of this archive and the task brief. Rebuilt from submitted source with a fresh copy of the shipped compiler, both passed 40/40 held-out checks for output bytes, stderr and exit status. No human interventions occurred. |
| 5. Policy and docs | The release notes, known limitations, adopted ADR 0169 and both licence files matched the source commit byte for byte. All 37 manifest entries verified and covered every payload file. |

The five container runs for gates 1–3 each verified the downloaded archive
checksum and ran in a separate disposable container, with networking disabled
apart from loopback. Their prerequisite image was built from
`debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0`.
Only the Records run mounted the source checkout for the repository example.

Gate 4 used **Stocktake**, a new inventory journal task. The larger model
(`gpt-6.3-astra`) reported its first check and build succeeded. It inferred
that a mutable map parameter permits indexed updates and that a sibling module
is callable by its filename stem, then verified both. The smaller model
(`gpt-6-luna`) reported one failed check for an invalid borrow of a string
literal. Its corrected check and build passed. It used the shipped references
for byte maps, sorting, file reads, parsing, imports and CLI conventions.
These development details are self-reported. The independent grader compared
the submitted programs against its own expected results. The frozen grader
SHA-256 was `0d0907045a3d985f1a1a0c54a8bb379ce253dbbf7c2a75c42030e00102435e69`.

The annotated tag `v0.1.0-beta.2` points to the archive source above. Beta.2 was retained on the local forge. Beta.3 superseded it for GitHub. Beta.1 was distributed on the local forge.

## Original beta.1 assessment

**Owner decisions (2026-12-10),** from the recommendation the owner sent:

- **D1:** a prebuilt Linux x86-64 archive (compiler, Quarry, `std`, docs)
  built on Debian 13, with the C compiler prerequisite documented and the
  Rust build kept for contributors.
- **D2:** ADR 0169's compatibility section, as drafted.
- **D3:** MIT OR Apache-2.0, matching the README and Cargo metadata. The owner
  approved adding `LICENSE-MIT` and `LICENSE-APACHE` to the repository and archive.
- **L3:** the type parameter wins, with a warning; settled before beta.1
  (ADR 0170, implemented).
- **L1** (literal-only arithmetic takes the other operand's type, range
  checked in that type): favoured, for a later beta.
- **L2** (copyable fields read and written through `s[i].f`): favoured;
  the explicit borrow stays for beta.1. The later ADR must cover a
  right-hand side that grows the sequence during the assignment.

- **Checkpoint:** `98724bd`, origin master on 2026-12-10.
- **Reference environment:** the LAN test machine, Debian 13 (trixie)
  x86-64, gcc 14.2.0, cargo 1.100.0.
- **Not a pristine machine.** It already had Rust and the SQLite, OpenSSL
  and libcurl development packages from earlier rehearsals. Journey 1 does
  not yet show that the prerequisites install from nothing.

## Fifth release candidate `0.1.0-beta.1` at `3349f16` (2026-12-12)

This candidate replaces the one at `4610f17` below. The owner checked
the fourth candidate's archive and found that its driver does not pass
`-fstack-clash-protection` to the C compiler, while Debian 13's GCC 14.2
reports that protection disabled by default. A safe Cave program with a
large fixed array can then have a stack frame that jumps over the
stack's guard page. The owner directed this candidate: `4610f17` plus
ADR 0224's driver change, its regression test and its review
corrections, keeping the documented SMTP timeout change.

The annotated tag `v0.1.0-beta.1` on origin points to the source commit below.

- **Source:** `3349f16ce1bf68c28d6d3c42ab078a810fa93a8d`: `4610f17` plus
  three commits:
  - `d7f771f` (from `cf95b9a` on the development branch): the driver
    passes `-fstack-clash-protection` on every native build; a test that
    records the C compiler's arguments; ADR 0224; known limitations on
    stack exhaustion. In `docs/DECISIONS.md` only the ADR 0224 entry came
    across. The development branch's entries for ADRs 0221 and 0223 did not.
  - `1a1d73f` (from `f5e69b1`, review BT's corrections): the generated
    C's header names the flag for hand builds; ADR 0224 and the known
    limitations are corrected.
  - `3349f16`: ADR 0169 recorded as adopted by the owner on 2026-12-12;
    a release-notes entry for the stack-clash protection.
- **Gate and review:** gate clean468 passed (fmt, clippy, 1191 tests
  passed, 0 failed). Review CD approved. It confirmed that:
  - nothing else came in;
  - the driver has one C compiler invocation, used by `build`, `run`,
    `test` and through them Quarry;
  - the test fails with the flag removed;
  - with GCC and with clang a 3 MB array program gets stack probes, and
    none with `--copt -fno-stack-clash-protection`.

  Its one note: ADR 0224 is listed under Adopted in `DECISIONS.md` but
  its text still says "for owner review". This is a matter of wording.
- **Archive:** built the same way on the LAN Debian 13 box from a clean
  clone of a bundle of `3349f16`, with rustc 1.100.0 and gcc 14.2.0.
  SHA-256
  `fbb7b56ad58c6866d7ae190e133916063db53268f39dfbfe8640401d51c2bf12`.
  `BUILD-INFO` records version `0.1.0-beta.1`, source `3349f16…`, no
  modified-tree line, and both licence files.
- **The flag, checked on the archive:** on the Debian box, a `CC`
  wrapper recorded the C compiler's arguments while each archive built
  its shipped `examples/hello.cave`:
  - the fourth candidate's: `-std=c11 -ffp-contract=off -O0`;
  - this one's: `-std=c11 -ffp-contract=off -fstack-clash-protection -O0`.

  Both programs ran. `gcc -Q --help=common` there reports
  `-fstack-clash-protection [disabled]`.
- **Guest for gates 1–3:** the same `debian:trixie-slim` image
  (`sha256:8aa5a7bf…44a0`) and scripts as before.

| ADR 0169 gate | Observed result |
|---|---|
| 1–3. Install, CLI tool, Quarry consumer, records app, package consumption | output identical to the third and fourth candidates' apart from the commit id and the Quartz executables' SHA-256, now `b8673347…a729`: the new flag changes the machine code. Both independent builds still produced identical executables. Every step rc as expected. |
| 4. AI-assisted change | Sonnet 63/63, Haiku 63/63 |
| 5. Policy and docs | all five policy files in the archive; ADR 0169 reads Adopted; `sha256sum -c MANIFEST.sha256` passes on a pristine unpacked copy |

**Gate 4 detail.** Same task, read-only grader (md5 `dff0628c…`) and
rules, with new Sonnet and Haiku sub-agents, each given only its own
unpacked copy of this archive and `TASK.md`. The assessor rebuilt each
submission with the archive's compiler and graded it.

- **Sonnet:** 63/63. Per its report, it hit no compile errors. It built
  once, and again with `--release` for speed.
- **Haiku:** 63/63. Per its report, one `cave check` and one build, no
  compile errors. Two of its points are fixed on the development branch,
  not in this archive:
  - the `bytes_cmp` prose wrote `&bytes`;
  - the `sort_order_by_i64` table row did not say the sort is stable.

**Publication (2026-12-12).** The owner confirmed uploading
`cave-0.1.0-beta.1-linux-x86_64.tar.gz` and its companion `.sha256` file
to the local forge's release page.
The archive digest is recorded above. Origin received the annotated tag
at `3349f16` and the candidate evidence on `master` at `a8a4f9f`.
This release supersedes candidates 1 through 4.

## Fourth release candidate `0.1.0-beta.1` at `4610f17` (2026-12-12)

This candidate replaces the one at `e483bea` below. Two defects were
found after the third candidate's gates passed, and both ship in its
archive:

- **TLS error queue** (audit CA). OpenSSL keeps one error queue per
  thread. A failed read on one connection left an error there, so a
  healthy connection's next `recv_tls` returned `-1` at once instead of
  waiting for its data. The shim now clears the queue before every
  checked SSL call.
- **Unbounded SMTP replies** (audit CB). Each receive had its own
  `timeout_ms`, and a reply had no length or line limit. A server sending
  one byte every 100 ms, or a reply that never ends, held the client
  indefinitely, with memory growing. A whole reply now shares one
  `timeout_ms`, a line over 64 KiB or a reply over 256 lines is
  `Transport`, and the CRLF search is linear.

Nothing is tagged or published, and the candidate branch is local.

- **Source:** `4610f17490cf135cbdd313e265a54ca81ba7d05b`: `e483bea` plus
  four commits:
  - `3b06870`: the TLS error-queue fix and its test;
  - `6407766`: the SMTP reply bounds, README and test;
  - `1eace6f` and `4610f17`: release-notes entries. The second records
    the one behaviour change review CC found: an SMTP `timeout_ms` of 0
    or less now gives `Timeout` at once, where on a plaintext session it
    used to mean reads with no timeout.

  Each fix has a test that fails on `e483bea`'s code and passes here.
- **Gate and review:** gate clean467 passed on `4610f17` (fmt, clippy,
  1190 tests passed, 0 failed); clean466 had passed on `1eace6f`. Review
  CC confirmed that only these five files changed, ran both new tests
  against `e483bea`'s files (each failed there), and checked the
  `ERR_clear_error` placement against every `SSL_get_error` and the
  deadline arithmetic. It approved, with the `timeout_ms` finding above.
- **Archive:** built the same way on the LAN Debian 13 box from a clean
  clone of a bundle of `4610f17`, with rustc 1.100.0 and gcc 14.2.0.
  SHA-256
  `e446bf2dec1f5122423854e9184488a1e5219dde021eac0b87fb7ae2227f4c21`.
  `BUILD-INFO` records version `0.1.0-beta.1`, source `4610f17…`, no
  modified-tree line, and both licence files. (An earlier build from
  `1eace6f`, SHA-256 `5ba3c55c…c825`, also passed gates 1–3 and 5. It
  was replaced because the release notes changed.)
- **Guest for gates 1–3:** the same `debian:trixie-slim` image
  (`sha256:8aa5a7bf…44a0`) and scripts as before.

| ADR 0169 gate | Observed result |
|---|---|
| 1–3. Install, CLI tool, Quarry consumer, records app, package consumption | output identical to the third candidate's apart from the commit id (`diff` empty after masking it); every step rc as expected; both Quartz executables SHA-256 `88640e84…71ca` |
| 4. AI-assisted change | Sonnet 63/63, Haiku 63/63 |
| 5. Policy and docs | all five policy files in the archive; `sha256sum -c MANIFEST.sha256` passes on a pristine unpacked copy |

**Gate 4 detail.** Same task, read-only grader (md5 `dff0628c…`) and
rules as before, with new Sonnet and Haiku sub-agents, each given only
its own unpacked copy of this archive and `TASK.md`. The assessor rebuilt
each submission with the archive's compiler and graded it.

- **Sonnet:** 63/63. Per its report, one build and no compile errors. It
  noted that the reference does not say how to empty a `bytes` buffer.
  This is now documented on the development branch.
- **Haiku:** 63/63. Per its report, one `cave check` and one `cave
  build`, no compile errors.

**Superseded.** After these gates, the owner found that the archive's
driver does not pass `-fstack-clash-protection`, and that Debian 13's
GCC 14.2 leaves it off by default. A safe program with a large fixed
array can then have a stack frame that jumps over the guard page. The
owner directed a fifth candidate from `4610f17` carrying ADR 0224's
driver change. This archive should not be published.

## Third release candidate `0.1.0-beta.1` at `e483bea` (2026-12-12)

This candidate replaces the one at `4aed217` below. It was built because
defects were found after the second candidate's gates passed. They ship
in that archive, and three of them are security or memory-safety bugs in
`std`'s C shims:

- `tls::connect_tls` with an empty hostname skipped the hostname check,
  so any trusted certificate was accepted. `smtp` passes its `hostname`
  straight through, so it inherited this. Found by review BU's
  empty-buffer audit.
- A hostname, CA path or certificate path containing a NUL byte was cut
  short by OpenSSL. `"localhost\0evil"` was verified as `localhost`, and
  a CA path `"\0/pinned.pem"` fell back to the system trust store. Found
  by review BV.
- `http::perform` with an empty URL copied from a NULL pointer
  (`memcpy(c, NULL, 0)`), which is undefined behaviour in C. Found by
  compiler mutation fuzzing under UBSan.
- `sqlite::prepare` with SQL containing a NUL ran only the text before
  it, so `"DELETE FROM t\0 WHERE id = ?"` deleted every row. Its
  documentation already said such SQL is refused. Found by review BW.
- `tls::recv_tls` into an empty buffer returned `0` (close-notify) when a
  close-notify was waiting, not the documented `-1`.
- The language reference's paragraph on implicit reborrow said a generic
  function cannot take a `&mut` argument. ADR 0182 had made that work.

Nothing is tagged or published, and the candidate branch is local.

- **Source:** `e483beab41c1e9d05a5ab9a4d29d5d9a43fc6e5d`: `4aed217` plus
  six commits:
  - `df8277b`: the empty-buffer C fixes in the HTTP shim and the
    generated `f64` parser;
  - `24e5647`: the empty TLS hostname and `recv_tls`;
  - `7b00280`: the reference paragraph;
  - `4a6e52f`: TLS names and paths containing a NUL;
  - `0c0d3f7`: `sqlite::prepare` with a NUL, and the TLS check refusing
    an unterminated buffer;
  - `e483bea`: a release-notes entry for these refusals, a test for
    `recv_tls`, and skip messages in the new tests.

  Each fix has a test that fails on `4aed217`'s code and passes here. The
  candidate leaves out the development branch's other changes (ADRs 0223,
  0224 and 0225, all for owner review) and its other documentation work.
- **Gate and reviews:** gate clean461 passed (fmt, clippy, 1188 tests
  passed, 0 failed). Reviews BU, BV and BW found the defects above. Review
  BX checked the candidate as a whole:
  - it confirmed that nothing outside the six commits came in;
  - it ran every new test against `4aed217`'s files, and each one failed
    there;
  - it ran the reference's claims against this compiler;
  - it judged each behaviour change a fix matching a documented contract.

  It approved the candidate, and asked for the release-notes entry that
  `e483bea` adds.
- **Archive:** `cave-0.1.0-beta.1-linux-x86_64.tar.gz`, built the same
  way on the LAN Debian 13 box from a clean clone of a bundle of
  `e483bea`, with cargo 1.100.0, rustc 1.100.0 and gcc 14.2.0. SHA-256
  `e110cbb2a736c6844cb82363717ed56d9b5ae2a1c2cc2fc2357a8dcf8e2f50fd`.
  `BUILD-INFO` records version `0.1.0-beta.1`, source `e483beab…`, no
  modified-tree line, and both licence files. (An earlier build from
  `0c0d3f7`, SHA-256 `854767c5…ed98`, also passed gates 1–3. It was
  replaced because the release notes changed.)
- **Guest for gates 1–3:** the same `debian:trixie-slim` image
  (`sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0`)
  and the same scripts as before: one fresh container per check, the
  archive mounted read-only, and no Rust, Cargo or Cave in the guest.

| ADR 0169 gate | Check | Observed result |
|---|---|---|
| 1. Fresh install | `sha256sum -c`, `./check-install.sh` | `OK`; `OK: cave 0.1.0-beta.1 (commit e483beab41c1); quarry 0.1.0-beta.1; hello printed: 45`, rc 0 |
| 1. Fresh install | `examples/sqlite-named` | printed 1 and 3, rc 0; `missing` argument rc 2 |
| 1. Fresh install | `cave check` on each `examples/*.cave` | 5 of 6 clean; `quartz_json_object.cave` needs `--dep` (unchanged); with it, it runs (next row) |
| 2. CLI tool | getting-started `lines` | `3 three.txt` and `85 lines.cave`; missing file rc 1; usage rc 2; `cave run` rc 0; `cave test` 2 passed; `check --json` `"ok":true` |
| 2. Quarry consumer | Quartz example with `--dep` | printed the JSON object, rc 0 |
| 2. Records | `package.sh` from the source tarball of `e483bea`, then `smoke.sh` | `OK: … serves, persists across a restart and backs up`, rc 0 |
| 3. Package consumption | two independent Quarry projects vendoring Quartz | both printed `"Tom & Jerry"`; both executables SHA-256 `88640e84…71ca`; a missing dependency rc 1, no binary |
| 4. AI-assisted change | the held-out `addrclean` task, with fresh runs on this archive | Sonnet 63/63, Haiku 63/63 (below) |
| 5. Policy and docs | ADR 0169, `known-limitations.md`, `RELEASE-NOTES.md`, `LICENSE-MIT`, `LICENSE-APACHE` | all five in the archive; `sha256sum -c MANIFEST.sha256` passes on a pristine unpacked copy |

Gates 1–3 printed what they printed for the second candidate, apart
from the commit id and the Quartz executables' SHA-256. That hash
changed because the generated C changed (the `f64` parser guard). The
two independent builds still produced identical executables.

**Gate 4 detail.** The task, the read-only grader (md5 `dff0628c…`,
unchanged) and the rules were the same as before. New Sonnet and Haiku
sub-agents each got only their own unpacked copy of this archive and
`TASK.md`; neither had seen the task before. There was no human
intervention. The assessor rebuilt each submission from its source with
the archive's compiler and graded it.

- **Sonnet:** 63/63. Per its report, it made two builds:
  - The first failed with E0100 because it wrote `let data = match …`.
    The reference says `match` is a statement, but Sonnet had not read
    that part.
  - Its guesses about `read_all_bytes` on a directory, `continue`,
    stable sorts and slice arguments were right.
- **Haiku:** 63/63. Per its report, it built once with no compile errors.
- **Gaps they reported:**
  - E0100 for `match` in expression position gives no hint at the fix
    (Sonnet);
  - the "Sorting byte strings" paragraph writes `bytes_cmp`'s parameters
    as `&bytes` where the std index has `&[u8]` (Haiku). A `&bytes`
    argument works either way.

  Both are fixed on the development branch, not in this archive.

**What remains:** the owner's decision on tagging `v0.1.0-beta.1` at
`e483bea` and on publication. The second candidate's archive should not
be published: it has the defects listed above.

## Second release candidate `0.1.0-beta.1` at `4aed217` (2026-12-11)

This candidate replaces the one at `9ba2894` below. The owner checked the
first archive and found that the shipped release contract contradicted
the release notes and the compiler. ADR 0169 said generic structs,
floats and maps were absent from 0.1, though all three ship. It also said
the repository had no licence files, though both ship. Nothing is tagged
or published, and the candidate branch is local.

- **Source:** `4aed2177a0d4285236a254e54cd892763b5b54dd`: `9ba2894` plus
  one documentation commit. That commit:
  - makes ADR 0169 tie the subset to the tagged language reference
    without repeating its list, and say how "for owner review" notes
    relate to the contract;
  - records the approved licence files;
  - ships a release `README.md` in place of the repository README,
    which linked unshipped files and called generics future work;
  - makes the release notes point to this record;
  - fixes review BJ's four notes.
- **Gate and reviews:** gate clean443 passed (fmt, clippy, 1183 tests
  passed, 0 failed). Review BK asked for changes to an earlier version
  of the commit, and review BL approved this one.
- **Archive:** `cave-0.1.0-beta.1-linux-x86_64.tar.gz`, built the same
  way on the LAN Debian 13 box from a clean clone of a bundle of
  `4aed217`, with cargo 1.100.0, rustc 1.100.0 and gcc 14.2.0. SHA-256
  `d91df43851a6251f45785fcbedcb56733b2dd3454825dcea397ed8ccf6105d04`.
  `BUILD-INFO` records version `0.1.0-beta.1`, source `4aed2177…`, no
  modified-tree line, and both licence files.
- **Guest for gates 1–3:** the same `debian:trixie-slim` image
  (`sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0`)
  and the same scripts as the first candidate: one fresh container per
  check, the archive mounted read-only, and no Rust, Cargo or Cave in
  the guest.

| ADR 0169 gate | Check | Observed result |
|---|---|---|
| 1. Fresh install | `sha256sum -c`, `./check-install.sh` | `OK`; `OK: cave 0.1.0-beta.1 (commit 4aed2177a0d4); quarry 0.1.0-beta.1; hello printed: 45`, rc 0 |
| 1. Fresh install | `examples/sqlite-named` | printed 1 and 3, rc 0; `missing` argument rc 2 |
| 1. Fresh install | `cave check` on each `examples/*.cave` | 5 of 6 clean; `quartz_json_object.cave` needs `--dep` (unchanged); with it, it runs (next row) |
| 2. CLI tool | getting-started `lines` | `3 three.txt` and `85 lines.cave`; missing file rc 1; usage rc 2; `cave run` rc 0; `cave test` 2 passed; `check --json` `"ok":true` |
| 2. Quarry consumer | Quartz example with `--dep` | printed the JSON object, rc 0 |
| 2. Records | `package.sh` from the source tarball of `4aed217`, then `smoke.sh` | `OK: … serves, persists across a restart and backs up`, rc 0 |
| 3. Package consumption | two independent Quarry projects vendoring Quartz | both printed `"Tom & Jerry"`; both executables SHA-256 `620d4a42…f558`; a missing dependency rc 1, no binary |
| 4. AI-assisted change | the held-out `addrclean` task, with fresh runs on this archive | Sonnet 63/63, Haiku 63/63 (below) |
| 5. Policy and docs | ADR 0169, `known-limitations.md`, `RELEASE-NOTES.md`, `LICENSE-MIT`, `LICENSE-APACHE` | all five in the archive; `sha256sum -c MANIFEST.sha256` passes on a pristine unpacked copy |

Gates 1–3 printed exactly what they printed for the first candidate,
apart from the commit id.

**Gate 4 detail.** The task, the read-only grader (md5 `dff0628c…`,
unchanged) and the rules were the same as for the first candidate. New
Sonnet and Haiku sub-agents each got only their own unpacked copy of
this archive and `TASK.md`; neither had seen the task before. There was
no human intervention. The assessor rebuilt each submission from its
source with the archive's compiler and graded it.

- **Sonnet:** 63/63. Per its report, it made about three builds with no
  compile errors. Its guesses were all right: `read_all_bytes` on a
  directory, discarding the `i32` that `byte_map_put`/`byte_map_add`
  return, `for i in order` over `[i32]`, slicing a slice, `'\t'`, and
  `bytes_eq_str` with a literal.
- **Haiku:** 63/63. Per its report, it made one build with no compile
  errors. It relied on three documented facts and confirmed each with
  its own tests: the sorts are stable, `ByteMap` keeps insertion order,
  and `read_all_bytes` fails on a directory. Its readings of the
  spec's ambiguous trailing-CR cases were its own.
- **Doc gaps they reported:**
  - the cost of the `-O0` default (both);
  - `byte_map_*` returning an entry index, which reads like a success
    flag (Sonnet);
  - the reference's length (3,142 lines);
  - `read_all_bytes`' directory behaviour sitting apart from its
    signature (Haiku);
  - the unseeded `ByteMap` hash (Haiku), which the docs state.

**Open after review BL (low, not blocking):**
- The shipped ADR 0169 still titles itself "proposed" while its
  decisions are made; adopting it is the owner's call.
- ADR 0169 names `docs/release/ARCHIVE-README.md`, a source path; in the
  archive the file is `README.md`.
- The Quartz and Fetch READMEs and the language reference's header link
  to repository files the archive does not ship.
- Review BL also noted a consequence of the compatibility rules. Rule 1
  allows a behaviour change only to match an *adopted* specification.
  So if the owner's review of ADR 0195 or 0200 changes `f64` semantics,
  that change waits for 0.2. The only exceptions are rules 2 and 4.

**What remains:** the owner's decision on tagging `v0.1.0-beta.1` at
`4aed217` and on publication.

## First release candidate `0.1.0-beta.1` at `9ba2894` (2026-12-11, superseded)

The owner authorized preparing and verifying a local candidate,
including the version edits; tagging and publication need separate
approval. Nothing is tagged or published, and the candidate branch is
local.

- **Source:** `9ba289455194536543db8208b317f155a2429d59` (local branch
  `beta/0.1.0-beta.1-candidate`): master `091de67` plus the review BG
  doc fixes, the release-checklist wording (`f0c9f8b`, cherry-picked),
  the version commit and two release-notes commits. Each commit after
  `091de67` passed a full gate (fmt, clippy, 1183 tests passed, 0
  failed) and an independent review (BG, BH, BI, BJ).
- **Archive:** `cave-0.1.0-beta.1-linux-x86_64.tar.gz`, built with
  `tools/release/build-archive.sh` on the LAN Debian 13 box (cargo
  1.100.0, rustc 1.100.0, gcc 14.2.0) from a clean clone of a bundle of
  `9ba2894`. SHA-256
  `23076e7e40a5c1a6e52eb11be9adae274fdfe2f4a5eecf3289c25832a04584a7`.
  `BUILD-INFO`: version `0.1.0-beta.1`, source `9ba2894…`, no
  modified-tree line, both licence files.
- **Guest for gates 1–3:** `debian:trixie-slim`
  (`sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0`),
  one fresh container per check, the archive mounted read-only; as root
  `apt-get install gcc libsqlite3-dev libssl-dev libcurl4-openssl-dev
  python3`, the rest as an unprivileged user with no Rust, Cargo or Cave.

| ADR 0169 gate | Check | Observed result |
|---|---|---|
| 1. Fresh install | `sha256sum -c`, `./check-install.sh` | `OK`; `OK: cave 0.1.0-beta.1 (commit 9ba289455194); quarry 0.1.0-beta.1; hello printed: 45`, rc 0 |
| 1. Fresh install | `cave build examples/sqlite-named/main.cave` | printed 1 and 3, rc 0; `missing` argument rc 2 |
| 1. Fresh install | `cave check` on each `examples/*.cave` | 5 of 6 clean; `quartz_json_object.cave` needs `--dep quartz=packages/quartz/src`, as its E0600 says (unchanged from earlier rehearsals); with it, it type-checks and runs (next row) |
| 2. CLI tool | getting-started `lines` | `3 three.txt` and `85 lines.cave`; missing file rc 1; no arguments usage rc 2; `cave run` rc 0; `cave test` 2 passed; `check --json` `"ok":true` |
| 2. Quarry consumer | Quartz example with `--dep` | printed the JSON object, rc 0 |
| 2. Records | `packages/records/package.sh` from the source tarball of `9ba2894`, then `smoke.sh` | `OK: … serves, persists across a restart and backs up`, rc 0 |
| 3. Package consumption | two independent Quarry projects vendoring Quartz (`pinning.md`) | both printed `"Tom & Jerry"`; both executables SHA-256 `620d4a42aa6f6e7137b726f0dd8255152fc016b9faefe718e397c2e18d85f558`; a missing dependency rc 1, no binary |
| 4. AI-assisted change | new held-out task `addrclean` (address-list cleaner, both output modes, errors, 17.6 MB input) with only the unpacked archive | Sonnet 63/63, Haiku 63/63 (below) |
| 5. Policy and docs | ADR 0169, `known-limitations.md`, `RELEASE-NOTES.md`, `LICENSE-MIT`, `LICENSE-APACHE` in the archive | all five in the archive's file list; `sha256sum -c MANIFEST.sha256` passes on a pristine unpacked copy |

**Gate 4 detail.** The task (`addrclean`, written for this candidate
and not used before) and its grader (63 checks, held out from the
models, read-only, md5 `dff0628c…`) were fixed before either run. The
assessor's reference solution, built with the archive's compiler,
passes 63/63; six seeded mutants score 34–61. Each model (Claude Sonnet
and Claude Haiku, run as sub-agents) got its own unpacked copy of the
archive and `TASK.md`, and was told to use nothing else (no repository,
no network). There was no human intervention during either run. Each
submission was rebuilt from its source with the archive's compiler and
graded by the assessor.

- **Sonnet:** 63/63. Per its report: two builds, one error (E0300,
  passing a `str` variable where `&str` was expected); guesses about
  `fs::write_all` to stderr, `read_all_bytes` on a directory, slicing
  and `ByteMap` keys, all right.
- **Haiku:** 63/63. Per its report: no compile errors; differential
  tests against its own Python model; guesses about `read_all_bytes` on
  a directory, literal `&str` arguments, open-ended slices and the
  two-key stable sort, all right.
- **Doc gaps they reported:** no short "read a file, write to stderr,
  exit code" example near the top of the reference (Sonnet); the cost of
  the `-O0` default, the "for owner review" labels on `f64`, and no
  stderr line helper (Haiku). Both noted the unseeded `ByteMap` hash,
  which the docs state.

**Open after review BJ (low, documentation; not in this archive):** the
release notes' `var m: Map<str> = std::map_new()` example needs
`use std::Map`; `RELEASE-NOTES.md` names `known-limitations.md` and
`pinning.md` without their `docs/release/` path; "(L4)" is an internal
decision id; `known-limitations.md` cites ADRs the archive does not
ship.

**Superseded:** the second candidate above fixes these notes and the
release-contract contradictions the owner found.

## Fresh Debian 13 archive rehearsal at `f7e4ef9`

The archive came from a separate Debian 13 x86-64 build container at
`f7e4ef9cced6d9b72f801ac747bd53620d72b647`, using Rust 1.85.1 and
GCC 14.2.0. The archive was version `0.0.1`, SHA-256
`2e179ae7f121dbac9e5397ea8ab608e60aced18b54a042e1c167bc533dcb693a`.

The install guest started from the official `debian:trixie-slim` amd64
image (`sha256:ab3b3c8c5159eebfca4376430132d53c4d425f869c765ecbe47177a030da575d`).
GCC, all three development packages, Rust, Cargo and Cave were absent.
As root inside the guest, we ran `apt-get update`, `apt-get install -y gcc`
and `apt-get install -y libsqlite3-dev libssl-dev libcurl4-openssl-dev`.
An unprivileged user ran the following checks from a copy of that filesystem.

| Check | Observed result |
|---|---|
| Archive SHA-256 and `./check-install.sh` | Both passed. The manifest included both licence texts. Hello printed 45 and the installer verified Fibonacci printed 55. |
| `cave build examples/sqlite-named/main.cave -o sqlite` | `./sqlite` printed 1 and 3. `./sqlite missing` exited 2 with empty output. |
| Getting-started `lines` program | Printed `3 three.txt` and `76 lines.cave`. A missing file exited 1. No arguments printed usage and exited 2. |
| Quarry project with vendored Quartz | Two independent checkouts built and printed `"Tom & Jerry"`. Both executables had SHA-256 `06db44ab9c5473cce26b750555119a11fc99ba511ee8aa8c681af7bac45e4b68`. A missing dependency exited 1 and produced no binary. |
| Records | Used Records and Granite example sources at the archive commit, and the archive's compiler and Quartz. The packaged loopback smoke test passed, including unauthenticated access, restart, persistence and backup. |
| String tables (L4) | `cave check` and `cave build` each reported one E0506 on the fixed table. The sequence rewrite printed 3 on each of three iterations. |

The larger two-model AI journey was open at this checkpoint. Journeys 6
and 7 subsequently completed it (plan item 6). Verification of the
versioned release candidate remains open.

## Fresh-container rehearsal at `15ca21a` (2026-12-11, later)

The same gates 1–3 repeated on the tip after journeys 19–22 (the TLS
socket BIO, `smtp`, `fetch` and diagnostics changes). Not a release
candidate: the version is still `0.0.1`.

- **Build:** `tools/release/build-archive.sh` on the LAN Debian 13 box
  (cargo 1.100.0, gcc 14.2.0), from a clean clone of a bundle of
  `15ca21a`. Archive `cave-0.0.1-linux-x86_64.tar.gz`, SHA-256
  `03706a2da8623e776f0e66be17e1a4760ad0838330c34433306383316f384308`.
- **Guest:** the same `debian:trixie-slim` image
  (`sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0`),
  one fresh container per check, the archive mounted read-only; as root
  `apt-get install gcc libsqlite3-dev libssl-dev libcurl4-openssl-dev`,
  the rest as an unprivileged user with no Rust, Cargo or Cave.

| Check | Observed result |
|---|---|
| `sha256sum -c` | OK |
| `./check-install.sh` | `OK: cave 0.0.1 (commit 15ca21ac90e1); quarry 0.0.1; hello printed: 45` |
| `examples/sqlite-named` | printed 1 and 3, exit 0; `missing` exited 2 |
| `cave check` on each `examples/*.cave` | 5 of 6 clean; `quartz_json_object.cave` needs `--dep quartz=packages/quartz/src`; with it, `cave run` printed the JSON object, exit 0 |
| Getting-started `lines` (lines 13–97) | built; `3 three.txt` and `85 lines.cave`, exit 0; with `missing.txt`, the error line and exit 1; no arguments, usage, exit 2; `cave run -- three.txt` and `cave test` (2 passed); `check --json` `"ok":true` |
| Records from the `15ca21a` source, `CAVE=` the archive's compiler | `package.sh` staged it; `./smoke.sh`: `OK: ... serves, persists across a restart and backs up` |
| Quarry consumer, `pinning.md` option 1, two directories | each printed `"Tom & Jerry"`; both executables SHA-256 `720ad74a60e9738e100dd8471d4b1f629208007c81f3cd03b9b4be5b6bd13587`; with the vendored package removed, exit 1 and no executable |

## Fresh-container rehearsal at `67be28a` (2026-12-11)

A repeat of gates 1–3 on the night's tip; not a release candidate (the
version is still `0.0.1`, and gates 4–5 were not re-run here).

- **Build:** `tools/release/build-archive.sh` on the LAN Debian 13 box
  (cargo 1.100.0, gcc 14.2.0), from a clean checkout of `67be28a`.
  Archive `cave-0.0.1-linux-x86_64.tar.gz`, SHA-256
  `9717f04bc053f00ff540bb544dde750d03054084554fec2de9f8db95f4c7dbbf`.
  The earlier rehearsal built in a Rust 1.85.1 container instead.
- **Guest:** a throwaway `debian:trixie-slim` container
  (`sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0`),
  the archive mounted read-only. As root: `apt-get install gcc
  libsqlite3-dev libssl-dev libcurl4-openssl-dev`. The rest ran as an
  unprivileged user with no Rust, Cargo or Cave.

| Check | Observed result |
|---|---|
| `sha256sum -c` | OK |
| `./check-install.sh` | `OK: cave 0.0.1 (commit 67be28a47ba1); quarry 0.0.1; hello printed: 45` |
| `examples/sqlite-named` | printed 1 and 3, exit 0; `missing` exited 2 |
| `cave check` on each `examples/*.cave` | 5 of 6 clean; `quartz_json_object.cave` needs `--dep quartz=packages/quartz/src`, as its E0600 note says; with it, `cave run` printed the JSON object, exit 0 |
| Getting-started `lines` (lines 13–97 of `getting-started-cli.md`) | built; `./lines three.txt lines.cave` printed `3 three.txt` and `85 lines.cave`, exit 0; with `missing.txt`, `3 three.txt` and `lines: cannot read missing.txt`, exit 1; no arguments, usage, exit 2; `cave run ... -- three.txt` and `cave test` (2 passed) as documented; `check --json` reported `"ok":true` |
| Records, from the `67be28a` source with `CAVE=` the archive's compiler | `package.sh` staged it; `./smoke.sh` printed `OK: ... serves, persists across a restart and backs up` |
| Quarry consumer, `pinning.md` option 1, in two separate directories | each built and printed `"Tom & Jerry"`; both executables SHA-256 `d67887791ab3f0790cb73cacb01d8841ef7756bccea26cf8e68886779c2dbe88`; with the vendored package removed, `quarry build` exited 1 and wrote no executable |

Each check ran in its own fresh container from the same image.

## Journeys at the initial assessment

### 1. Install and run an example — passes, with gaps

**Steps:** a fresh clone of `98724bd` in a new directory, from a git
bundle. Then, following the README's preview steps:

| Step | Result |
|---|---|
| `examples/dashboard-demo/check-prerequisites.sh` | all OK |
| `cargo build --release` | 14.4 s |
| `examples/dashboard-demo/run.sh` | "OK: displayed counts match the fixture (sent=3 deferred=2 bounced=1 malformed=1 oversized=0)" |
| `./target/release/cave build quarry/quarry.cave -o quarry-bin` | succeeds |

**Gaps:**
- **Installing means building from source,** so Rust is required. There is
  no release archive.
- **The version is `cave 0.0.1`,** the workspace default, and Quarry has
  no `--version`.
- **A binary built on the development host doesn't run here:** "CPU ISA
  level is lower than required" (found 2026-12-07). Release builds must
  come from the reference environment.
- **The README leads with the dashboard demo,** a six-step TLS pipeline.
  There is no short getting-started for the beta's main use, a CLI tool.

### 2. A small application with persistent data — passes

**Steps:** `CAVE=<cave> packages/records/package.sh <new dir>`, then
`smoke.sh` in the staged directory.
- **Result:** "OK: …/bin/records serves, persists across a restart and
  backs up".
- **Error and recovery paths:** `cargo test --release -p cave-cli --test
  records_app` on the same machine gave 52 passed and 0 failed. It covers
  malformed and oversized requests, authorization, rollback on a failed
  delete, and restart.
- **Modification:** this assessment didn't modify Records. Five earlier
  evaluations did, all on Haiku on 2026-12-09 (`docs/ai/evaluations.md`):
  - a duplicate action;
  - an account page;
  - a session-module refactor;
  - an authorization-leak fix;
  - CSV export.

### 3. A separate repository consumes a pinned package — passes, with gaps

**Steps:** a new directory outside the Cave checkout, containing:
- `cave-pinned/`, a clone of the Cave tree checked out at `98724bd`;
- `app/quarry.manifest`:
  ```
  dep:quartz=../cave-pinned/packages/quartz/src
  entry:src/main.cave
  ```

The package's API was discovered with `quarry-bin analyze --inspect
quartz`. The app HTML-escapes its argument and also prints it as a JSON
string.
- `quarry-bin build` gave `&lt;a href=&quot;x&quot;&gt;Tom &amp;
  Jerry&lt;/a&gt;` and `"<a href=\"x\">Tom & Jerry</a>"`.
- A rebuild from a copy in another directory gave a **byte-identical
  executable** (sha256 `324683aff1b821e7…` both times).

**Friction:** the first build failed. `std::is_utf8` was a guess; it is a
built-in, `is_utf8`. E0602 said only "module `std` has no public item
`is_utf8`", with no pointer to the built-in. The reference's builtins table
gave the answer. This is another case of the missing "did you mean" below.

**Gaps:**
- **No pinning in Quarry itself:** no version field, no lockfile, no
  integrity check. The pin is only as good as the checked-out tree.
- **The tree pins everything at once:** a package is pinned by checking
  out the whole Cave tree, not the package alone.

### 4. AI-assisted change — passes on a small task

**Task:** `tally`, an 83-line CLI tool counting `domain,status` lines, gets
three changes: an optional domain filter, line-numbered errors for
malformed lines with exit 1, and CRLF input.

**Inputs:**
- **What each agent got:** the task, the program, the language reference,
  and the compiler at `98724bd`, nothing else.
- **Grader:** 15 held-out cases. The starter passes 6 of them, and a
  reference solution passes all 15.

**Results:**

| Model | Held-out grader | Compiler errors (per its report) | Time and tool uses (per the task notification) |
|---|---|---|---|
| Haiku | 15/15 | none | ~65 s, 12 tool uses |
| Sonnet | 15/15 | none | ~26 s, 5 tool uses |

Neither needed `cave explain` or `--inspect`.
- **Choices the task left open:** both made the same choices for a CR at
  end of file without an LF. Haiku also chose how to treat an empty domain
  argument.
- **Writing the starter from memory** (the assessor, without the docs)
  got three APIs wrong: `fs::read_path` (it is `fs::read_all`),
  `append_i32` (it is `std::append_i64_decimal`), and `append_str` without
  `use std::append_str`.
  - The diagnostic gave the fix for `append_str` only.
  - `read_path` (E0602) and `append_i32` (E0200) got no pointer to the
    real name, and neither did `std::is_utf8` in journey 3.

**What this shows:** small CLI changes work with the shipped docs. It does
not show multi-file or larger work. Earlier evaluations cover some of that
(`docs/ai/evaluations.md`).

## Status labels reconciled

| Label used before | What the repository shows |
|---|---|
| "Quarry (M8) not started" (said in chat on 2026-12-09; wrong) | Quarry is written in Cave (`quarry/quarry.cave`, 1577 lines). It is stable for local builds (`docs/quarry-workflow.md`) and has `build`, `check`, `analyze`, `capabilities`, `search` and `graph`. **Missing:** versions, lockfile, integrity, registry, and the §17.1 `quarry agent` verbs. |
| M5 "in progress" | Modules, generics, enums, `Result`/`?`, C FFI, integer `as`, and owning sequences and structs are in. **Not in:** closures, traits, sets. (Generic structs, ADR 0182, `std::ByteMap`/`std::Map<V>`, ADR 0175, and `f64`, ADR 0195, for owner review, arrived after this assessment.) |
| M7 | Single-thread readiness loops (`net` epoll), Magma's first slices, and TLS record I/O. No threads or async. |
| A1 and A2 (`docs/ai/ROADMAP.md`) | Structured diagnostics, `--inspect`, `--export`, `--context` and `search` exist. The `quarry agent` verbs and `quarry impact` don't. |
| A3 | Records: a loopback, single-connection SQLite app with auth and sessions. No TLS, and no non-loopback bind. |

## Blockers identified at `98724bd`

Each finding below is tied to an ADR 0169 gate. The dependency-ordered
plan records subsequent progress.

1. **No release artifact or version identity** (gates 1 and 5).
   - **Today:** a source build, `0.0.1`, and no tag scheme.
   - **Needed:** a version scheme, a build of the archive in the
     reference environment, and `--version` with the commit.
   - **Depends on:** owner decision D1.
2. **No licence files** (gate 5). The README claims MIT/Apache-2.0, but
   the files are missing. Owner decision D3.
3. **No compatibility policy** (gate 5). The draft is ADR 0169 §
   Compatibility. Owner decision D2.
4. **No truly fresh-environment rehearsal** (gate 1).
   - The reference machine had its prerequisites installed earlier.
   - **Needed:** a minimal Debian 13 container or VM. Installing its
     packages needs root, which is an owner step.
5. **No getting-started for the beta's use** (gates 1 and 2). A one-page
   "write, build and test a CLI tool" path, with `fs`, `args` and Quarry.
6. **Pinning is undocumented** (gate 3).
   - **The minimum:** document commit-pinned source trees.
   - **Better, for 0.2:** a Quarry lockfile with the content fingerprints
     the compiler already computes for `--export`.

**Not blockers on this evidence, but tracked:**
- **A field of a sequence element in place** (decision L2 below).
  - Agents keep hitting it (E0315).
  - Each hit costs one repair, and it never caused a failed task.
  - It is the language question most likely to matter for data-oriented
    programs.
- **No "did you mean" for an unknown item** (E0602 `fs::read_path`, E0200
  `append_i32`). The owner rule is to offer a note only when certain. A
  near-name list labelled as candidates would need a ruling on whether
  that counts.
- **Maps, sets and generic structs.** Generic structs (ADR 0182) and
  `std::Map<V>` (ADR 0184) now exist, both for owner review; sets do not.
  In journey 6 (2026-12-11) both models used `std::Map` without errors; earlier
  evaluations worked around maps with parallel sequences.

## Language decisions

None is a conformance bug against an adopted rule. The owner's direction
on each is at the top of this page.

### L1. Literal arithmetic as an operand

```cave
fn main() -> i32 {
    let x: i64 = 5
    let a: i64 = 2 - 1      // accepted
    if x > 2 - 1 {          // E0309
        print(2)
    }
    return 0
}
```

- **Today:** E0309, "cannot compare `i64` with `i32` using `>`". The note
  says to write a single literal, or to use `(...) as i64`.
- **The adopted rule** (`docs/spec/semantics.md`, "Integer literal
  typing"): rule 3 types a *literal* from the other operand, and rule 4
  defaults everything else to `i32`. `2 - 1` is not a literal, so it is
  `i32`, and the behavior **conforms**.
- **Recommendation:** extend rule 3 to expressions built only from integer
  literals.
  - Their range is checked in the target type at compile time.
  - This only accepts programs that are rejected today, so no valid
    program changes meaning.
  - It removes an inconsistency: the same expression already adapts in a
    typed `let` or a `return`.
  - It needs an ADR.

### L2. A field of a sequence element, read or written in place

```cave
struct Conn { fd: i32, open: bool }
fn main() -> i32 {
    var conns: [Conn] = seq_new()
    push(conns, Conn { fd: 3, open: true })
    if conns[0].open {          // E0315
        print(1)
    }
    conns[0].open = false       // E0315
    return 0
}
```

- **Today:** E0315, with the ADR 0113 note to borrow the element first:
  `let w = &mut conns[0]`, then `w.open = false`.
- **The adopted rules:** ADR 0039 lets a sequence element be borrowed, and
  ADR 0113 adopted the note. No ADR allows projecting through `s[i]`, so
  this **conforms**.
- **Conformance bug found:** E0315's message says a sequence element
  "cannot be borrowed or projected". A borrow `&mut conns[0]` *is* allowed,
  and is the documented fix. **Fixed after this assessment:** the message
  now says the element "cannot be projected in place" and gives the borrow
  as the fix (`sequence_element_projection_message_allows_the_borrow`).
- **Recommendation:** allow reading and assigning a **copyable** field
  through `s[i].f`.
  - Treat it as a bounds-checked access to that one field. It creates no
    lasting loan, and it is checked against live loans on `s` like any
    use of `s`.
  - Owning fields stay as they are.
  - Needs an ADR that covers relocation: no reference to the element
    survives the statement.

### L3. A type parameter that shares a name with a type

```cave
struct T { v: i32 }
fn first<T>(x: T) -> T {
    return x
}
fn main() -> i32 {
    let a = first::<i32>(7)     // E0300: expected `q3::T`, found an integer literal
    print(a)
    return 0
}
```

- **Today:** inside `first`, `T` names the module's struct, not the type
  parameter. With a function named `T` instead, the parameter wins (fixed
  in `ed9b821`).
- **The adopted rule:** ADR 0019 and the spec give no rule for this. It is
  **unspecified**.
- **Recommendation:** the type parameter wins inside its function, as in
  Rust and Go. A struct or enum with the same name in scope gets a
  diagnostic at the parameter, saying it hides that type.
  - **Correction:** this said no valid program changes meaning. The
    owner found one: with the same `struct T`, `first::<i32>(T { v: 7 })`
    compiled on `c4c02dc` and printed `7` for the field, because the type
    argument was ignored. Under the new rule it fails with E0300.
- **Adopted (ADR 0170), implemented:** the parameter wins, and E0205 is a
  warning at the parameter. The program above is the migration example.

### L4. Reject fixed tables of string literals for beta.1

```cave
fn main() -> i32 {
    var i = 0
    while i < 3 {
        let names = ["low", "middle", "high"]
        print(len(names[0]))
        i = i + 1
    }
    return 0
}
```

- **At `05bf4a3`:** accepted; prints `3` three times; under ASan, "39 byte(s)
  leaked in 9 allocation(s)". Arrays have no element destructors, and an
  annotated `[str; 3]` is already E0506.
- **What was fixed first:** the same bypass with a *named* owning value,
  `let a = [t]` for a `str` or `bytes` `t`, was a heap use-after-free
  (the array copied `t`, which stayed usable and was freed elsewhere). It
  is now E0506, as are owning enums and structs in an inferred array. A
  literal made entirely of string literals stayed accepted, leaking only,
  until the L4 decision rejected it too (`f7e4ef9`).
- **Since then:** a table also cannot be an enum payload or a generic
  function's type argument (E0506): an enum, or a generic that stored it
  in a container (`[T]`, `Option<T>`), needed drop glue that does not
  exist, and `check` said ok while the C build failed. `id(["a", "b"])`,
  which compiled and only leaked, is rejected with them.
- **Options:** (a) reject literal tables too, and rewrite them as
  sequences; (b) give arrays element destructors, the deferred "owning
  array element" (an ADR).
- **Owner decision:** (a) for beta.1. A loop over input can allocate a new
  table on every iteration. The checker gives E0506 at the literal; use a
  sequence of strings and borrow its elements. This enforces the existing
  array-element restriction in ADR 0038. Array element destructors would
  require a separate ADR.

## Dependency-ordered plan

1. **Owner decisions.** D1–D3, L3 and L4 are settled. Both approved
   licence files are in the rehearsal archive. L1 and L2 are deferred.
2. **Version identity.** The compiler reports the source commit, and
   Quarry reports its version. Set the shared number to `0.1.0-beta.1`
   in the release commit.
3. **Archive.** `tools/release/build-archive.sh` produced the Debian 13
   archive rehearsed above.
4. **Docs.** The archive contains the install instructions, limitations,
   pinning guide, CLI walkthrough and draft release notes.
5. **Fresh rehearsal.** The CLI, SQLite, Records and separate-repository
   journeys passed on the development checkpoint above.
6. **Second AI journey.** Run the larger multi-file or Records task with
   two model size classes and the held-out grader.
   - **Run 2026-12-11** (STATUS, beta journey 6): a two-module task from
     scratch, Sonnet and Haiku, 14/14 held-out cases each.
   - **Run 2026-12-11** (STATUS, beta journey 7): adding an `export`
     command to Records, Sonnet and Haiku, 12/12 held-out checks each; the
     repository's Records tests pass except the one that pins the usage
     text the task extended. **Item 6 is done.**
7. **Release candidate.** Verify the ADR 0169 gates against the versioned
   candidate, record the outputs and tag `v0.1.0-beta.1` with owner approval.
   - **Done 2026-12-11** for the local candidate at `9ba2894` (archive
     SHA-256 `23076e7e…84a7`), then for its replacement at `4aed217`
     (archive SHA-256 `d91df438…5d04`): gates 1–5 passed for both,
     recorded above. The tag waits for the owner.
