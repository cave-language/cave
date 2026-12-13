# Cave vs C vs Rust — cross-language micro-benchmarks

A small, honest comparison of Cave against equivalent C and Rust on four
workloads. **Not** a superiority claim: these are micro-benchmarks, Cave compiles
*through* a C backend (so it inherits GCC's codegen), and the interesting results
are as much about the two host toolchains as about Cave. Re-run on your own
hardware (`bench/cross/cross_compare.sh` for the language comparison;
`bench/cross/direct_compare.sh` to contrast the default direct-local emitter
against the previous one with `--no-direct-locals`) and record your environment.

## Method

- Every implementation takes the **same input** and produces the **same
  observable output** (verified equal before timing — see below).
- Each program prints an accumulator so its work cannot be dead-code eliminated;
  the arithmetic workloads use a **serial data dependency** and the sequence
  workloads use a **runtime-variable length**, so the loops are not closed-form
  eliminated or scalar-replaced away.
- All integer arithmetic is 32-bit two's-complement wrapping (Cave's `i32`): C
  accumulates in `uint32_t` and reinterprets; Rust uses `wrapping_*`.
- Runtime = wall time, peak RSS = child `ru_maxrss` (`bench/run_rss.py`), **11
  runs** each; min / median / max reported so run-to-run spread is visible.

### Environment (record your own)

| | version / flags |
|---|---|
| C | `cc (Gentoo) 16.2.1 20260926` (gcc), `-std=c11 -O2` |
| Clang | `clang 23.1.6` (backend-comparison section), `-std=c11 -O2`/`-O3` |
| Rust | `rustc 1.93.0`, `-O` |
| Cave | this tree's `cave`, `build --emit-c` then `cc -O2` (direct-local emitter, the default; `--no-direct-locals` selects the previous one) |
| Host | Gentoo Linux x86-64 |

Cave emits C and compiles it with the **same gcc** used for the C column, so
where Cave and C agree the difference between them is noise; where Rust differs,
that is GCC vs LLVM on the same source algorithm.

### Correctness (identical output, checked before timing)

| workload | output |
|---|---|
| `int_loop` | `632199937` |
| `seq_temporary` | `-846231809` |
| `seq_interleaved` | `0` then `0` |
| `manifest_parse` | `121000000` |

## Results (median ms / peak RSS KB, 11 runs; min–max in notes)

### W1 — tight integer loop (`acc = acc*1000003 + i + 7`, 120 M iters, serial)

| impl | median ms | peak RSS KB | time min–max |
|---|---:|---:|---|
| C (gcc -O2) | 196.9 | 7620 | 196.8–199.5 |
| Rust (-O) | **34.7** | 7576 | 34.4–35.2 |
| Cave (heap) | 197.1 | 7600 | 196.8–201.1 |

No sequences, so placement does not apply. **Cave ≈ C** (same gcc backend). Rust
is ~5.7× faster: LLVM parallelizes this first-order linear recurrence (verified
O(N): 60 M → 18 ms, 120 M → 35 ms), which gcc leaves as a latency-bound serial
`imul` chain. This row measures the two host toolchains, not language overhead —
Cave's number *is* gcc's.

### W2 — short-lived dynamic sequence (reclaimed loop temporary, 2 M iters)

Each inner iteration builds a sequence of **runtime-variable length (1–7)** whose
contents depend on the running accumulator, sums it, and drops it — a genuine
per-iteration allocation in all three (no scalar-replacement).

| impl | median ms | peak RSS KB | time min–max |
|---|---:|---:|---|
| C (gcc -O2) | 64.6 | 7612 | 63.3–66.5 |
| Rust (-O) | 79.0 | 7600 | 77.5–82.6 |
| Cave (heap) | 65.4 | 7600 | 63.3–66.3 |
| Cave (data-stack) | 65.3 | 7640 | 62.9–67.6 |

Cave ≈ C, both ~1.2× faster than Rust's `Vec` here. **Cave's adaptive placement
keeps this on the heap** (`cost-model-heap (potential growth across iterations)`:
the push loop could accumulate across iterations), so `data-stack` == `heap` —
the cost model correctly declines a placement that would not help. See "What
placement contributes" for the shape where it does.

