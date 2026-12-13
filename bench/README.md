# Allocation comparison harness (heap vs data-stack sequences)

A small, honest measurement tool for ADR 0014 §11. It counts **real allocator
calls** made by a compiled Cave program under each sequence backing strategy.
It is a measurement tool, **not** part of the compiler, and makes **no**
superiority claim: the point of supporting both strategies is to pick the right
one per workload (M4), not to prove one always wins.

## Workloads

The measured workloads live in `bench/cases/` (durable and reproducible — run
them through `alloc_compare.sh` / `time_compare.sh`):

| File | Pattern | Adaptive picks |
|---|---|---|
| `accumulator.cave` | single long-lived growing sequence | heap |
| `interleaved.cave` | two long-lived sequences growing interleaved | heap |
| `loop_temporary.cave` | bounded per-iteration temporary | data-stack |
| `growth_multi.cave` | two temporaries both grown in an inner loop | heap (growth) |
| `dead_temporary.cave` | **codegen-gap tracker**: trivially-used bounded temp | data-stack |
| `dead_temporary_used.cave` | same shape, contents used in the result | data-stack |

`dead_temporary.cave` is kept as a **benchmark for future codegen work**, not a
placement target: the C backend eliminates its dead heap allocation while the
data-stack frame calls survive, so heap measures faster. Its paired
`dead_temporary_used.cave` shows the result reverses once the sequence does real
work. See "How far the loop-temporary rule generalizes (M4.2)" below.

## How it works

