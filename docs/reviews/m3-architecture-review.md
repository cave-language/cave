# Cave M3 — Architecture & Benchmark Review

- Date: 2026-11-24
- Tag: `v0.3.0-m3`
- Scope: data stacks, placement-independent owning values, strings & binary.
- Audience: project owner; input for the M4 adaptive allocation planner.

This review is required before M4 begins. It covers the M3 architecture,
reproducible benchmarks, remaining limitations, outstanding proof obligations,
AI-evaluation status, and the proposed M4 plan.

## 1. What M3 delivered

M3 turned Cave from a fixed-size-data language (M2) into one with **owning,
growable values** and a **placement-independent memory architecture** — the
realization of ADR 0004's five axes for the first genuinely owning types.

| Area | Delivered | ADR |
|---|---|---|
| Ownership model | copyable vs move-only vs needs-drop as independent properties; CFG move/init checker (E0500/E0501); exactly-once drop; partial moves rejected | 0011 |
| Owning sequence `[T]` | growable, move-only, placement-agnostic; `seq_new`/`push`/`len`/indexing; `may_invalidate` relocation effect; drop elaboration (E0505 conditional-ownership, E0509 discarded) | 0012/0013 |
| Heap backing | doubling growth, capacity-overflow & alloc-failure traps, bounds checks, free-on-drop | 0013 |
| Data-stack backing | function-scoped bump arena, static per-slot selection (no runtime dispatch), in-place/relocate growth, collective reclamation; conservative non-escaping eligibility with heap fallback; `cave analyze` reports backing + reason | 0014 |
| Nested-scope reclamation | drop-point reclamation checkpoints (cursor reset, never a free); bounded loop memory; five lifetimes kept distinct | 0016 |
| `u8` scalar | unsigned 8-bit, wrapping, no implicit conversion | 0015 |
| `bytes` = `[u8]` | alias, zero duplicated allocator; raw binary, no UTF-8 obligation | 0015 |
| `str` | distinct UTF-8-validated type over the same storage; byte-indexed, not growable/assignable | 0015 |
| UTF-8 | one shared validator for `is_utf8` (non-trapping) and `to_str` (validate-or-trap move); `to_bytes`; rejects invalid/overlong/surrogate/>U+10FFFF/truncated; never silently replaces | 0015 |
| String literals | `"..."` → owning `str`; escapes incl. `\xHH`; compile-time UTF-8 validation (E0004/5/6) | 0015 |
| Views | whole-buffer `&bytes`/`&str` via the existing reference model; growth-while-viewed rejected (E0402) | 0015 |

## 2. Architecture

The compiler pipeline is unchanged in shape; M3 added analyses and runtime:

```
source → lex → parse → sema (types, moves) → TAST
       → lower → typed CFG IR
       → borrow-check → init/move-check → drop-elaboration (inserts Drop)
       → placement (per-slot heap/data-stack) → verify
       → C backend (heap + data-stack runtime) | reference interpreter
```

Key separations held throughout (ADR 0004):

- **Ownership → reference → location → allocation → reclamation** flows one
  way. Placement (`cave-ir::placement`) only *consumes* ownership/escape facts;
  it never changes them and never legalizes an invalid program.
- **Five lifetimes stay distinct** (ADR 0016): lexical scope (StorageLive/Dead),
  ownership (move/drop checker), reference validity (loan regions), frame
  lifetime (function), physical backing (malloc'd blocks).
- The **borrow/ownership checkers are backend-address-independent**; the new
  obligation "the chosen physical placement preserves the address stability a
  loan needs" is discharged by the data-stack growth rule (never move an
  unrelated buffer) and the `may_invalidate`/exclusive-push requirement.

Placement selection is static and dispatch-free: a per-slot `SeqBacking` fact
drives specialized codegen. `str` reuses the `[u8]` representation and runtime
(one C type, one set of helpers), so there is no string-specific allocator.

## 3. Benchmark results (reproducible; `bench/`)

Allocator calls and bytes, dev machine (Gentoo, gcc 16.2, `-O2`), via
`bench/alloc_compare.sh` (a `malloc`/`realloc`/`free` counting shim under
`--wrap`). Full detail and method in `bench/README.md`.

| Workload | heap calls / bytes | data-stack calls / bytes | Winner |
|---|---|---|---|
| Single accumulator, 10 000 pushes | 14 / 131 056 | 12 / 86 112 | data-stack (in-place growth) |
| Two sequences, 1 000 interleaved pushes | 20 / 16 352 | 12 / **16 480** | mixed: data-stack fewer calls, **heap fewer bytes** |
| Loop temporary, 2 000 iterations | 4 000 / 32 000 | **4 / 4 128** | data-stack (per-iteration reclamation) |

**Interpretation.** Data-stack consistently cuts allocator-call count
(block-granularity + reclamation vs per-object). It cuts bytes when one sequence
dominates or temporaries are reclaimed, but uses *more* bytes when several
sequences grow interleaved (abandoned storage). There is **no universal
winner** — which is the premise of M4's planner.

Not yet measured (M4/M3.6-follow-up): wall-clock time, peak RSS, bytes copied
during growth, retained-vs-live bytes. Call counts and requested bytes are the
current, honest signals.