### W3 — interleaved sequence growth (two sequences, 3 M pushes each)

| impl | median ms | peak RSS KB | time min–max |
|---|---:|---:|---|
| C (gcc -O2) | 19.7 | 24904 | 19.4–21.2 |
| Rust (-O) | 23.1 | 25028 | 22.2–24.9 |
| Cave (heap) | 19.9 | 24716 | 19.4–21.5 |
| Cave (data-stack) | 20.3 | 24868 | 19.1–21.1 |

All three within ~15% on time and within noise on RSS. Cave's adaptive again
keeps it on the heap (`cost-model-heap (no measured advantage)`: forcing
data-stack here is the measured interleaved-growth blow-up), so `data-stack` ==
`heap` — the correct decision.

### W4 — small manifest parser (1 M re-parses of a 160-byte manifest)

Single-pass byte state machine counting `dep:`-prefixed line lengths; no
allocation, so placement does not apply.

| impl | median ms | peak RSS KB | time min–max |
|---|---:|---:|---|
| C (gcc -O2) | 329.0 | 7580 | 325.7–333.2 |
| Rust (-O) | **272.1** | 7608 | 270.5–274.8 |
| Cave (heap) | 331.5 | 7624 | 313.3–357.7 |

Cave ≈ C (same backend); Rust ~1.2× faster. The manifest is loop-invariant but
none of the three toolchains hoisted the parse out of the loop (times scale with
the re-parse count), so this reflects real byte-scanning throughput.

## What placement contributes

The two sequence workloads above are, correctly, left on the heap by the adaptive
cost model. Placement's measured win is on a **bounded reclaimed loop temporary**
(fixed, straight-line pushes, dropped each iteration) — where adaptive *does*
select the data stack. On `bench/cases/dead_temporary_used.cave` (2 M iterations,
11 runs):

| Cave backing | median ms | peak RSS KB |
|---|---:|---:|
| heap | 34.6 | 7624 |
| data-stack (adaptive) | **18.8** | 7640 |

~1.8× faster with **flat peak RSS** — a reclaimed bounded temporary never
over-allocates, so the speed-up carries no memory cost. (The same shape wrapped
in a locally-matched `Option` — ADR 0035 — measures 31.3 → 21.2 ms, likewise
flat RSS; see `../README.md`.) gcc scalar-replaces the equivalent fixed-size C
allocation entirely, which is why this placement contrast is shown Cave-internal
(heap vs data-stack) rather than as a cross-language row.

## Backend comparison: GCC vs Clang on identical C

The Cave-vs-Rust gap above changed the frontend, optimizer, and flags all at
once. To isolate the **optimizer**, compile the *same* C — both the handwritten
version and Cave's emitted C — through GCC and Clang at `-O2` and `-O3`, with
matching (default generic x86-64) target settings. Focused on the two workloads
where Rust led (`bench/cross/backend_compare.sh`, 11 runs, median ms):

### W1 recurrence

| source | gcc -O2 | gcc -O3 | clang -O2 | clang -O3 |
|---|---:|---:|---:|---:|
| handwritten C | 196.6 | 196.8 | **34.3** | 34.4 |
| Cave-generated C | 196.8 | 196.8 | 50.6 | 50.6 |
| Rust (reference) | | | 34.7 | |

- **The 5.7× gap was the optimizer, not the language.** Handwritten C under Clang
  (34.3 ms) equals Rust (34.7); under GCC the *same source* is 196.6. Clang
  parallelizes this first-order linear recurrence; GCC leaves it a latency-bound
  serial `imul` chain.
- **Clang recovers most of it on unchanged Cave output:** GCC→Clang on Cave's
  emitted C is 196.8 → 50.6 ms (3.9×) — a practical win available today through
  the current backend, just by the C compiler Cave invokes.