`alloc_count.c` wraps `malloc`/`realloc`/`free` (via the GNU linker's `--wrap`)
to count calls and bytes requested, reporting to stderr at exit. The report path
itself is excluded from the counts.

```sh
cargo build -p cave-cli
CAVE=target/debug/cave bench/alloc_compare.sh path/to/prog.cave
```

For each strategy it runs `cave build --emit-c --experimental-placement <s>`,
links the generated C with the counter under `--wrap`, runs it, and prints the
counts. Requires a GNU-compatible linker (`--wrap`) and a C compiler.
If a workload exits nonzero, its diagnostics are printed, the failing strategy
and exit status are reported, and the comparison stops with a nonzero status.
Compiler and linker failures also stop the comparison.

## What is and isn't measured

- **Measured**: `malloc`/`realloc`/`free` call counts, total bytes *requested*.
- **Not yet measured here**: bytes *reserved* vs live, retained-but-unused
  (abandoned) storage, bytes copied during growth, wall-clock time, peak RSS.
  These are planned extensions; do not infer them from the call counts.
- `bytes_requested` for data-stack counts **backing-block** acquisitions (a
  block serves many sequences and growth steps), so it is not comparable
  one-to-one with per-object heap bytes.

## Measured results (M3.6; record your own environment)

Measured on the development machine (Gentoo Linux, gcc 16.2, `-O2`). These are
reproducible measurements, not a superiority claim; re-run the harness on your
hardware. Each shows where a strategy wins **and** where it loses, to inform
M4's adaptive planner.

### 1. Single accumulator — `push` a sequence 10 000 times

| strategy | malloc | realloc | free | allocator calls | bytes requested |
|---|---:|---:|---:|---:|---:|
| heap | 0 | 13 | 1 | 14 | 131 056 |
| data-stack | 6 | 0 | 6 | **12** | **86 112** |

Data-stack does **zero** reallocations: the sequence is always the frame's
most-recent allocation, so it grows **in place** (ADR 0014 §3), copying only
when a backing block fills. **Data-stack wins** on both calls and bytes.

### 2. Two sequences, 1 000 interleaved pushes each

| strategy | malloc | realloc | free | allocator calls | bytes requested |
|---|---:|---:|---:|---:|---:|
| heap | 0 | 18 | 2 | 20 | **16 352** |
| data-stack | 6 | 0 | 6 | **12** | 16 480 |

Fewer allocator calls for data-stack, but **slightly more bytes** — the earlier
sequence relocates and abandons storage when the later one blocks its in-place
growth. **Heap wins on memory compactness here** — the trade-off the M4 planner
must weigh per workload.

### 3. Loop temporary — 2 000 iterations, a fresh sequence per iteration (ADR 0016)

| strategy | malloc | realloc | free | allocator calls | bytes requested |
|---|---:|---:|---:|---:|---:|
| heap | 0 | 2 000 | 2 000 | 4 000 | 32 000 |
| data-stack | 2 | 0 | 2 | **4** | **4 128** |

The per-iteration temporary is dropped at the end of each loop body, so the
data-stack reclamation checkpoint (ADR 0016) returns its space to the frame
every iteration: memory stays bounded and the whole loop costs **4** allocator
calls vs **4 000**. **Data-stack wins decisively** — the long-running-handler
case the directive targets.

### Reading the allocation-call results

Data-stack reliably cuts **allocator-call count** (block-granularity
acquisition + reclamation vs per-object malloc/realloc/free). It cuts **bytes**
when one sequence dominates or temporaries are reclaimed, but can use **more**
bytes when several sequences grow interleaved in one frame (abandoned storage).
Call count alone is not a reliable signal — see time/RSS below.

## Time & peak RSS (M4.1; `bench/time_compare.sh`)

Wall time (min of 5 runs) and peak child RSS (`os.wait4` ru_maxrss), `-O2`, on
scaled workloads so allocation dominates process overhead. `data-stack-all`
forces every eligible site onto the data stack; `data-stack` is the **adaptive
cost model** (M4.1), which chooses per site.

| Workload | heap | data-stack-all (force) | data-stack (adaptive) |
|---|---|---|---|
| Accumulator, 10 M pushes | 32 ms / 40.6 MB | 49 ms / 62.3 MB | **32 ms / 40.6 MB** |
| Interleaved, 3 M ×2 | 20 ms / 24.9 MB | 102 ms / 57.5 MB | **20 ms / 24.9 MB** |
| Loop temporary, 2 M iters | 33 ms / 7.8 MB | 18 ms / 7.9 MB | **18 ms / 7.8 MB** |

**The decisive finding:** fewer allocator calls did **not** translate into lower
runtime or RSS for growing long-lived sequences. Forcing data-stack is **1.5×
slower and 1.5× larger** on the accumulator and **5× slower, 2.3× larger** on
interleaved growth — block doubling over-allocates and abandoned storage is
retained until teardown. Data-stack wins clearly only for the **reclaimed loop
temporary** (1.8× faster), where per-iteration reclamation avoids millions of
allocator calls.

### The cost-model rule (M4.1)

From these measurements, the adaptive strategy selects, **statically per
eligible site**:

- **data-stack** for a sequence whose drop (reclamation point) is inside a
  **loop** — a reclaimed temporary (measured faster, bounded memory);
- **heap** for every other eligible site (long-lived or non-loop) — measurement
  shows no data-stack advantage there, and often a penalty.

The adaptive column above confirms it picks the winner in all three cases. Where
measurement does not support a reliable data-stack rule (anything but a loop
temporary), the model uses the **heap fallback** and `cave analyze` reports the
reason (`cost-model-heap (no measured advantage)`). Eligibility is unchanged;
only selection consults the cost model.

Not yet measured: bytes copied during growth, tail latency, multi-threaded
contention.

## How far the loop-temporary rule generalizes (M4.2)

Testing nested loops, multiple live temporaries, and growing temporaries (min of
5 runs, scaled):

| Case | `cave analyze` picks | heap | force data-stack | adaptive |
|---|---|---|---|---|
| Nested loop, **trivially-used** bounded temp (2M) | data-stack | 1.8 ms | 4.9 ms | **4.9 ms** |
| Nested loop, trivially-used bounded temp (20M) | data-stack | 1.8 ms | 36 ms | **36 ms** |
| Nested loop, **genuinely-used** bounded temp (2M×3 push) | data-stack | 35 ms | 20 ms | **20 ms** |
| Two bounded temps / iter | data-stack | 25 ms / 7.9 MB | 13 ms / 7.9 MB | **13 ms** |
| One temp grown in inner loop | heap (growth) | 2.9 ms / 7.9 MB | 2.7 ms / 7.8 MB | **2.9 ms** |
| **Two temps grown in inner loop** | heap (growth) | **11 ms / 7.8 MB** | **205 ms / 65 MB** | **11 ms / 7.8 MB** |

The rule generalizes to bounded temporaries (one or several per iteration) —
they never relocate, so the data stack wins **when the sequence is genuinely
used** (nested, 3-push: 20 ms vs 35 ms; two bounded: 13 ms vs 25 ms). It does
**not** generalize to temporaries with potential growth across iterations: **two
temporaries both grown in an inner loop force each other to relocate, and forced
data-stack is 20× slower and 8× larger** (the interleaved-growth penalty, now as
loop temporaries). A single growing temporary grows *in place* (sole
allocation) and is a wash — the cost model still sends it to heap because it
cannot statically tell it is the sole grower.

**Known limitation (reconciled).** For a bounded temporary that is *trivially*
used (e.g. one push read once, never escaping), adaptive selects data-stack yet
heap is faster — 1.8 ms vs 4.9 ms at 2M, and the gap widens to 1.8 ms vs 36 ms
at 20M. The cause is a codegen/measurement artifact, not a placement error: the
backend C compiler **eliminates the dead heap allocation entirely** (the
sequence is provably unused), while the data-stack `cave_frame_*` calls are
opaque and are not elided. The same temporary *used non-trivially* reverses the
result (data-stack 20 ms vs heap 35 ms). A future refinement could inline/elide
trivial data-stack ops or detect eliminable temporaries; for now the rule
favors data-stack for bounded loop temporaries, which is correct whenever the
sequence does real work.

**The compiler recognizes the growth case with existing CFG/lifetime info** — no
explicit regions needed. A sequence has **potential growth across iterations**
iff a push to it lies on a cycle that avoids its `StorageLive`: it is pushed in a
loop that iterates without re-creating it, so elements can accumulate across
iterations even under a finite loop bound. The cost model keeps such sequences
on the heap (`cost-model-heap (potential growth across iterations)`); adaptive
then matches heap on the growth cases while keeping the data-stack wins on
genuinely-used bounded ones. Explicit regions stay deferred: no measured case
showed a repeatable benefit that static inference could not capture.

## Wrappers and placement eligibility (M4 follow-up)

A sequence that is data-stack eligible on its own can lose that eligibility when
it is wrapped. The trio `wrap_bare.cave` / `wrap_option.cave` /
`wrap_identity.cave` runs the **identical** genuinely-used bounded loop temporary
behind three surfaces and isolates exactly that effect (min of 7 runs, `-O2`,
same machine as above):

| Form | `cave analyze` selects | time heap → data-stack | allocator calls heap → data-stack |
|---|---|---|---|
| `wrap_bare` (control) | **data-stack** `(loop temporary)` | 33 ms → **19 ms** | 4,000,000 → **4** |
| `wrap_option` (`Option` + `match`) | **data-stack** `(loop temporary)` | 31 ms → **21 ms** | 4,000,000 → **4** |
| `wrap_identity` (`identity<[i32]>`) | heap `(escapes-frame)` | 34 ms → 34 ms | 4,000,000 → 4,000,000 |

The `Option` round-trip is now recovered (**ADR 0035**): it is recognized as a
**local enum round-trip** and is data-stack eligible, so adaptive selects the
data stack and the measured win repeats — ~1.5× faster and a **million-fold**
drop in allocator calls (4 vs 4,000,000), matching the bare control. The
`identity<T>` form stays on the heap, which is correct (see below). Eligibility
is still a strategy-independent program property: an *ineligible* sequence falls
back to heap under every strategy.

**Why each wrapper behaves this way.** Eligibility is intraprocedural: a sequence
escapes if the `Move` of its slot flows to a `Return` or `Call`, or
(conservatively) anywhere its result is not stored back into a local sequence
slot (`crates/cave-ir/src/placement.rs`).

- **`Option` — recovered (ADR 0035).** `Option::Some(t)` lowers to a `Move` of
  `t` feeding a `MakeEnum`; the `match` reads the payload back out with
  `EnumField`. The enum is built, matched, and dropped entirely within the loop
  body — **nothing leaves the frame**. The placement analysis now recognizes this
  round-trip on the existing IR (the ownership flow ADR 0022's drop elaboration
  already follows): it joins the `t → enum → binder` move chain into one
  component and clears the escape **only when the carrier enum provably does not
  escape** — never returned, passed to a call, `&mut`-borrowed, nested, dropped
  (the per-enum destructor would heap-free a frame buffer), or reached by an
  ambiguous join. Any of those keeps the pre-ADR heap behavior.
- **`identity<T>` — correct conservatism, deferred.** Here the sequence is a
  `Call` argument: it genuinely moves into another function's frame. An
  intraprocedural analysis cannot prove the callee returns the buffer into the
  caller's frame (a different body or monomorphization might retain or relocate
  it), so heap is the **correct** choice, not an artifact. Recovering it would
  require interprocedural escape summaries — a much larger effort, deferred until
  a workload justifies it.