## 4. Remaining limitations (by design / deferred)

1. **Relocated loop temporaries**: a temporary that *relocates* mid-iteration
   leaves abandoned intermediate buffers until frame teardown; only the final
   buffer reclaims at the drop point. Fixed/in-place temporaries reclaim fully.
   Fix: a scope-entry watermark checkpoint (ADR 0016, deferred).
2. **Conditional ownership rejected** (E0505) rather than using a runtime drop
   flag. Deliberate M3 scope; revisit with verified minimal runtime state.
3. **Recoverable `bytes`→`str`** needs `Result`/`Option` (M5); today `to_str`
   traps and `is_utf8` is the non-trapping check.
4. **String literals allocate** (heap copy) each evaluation; a borrowed static
   literal needs a static-origin reference-model extension (deferred).
5. **No slice views** (`b[i..j]`): need a fat-pointer reference extension;
   specified, not built.
6. **One frame per function**; no per-lexical-scope physical frames (checkpoints
   suffice for now). Async/task frames are M7.
7. **No code-point/grapheme iteration, no Unicode normalization, no explicit
   numeric conversions, no C-string interop** — all named in ADR 0015, none
   implemented.
8. **Data-stack eligibility is conservative**: escaping, `&mut`-borrowed, or
   foreign-buffer sequences fall back to heap (sound, sometimes pessimistic).

## 5. Outstanding proof obligations

Tests and sanitizers are evidence, not proof. Open obligations:

- **Data-stack reclamation soundness** rests on: (a) drops occur only for owned
  values (dropck), (b) a view never outlives its carrier slot (ADR 0007), (c)
  the top-of-stack reset never moves an unrelated live buffer. These are
  argued in ADR 0016 and exercised by sanitizers; they are **not** machine-
  checked.
- **Deref-skip + provenance** (ADR 0008) still assume the M2 restrictions
  (no reborrow, no refs-to-refs, no reference-bearing aggregates); `&bytes`/
  `&str` views stay within those.
- **UTF-8 validator** matches `std::str::from_utf8` on the tested adversarial
  classes; it has not been differentially fuzzed against a reference across all
  inputs.
- **Move = representation-preserving** for `bytes`↔`str` relies on identical
  layout; enforced by `same_repr` in the verifier, not proven at the type level.
- A **reference interpreter vs. backend** differential exists but is not yet a
  property-based/fuzzed oracle across random programs.

## 6. AI-first status

- **Reference** (`docs/ai/language-reference.md`): covers the implemented subset
  incl. `u8`/`bytes`/`str`, literals, views, placement-independence; future
  features clearly marked not-implemented.
- **Machine-readable facts** (`docs/ai/features.json`): types, builtins with
  signatures, semantics, memory/placement; `cave analyze --json` (schema v3)
  reports per-sequence backing + heap-fallback reason.
- **Diagnostics**: stable codes, `cave explain [--json|--list]`.
- **Verified examples** (`docs/ai/examples/`): `sum`, `fib`, `aggregates`,
  `references`, `sequences`, `bytes`, `strings`, `greeting` — all compiled and
  run in CI.
- **Eval corpus** (`docs/ai/eval/tasks.json`): generate/repair/reject/concept
  tasks incl. sequences, ownership/use-after-move, bytes, UTF-8 validation,
  string literals, placement-independence. **Not yet executed against models** —
  the harness and task set exist; multi-model runs are pending (no fabricated
  results).

## 7. Proposed M4 plan (adaptive allocation)

M4 introduces **adaptive placement selection and inference** on top of M3's two
working strategies. Proposed order:

1. **M4.0 — placement-decision framework.** Turn the experimental
   `--experimental-placement` switch into a real per-allocation decision the
   compiler makes, keeping the static/dispatch-free property. Preserve the
   "heap is always a valid fallback" invariant.
2. **M4.1 — cost model & inference.** Use escape/lifetime facts plus the
   benchmark signals (call count, bytes, reclamation potential) to choose
   per-site; default to data-stack where provably non-escaping and
   low-abandonment, heap otherwise. Expose the decision + rationale in
   `cave analyze`.
3. **M4.2 — explicit regions.** A reviewed surface/annotation for programmer-
   controlled regions where inference is insufficient (only if justified; prefer
   inference). 
4. **M4.3 — object pools with checked generational handles** (ADR 0004
   candidate), kept distinct from lexical references.
5. **M4.4 — scope-entry reclamation watermark** (closes M3 limitation #1) and
   richer memory reporting (reserved vs live, abandonment).
6. **M4.5 — measured validation**: extend `bench/` with time/RSS and a
   workload suite; the planner must not regress the M3 wins and must pick the
   better strategy on the interleaved-growth case.

Cross-cutting (continue from M3): run the AI eval corpus against multiple
models; add property/fuzz differential testing; begin a Lean/Coq sketch of the
reclamation-soundness argument once the model stabilizes.

Prerequisite checks before M4: none blocking. M4 builds only on adopted M3
semantics and must not weaken any ADR 0004/0007/0008/0011 guarantee.