- **Residual (50.6 vs 34.3, ~1.5×), inspected — and the cause pinned down (Part
  B).** The first suspect, Cave's `goto` control-flow shape, turned out **not** to
  be it. It is Cave's **slot + per-operation temporary value representation** —
  the loop/recurrence variables kept in named `s0`/`s1` locals, loaded into
  fresh `v`-temporaries and stored back each iteration. Controlled contrast under
  Clang `-O2`, same computation and wrapping-arith helpers, loop form held fixed
  as `while (1) { … if (!cond) break; … }`:

  | value representation | Clang -O2 |
  |---|---:|
  | direct locals (`acc`, `i`) | **34.4 ms** |
  | slot + `v`-temporaries (as Cave emits) | 50.7 ms |

  The slot/temporary shuffling blocks Clang's recurrence parallelization even
  after `mem2reg`. The earlier `goto`/slot loop was slow because it was *also*
  slot-style, not because of the `goto`.
- **Structured-loop emission tested in Cave's own emitter.** An opt-in
  `--experimental-structured-loops` recognizes a canonical single-loop function
  and emits a C `while` instead of `goto` (behavior identical, verified). On the
  recurrence it stays **50.6 ms under Clang** — no improvement — because it keeps
  the per-value temporaries. So the control-flow form was a red herring.