The regressions `data_stack_matches_heap_sequence_through_option` /
`_through_identity` and `enum_round_trip_sequence_is_sanitizer_clean_under_both_placements`
(in `crates/cave-cli/tests/e2e.rs`), plus the placement unit tests and the
sanitizer sweep, pin correctness: identical output under heap and data-stack and
exactly-once cleanup under both. The `identity` row still documents the deferred
cross-frame case.

**Peak RSS and spread (closeout).** `wrap_option`, 15 runs, min / median / max:

| backing | time ms (min/med/max) | peak RSS KB (min/med/max) |
|---|---|---|
| heap | 30.4 / 31.3 / 41.4 | 7404 / 7716 / 7884 |
| data-stack (adaptive) | 20.8 / 21.2 / 22.3 | 7624 / 7624 / 7864 |

The ~1.5× median speed-up comes with **no memory cost** — peak RSS is flat
(medians 7716 vs 7624 KB, within process-baseline noise) — and data-stack has the
**tighter** time spread. Expected: this is a single bounded reclaimed loop
temporary, which never over-allocates; the data-stack RSS blow-up only appears
for co-live interleaved growth, which the cost model already routes to the heap.

## Timing runner (`run_rss.py`)

```sh
RUNS=5 python3 -I bench/run_rss.py COMMAND [ARG...]
```

