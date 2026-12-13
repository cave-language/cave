# ADR 0035 — Local enum round-trip data-stack eligibility

Status: adopted. Extends ADR 0014's sequence-placement eligibility (axis 4 of
ADR 0004) and builds on ADR 0022's owning enum payloads. Does **not** change the
cost model (ADR 0014 §M4.1) or the stable default (heap).

## Context

ADR 0014 makes a sequence data-stack eligible only if it provably does not
escape its enclosing frame: the analysis is intraprocedural and treats the
`Move` of a sequence slot as an escape unless the move's result is stored back
into another *local sequence slot*. Moving a sequence into an enum payload
(`Option::Some(seq)`, lowered to a `Move` of the sequence feeding a `MakeEnum`)
therefore marks the sequence `escapes-frame`, and the value a `match` reads back
out (an `EnumField`) is classed `foreign-buffer`. Both fall back to heap.

The `bench/cases/wrap_*` measurement (STATUS "M4 wrapper-eligibility finding")
showed this costs the **entire** data-stack win for an otherwise-eligible bounded
loop temporary — ~1.7× wall time and a million-fold increase in allocator calls
(4,000,000 vs 4) — even though, in the common case, the enum is built, matched,
and the payload extracted and dropped all **within the same frame**: nothing
actually escapes.

The ownership flow is already present in the IR. ADR 0022's drop elaboration
follows the exact `Move` → `MakeEnum` → `EnumField` chain to drop the active
payload exactly once; placement simply did not consume it.

A sequence that is **moved across a function boundary** (`identity<[i32]>`, a
`Call` argument) is a *genuine* cross-frame move; an intraprocedural analysis
cannot prove the callee keeps the buffer in the caller's frame. That case stays
on the heap and is out of scope here (it needs interprocedural escape summaries).

## Decision

Recognize a **local enum round-trip** and make the sequence that passes through
it data-stack eligible: a sequence is **moved into a locally-constructed enum**,
the enum **stays in the frame and is consumed by a `match`** (never dropped), and
the active payload is **moved back out into a local sequence slot** which is then
used and dropped in-frame.

Concretely, in `plan_fn` (`crates/cave-ir/src/placement.rs`), after the existing
fact collection, a conservative recognizer tracks the buffer from the origin
sequence slot `t`, through one or more **carrier** enum values/slots, to the
extracted sequence slot `u`, and — only when the whole round-trip is recognized
and no carrier escapes — it **joins `t` and `u` into one placement component**
and suppresses the `MakeEnum`-induced escape of `t` and the `foreign-buffer`
classification of `u`. The joined component is then subject to the unchanged
cost model (data-stack only for a reclaimed loop temporary; heap otherwise).

### Why a single shared backing is mandatory

A move is a **header copy**: `MakeEnum` copies the sequence's `{data,len,cap}`
header into the enum's union, and `EnumField` copies it back out — the backing
buffer is never copied or freed, so `t` and `u` **alias the same physical
buffer**. They must therefore receive the *same* backing. The recognizer never
relaxes `t`'s escape without also unioning `u` (and vice versa); on any
unrecognized shape **both** stay on the heap, exactly as before. There is no path
that makes one data-stack and the other heap.

### Carrier non-escape obligations (any failure ⇒ heap fallback)

The buffer must be provably confined to the frame until its single reclaiming
drop. A recognized round-trip requires, for every carrier (the enum value a
tracked sequence is moved into, and every enum slot/value it flows through by
whole-value `Move`/`Store`):

- the carrier is **never returned** and **never passed to a call** (would carry
  the frame buffer out);
- the carrier is **never `&mut`-borrowed** (could be mutated to escape);
- the carrier is **never nested** — not used as a field of another `MakeEnum`
  and not stored through an aggregate projection (the analysis does not track
  buffers through nested wrappers);
- the carrier enum slot is **never dropped** — it must be consumed by a `match`
  on every path. This is a backend-safety obligation: the generated per-enum
  destructor `cave_drop_<enum>` frees an owning sequence payload as a **heap**
  buffer, so dropping a carrier that holds a data-stack buffer would `free()` a
  frame-arena pointer. Consumption by `match` means the destructor is never
  reached for a tracked carrier;
- the round-trip must be **unambiguous**: a carrier enum slot assigned from any
  non-carrier value, or an extraction target assigned from any non-extraction
  value, poisons the component (an ambiguous control-flow join falls back to
  heap).

If any obligation fails, the component falls back to heap — i.e. the pre-ADR
behavior (`t` = `escapes-frame`, `u` = `foreign-buffer`). The recognizer is a
pure *relaxation*: it only ever moves a fully-proven round-trip off the heap.

### Scope kept deliberately narrow

`identity<T>` and any other value passed by ownership into a call stay on the
heap (`escapes-frame`): a separate interprocedural analysis is required and is
deferred until a workload justifies it. The recognizer keys on the exact shape
Cave's `match` lowering produces (ADR 0022); any future lowering change that
alters that shape simply causes a (safe) heap fallback until the recognizer is
updated, never an unsound placement.

## Alternatives considered

- **Leave wrappers on the heap (status quo).** Rejected: the measured penalty is
  large and the common `Option`/`Result` round-trip is provably frame-local.
- **A general value-flow escape analysis over all aggregates.** Rejected for now:
  larger surface, more ways to be subtly unsound, and no measured need beyond the
  enum round-trip. The narrow recognizer captures the measured win with a small,
  auditable soundness argument.
- **Make the per-enum destructor backing-aware** (so a dropped carrier reclaims a
  data-stack payload correctly). Rejected as unnecessary: requiring consumption
  by `match` avoids the drop path entirely, and a dropped-but-unmatched owning
  enum is not a case the measured workload needs. Left as a documented future
  option if a workload wants data-stack payloads in dropped enums.
- **Interprocedural escape summaries** to recover `identity<T>`. Deferred: no
  measured need yet; filed as the natural follow-up.

## Consequences

- An otherwise-eligible bounded loop temporary keeps its data-stack placement
  when wrapped in a locally-matched `Option`/`Result`, recovering the measured
  win. Long-lived or non-loop round-trips remain on the heap via the unchanged
  cost model.
- Placement stays **observationally transparent** (ADR 0012): output and exit
  status are identical under heap and data-stack. Pinned by interpreter/native
  parity tests under both placements and the sanitizer sweep.
- Eligibility remains a conservative relaxation: unrecognized or escaping
  round-trips are heap, so no program that compiled before changes behavior
  except by using less memory / fewer allocator calls where proven safe.
- No new diagnostic: ineligibility is not an error (ADR 0014). No IR or backend
  change — the recognizer only reclassifies existing placement facts.

## Verification

- Positive: the `Option<[i32]>` round-trip in a loop body becomes eligible and
  the cost model selects data-stack; `cave analyze` reports it.
- Negative (stay heap): a returned enum, an enum passed to a call, an enum
  `&mut`-borrowed, a nested enum (`Option<Option<[i32]>>` / enum-in-struct), a
  dropped-but-unmatched carrier, and an ambiguous join.
- Parity: interpreter and native agree, under both `heap` and `data-stack`, for
  every positive and negative case; ASan/UBSan/LeakSanitizer clean under both.
- Benchmark: the `wrap_option` workload measured on both backings (time, peak
  RSS, allocator calls); adaptive selection enabled for this case only because
  the data-stack benefit repeats.