- **Direct-local value inlining — now the default emitter, and it recovers the
  gap.** The default emitter inlines single-use, pure, non-trapping scalar values
  (a `Const`/`Unary`/`Binary`, or a `Load` of a bare non-address-taken scalar
  slot) into their one consumer, so Cave emits
  `s0 = cave_add_i32(cave_mul_i32(s0, 1000003), …)` instead of the `v`-temporary
  chain — and, critically, **does not declare the inlined values** (a stray
  unused C local was itself enough to flip Clang's heuristic: `34 → 50 ms`).
  `--no-direct-locals` selects the previous named-temporary emitter.
  Result on the recurrence, Cave-generated C:

  | emitter | gcc -O2 (`--release`) | clang -O2 |
  |---|---:|---:|
  | previous (`--no-direct-locals`) | 196.6 ms | 50.6 ms |
  | default (direct-local) | 196.8 ms | **34.4 ms** |

  Cave-generated C now reaches the handwritten-C / Rust result (34.4 ≈ 34.3 ≈
  34.7) under Clang, with **no regression** under GCC. The two experiments do not
  interact: inlining alone recovers it (even with the `goto` loop form);
  structured loops are neither necessary nor sufficient. The manifest parser (the
  regression benchmark) is unchanged either way — its hot loop has stores between
  the loads, so fewer values inline — confirming no harm (gcc 316→317, clang
  317→318, output identical). Correctness: output parity with the default emitter
  across every example and bench case under both placements, plus the sanitizer
  sweep, interpreter/native parity, and new e2e regressions.
- **Correctness hardening + placement re-measurement (this slice).** The sharp
  worry with folding a slot load through several expressions is that the folded
  read materializes at the *wrong* point. It does not: the fixpoint drops a
  candidate whenever any C-emitting instruction (a store, a call) lies between its
  definition and use, so the read is always materialized at or before the first
  such instruction. Verified on the emitted C — e.g. `x` overwritten between two
  folds emits `s1 = …s0…` (pre-store) then `s0 = …` then `s2 = …s0…` (post-store).
  A dedicated oracle suite (`direct_locals_folding_*`) runs nine programs —
  overwrite-after-fold, a call between fold and use, short-circuit `&&`/`||` with a
  guarded side effect, wrapping overflow, trapping `Div` ordering, a real div-by-
  zero trap, the deep recurrence fold, cast barriers, and a folded branch
  condition — through the **reference interpreter** as oracle and compares, under
  **both gcc and clang** at `-O2`, with and without the flag (44 oracle-checked
  native runs; the sequence case also under heap and data-stack). All match.
  Re-running the suite as default-vs-direct under both placements and both
  compilers shows the recurrence gain retained (clang `50.8 → 34.6 ms`) with **no
  repeatable regression** anywhere — `seq_temporary` (~65 ms), `seq_interleaved`
  (~20 ms, RSS flat ~24.7 MB) and `manifest_parse` (~317 ms) are flat within
  run-to-run spread under heap *and* data-stack. **Direct-local emission is now
  the default emitter** (`--no-direct-locals` selects the previous one;
  `--experimental-direct-locals` is a compatibility alias). Reproduce the
  default-vs-previous contrast above with `bench/cross/direct_compare.sh`.

### W4 manifest parser

| source | gcc -O2 | gcc -O3 | clang -O2 | clang -O3 |
|---|---:|---:|---:|---:|
| handwritten C | 327.8 | 444.5 | 265.5 | 264.6 |
| Cave-generated C | 314.9 | **245.9** | 319.8 | 329.0 |
| Rust (reference) | | | 271.4 | |

No new backend needed here either: **Cave-generated C under `gcc -O3` (245.9 ms)
is the fastest of all and beats Rust (271.4)**. Clang does not help Cave's output
on this one, and `gcc -O3` *regresses* the handwritten C (444.5 — an O3
pessimization). A flag choice on the current backend already closes and reverses
the parser gap.

### Separate result — fixed-size allocation elimination

A fixed-size short-lived allocation can be scalar-replaced away (and here, since
the sum is compile-time derivable, fully eliminated). The Cave side is
`bench/cases/dead_temporary_used.cave`; handwritten C is `seq_fixed.c` (medians):

| build | gcc -O2 | clang -O2 |
|---|---:|---:|
| handwritten C | 1.8 | 2.2 |
| Cave-generated C, **heap** | 32.9 | **2.2** |
| Cave-generated C, **data-stack** | 19.0 | 26.7 |

- Both compilers eliminate the handwritten allocation (~2 ms).
- **Clang eliminates Cave's heap-backed sequence too (2.2 ms); GCC does not
  (32.9 ms).** So Cave's heap "allocation overhead" on a bounded temporary is a
  GCC limitation, not fundamental.
- **Neither compiler elides Cave's data-stack frame calls** (19.0 / 26.7 ms): the
  opaque `cave_frame_*` runtime blocks the elimination the heap path allows under
  Clang. (This is the codegen-gap already tracked by `dead_temporary.cave`.)
- Where Cave's generated code could improve: emit sequence ops the host optimizer
  can see through, so provably-bounded temporaries become eliminable — and note
  that the data stack's opaque runtime can *prevent* an elimination the heap path
  would permit.

## Takeaways (honest)

- Cave's runtime tracks its **C backend**: on W1/W4 Cave and C are within noise.
- The Cave-vs-Rust gaps were **optimizer**, not language: Clang on unchanged Cave
  output recovers 3.9× on the recurrence (196.8 → 50.6 ms), and `gcc -O3` on Cave
  output already beats Rust on the parser (245.9 vs 271.4). A new backend is not
  the near-term lever for these workloads. A compiler/flag choice recovers most
  of it (Clang on the recurrence: 3.9× on unchanged Cave output; `gcc -O3` beats
  Rust on the parser). The recurrence residual was a **codegen value-
  representation** question, not control flow:
  1. **direct-local value inlining** — *the default emitter* (opt out with
     `--no-direct-locals`): inlining single-use pure scalar values into their
     consumer (and not declaring them — a stray unused local alone flipped Clang
     34→50 ms) brings Cave's recurrence to **34.4 ms under Clang**, matching
     handwritten C / Rust, with no
     GCC or manifest regression. Structured-loop emission alone did not help.
  2. **emit optimizer-visible sequence ops** so bounded temporaries can be
     scalar-replaced (Clang already does this for the heap path; the data-stack
     runtime currently blocks it) — still open.
- Cave's **adaptive placement** matched C/Rust on genuine allocation workloads
  and correctly declined the data stack where measurement shows no benefit; its
  win is on bounded reclaimed temporaries, with no memory penalty.
- **Cross-function placement stays deferred**: the measured levers above are
  cheaper than new analysis or a new backend.
- Micro-benchmarks only — no claim beyond these exact kernels, inputs, and host.