Runs the command `RUNS` times (a positive integer, default 5), discards its
stdout, and prints one line with the run count and the min / median / max of wall
time (ms) and peak RSS (KB). Statistics are printed only if every run succeeds.

| Exit | Meaning | stderr |
|---:|---|---|
| 0 | all runs succeeded | whatever the command wrote |
| 1 | a run failed; remaining runs are skipped | the command's own output, then `command failed status=N`, where `N` is the raw wait status (exit code 23 is 5888) |
| 2 | no command, or `RUNS` is not a positive integer; nothing is run | `run_rss: ...` |

A command that cannot be executed (for example, not found or not executable)
also exits 1, with `run_rss: cannot execute ...` before the status line. Tests:
`cargo test -p cave-cli --test bench_rss` (requires `python3`).

## Cross-language comparison (Cave vs C vs Rust)

`bench/cross/` compares Cave against equivalent C and Rust on four workloads — a
tight integer loop, a short-lived sequence, interleaved sequence growth, and a
small manifest parser — with identical inputs and outputs, documented
versions/flags, and median runtime + peak RSS with spread over repeated runs (the
sequence cases include Cave's heap and adaptive results). Run it with
`bench/cross/cross_compare.sh`; results and the honest caveats (Cave tracks its C
backend; LLVM wins on the recurrence and the parser; adaptive correctly declines
the data stack on both cross-language sequence shapes) are in
`bench/cross/README.md`.

## Caveats

- One frame per function (M3); per-scope frames arrive in M3.4. A loop that
  creates many short-lived sequences accumulates abandoned storage until the
  function returns — a known limitation, measurable here.
- Eligibility is conservative (ADR 0014 §5): sequences that escape, are
  `&mut`-borrowed, or receive a foreign buffer stay on heap and show identical
  counts under both strategies.
