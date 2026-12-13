# ADR 0014 — Data-stack backing for owning sequences (M3)

- Status: Accepted
- Date: 2026-11-24
- Builds on: ADR 0004 (five-axis memory), ADR 0012 (placement-agnostic
  sequences), ADR 0013 (`[T]` specification), ADR 0011 (ownership/drop).

## Context

`[T]` (ADR 0013) is heap-backed today: one `malloc`/`realloc`/`free` per
sequence, per growth, and per destruction. ADR 0012 requires the *same*
source-level semantics under an alternative backing. This ADR defines the first
alternative — a **data stack** (region/arena) — as a genuine collective
allocator, not a wrapper over per-object `malloc`.

This records the foundational decision the implementation depends on: **how
independently growing sequences that share a frame interact, and what preserves
address stability** (the problem flagged in the M3 directive). It must be fixed
before code.

## Decision

### 1. Placement-independent semantics (axis separation)

The backing strategy is **axis 4 (allocation)** of ADR 0004. It consumes the
ownership, reference, location, and reclamation facts; it never changes them.
A sequence has identical ownership classification, move semantics, definite
initialization, length/capacity/bounds/mutation rules, `may_invalidate`
effects, destruction obligations, and observable behavior under either backing.
There is **one** `[T]` type and one set of operations (`seq_new`/`push`/`len`/
indexing). Placement never repairs an invalid program.

### 2. Frame model (this milestone: one frame per function)

A **logical allocation frame** is introduced by a function activation. Every
data-stack sequence created in a function lives in that function's frame; the
frame is reclaimed at every function exit. Recursion works because each
activation has its own frame (a local value in the generated code). Per-lexical-
scope nested frames are deliberately deferred to **M3.4**; one frame per
function is the conservative, sufficient MVP.

A frame owns one or more **backing blocks** obtained from the conventional
allocator. *Acquiring a backing block is distinct from allocating a sequence
buffer*: many sequence buffers and growth steps are served from one block by
bump allocation, and the whole frame is freed in one pass (one `free` per
block). We therefore do **not** claim "zero heap allocation"; we claim **far
fewer allocator calls** (block granularity, not object granularity), which the
comparison harness measures.

### 3. Growth and address stability (the core rule)

A sequence buffer is a bump allocation inside a backing block. On `push` past
capacity:

1. **In-place top-growth.** If the buffer is the frame's most-recent allocation
   (its end equals the block's bump cursor) and the block has room, the cursor
   is advanced in place — **no copy, no move**. This is the common accumulator
   case.
2. **Relocate-and-abandon.** Otherwise the sequence is copied to a fresh,
   larger bump allocation at the frame top; its old storage is **abandoned**
   (retained until frame reclamation). Only the *growing* sequence's own buffer
   moves.

We **never** `realloc`/move the backing of an *unrelated* sequence. Therefore a
live reference into any sequence other than the one being grown remains valid
across the growth. The growing sequence's own references are already forbidden
across the growth by `may_invalidate` + the exclusive-access requirement of
`push` (ADR 0013), so moving its buffer is sound.

This resolves each enumerated case:

| Event | Behavior |
|---|---|
| Most-recent sequence grows | in-place top-growth (no copy) if block room, else relocate |
| Earlier sequence grows after later allocations | relocate-and-abandon to frame top; later sequences untouched |
| Backing block full | acquire a new, larger block; existing blocks retained (their live buffers stay put) |
| Sequence relocated | only its own buffer moves; its own loans already dead (`may_invalidate`) |
| Frame gets more backing | new block linked; no existing buffer moves |
| Sequence destroyed before frame end | logical drop runs (element destructors); storage reclaimed at frame teardown, not immediately |
| Multiple independent growths | each grows at the frame top independently; unrelated buffers never move |
| Growing sequence has a live borrow | rejected by `may_invalidate` (E0402), as for heap |
| Unrelated sequence in same block has a live borrow | **preserved** — unrelated buffers are never moved |

**Abandoned storage** (old buffers after a relocate) is retained until frame
reclamation. For geometric (doubling) growth of a single sequence the abandoned
total is ≈ the final buffer size (≈2× overhead for that sequence); the harness
measures reserved-vs-live bytes. The representation stays **contiguous** — no
segmented sequences (that would change the promised layout).

### 4. Compile-time placement selection (no runtime dispatch)

Placement is chosen **statically, per sequence allocation site**. There is **no
runtime allocator dispatch, no vtable, no universal allocator pointer, no
per-object strategy tag, no reference counting, and no runtime reference
tracking**. Where a sequence is data-stack-backed, the compiler emits
specialized frame operations; where heap-backed, it emits the heap operations.

M3 selects placement through an **experimental compiler option**
(`--experimental-placement=data-stack|heap`, default `heap`), not through any
new source syntax. The full adaptive planner/inference is **M4**. The option
requests data-stack placement for every *eligible* sequence and leaves the rest
on heap.

### 5. Eligibility (restricted, conservative subset)

A sequence allocation is data-stack-eligible iff, intraprocedurally and
conservatively, it **does not escape its frame**:

- its value is never moved into a `return` (ADR 0013 lowers `return s` to a
  move), and never passed **by value** to another function;
- it is only grown/created/destroyed through a **direct local slot** of the
  defining function (never `push`ed through a reference/deref, whose backing
  and frame would be unknown);
- moves to other **local** bindings in the same function are fine — such slots
  join the same placement component and share the backing.

Ineligible sequences are **not errors**: they fall back to heap (still valid per
ADR 0012). The length/index operations (`len`, `s[i]`) read only the sequence
header (`data`/`len`/`cap`) and the buffer, so they are backing-independent and
work uniformly (including through `&[T]`); only `seq_new`/`push`/`drop` are
backing-sensitive and are restricted to statically-known sites.

### 6. Logical destruction vs physical reclamation

`Drop` (semantic) and frame reclamation (physical) are separate. A data-stack
sequence's `Drop` runs element destructors (none yet — elements are copyable)
and does **not** free its buffer; the frame reclaims all buffers at teardown.
Moves transfer the destruction obligation (a moved-from slot is not dropped).
Because the eligible subset is non-escaping, a sequence's owner and its frame
share a lifetime, so frame teardown never destroys a value whose ownership left
the frame. Resource-bearing elements (destructors that must run before
reclamation) are a documented future extension; the architecture already runs
per-value `Drop` before teardown, which is where element destruction will hook.

### 7. No-hidden-metadata, clarified

Conditional-ownership is still rejected (E0505) for M3 rather than adding a
runtime drop flag. This is a *scope* choice, not a permanent guarantee: the
long-term rule is to eliminate metadata where statically possible and use
*minimal, observable* runtime state where semantically necessary (future
conditional init, async cancellation, error propagation, resource ownership).
The sound extension path is documented; generalized drop flags are not
implemented now.

### 8. Verification responsibilities stay separate

The ownership and borrow checkers remain backend-address-independent. A new,
distinct obligation is added: given a borrow the borrow checker already proved
semantically valid, the **placement** must preserve the address stability that
loan relies on. The data-stack rule in §3 discharges this by never moving
unrelated buffers; the placement pass refuses data-stack for any sequence whose
growth could move a buffer that an unrelated live reference depends on (in the
MVP, by construction: unrelated buffers never move, and the grower's own loans
are dead). `may_invalidate` and the reference-provenance restrictions (ADR 0008)
are preserved unchanged.

## Consequences

- A genuinely different allocator: block-granularity acquisition, O(1) amortized
  bump allocation, in-place top-growth, collective reclamation.
- A conservative, verifiable subset usable now (local scratch/accumulator
  sequences — the parsing/buffer workloads in the M3 directive §13), with a
  clear path to nested frames (M3.4) and resource-bearing elements.
- Memory overhead from abandoned storage, measured not asserted.
- The interpreter stays placement-agnostic and is the differential oracle: a
  program must print identically under both backings.

## Alternatives rejected

- **`realloc` on shared frame storage**: could move unrelated buffers and
  invalidate their live references — forbidden by the directive.
- **Segmented sequences**: would break the contiguous-layout promise.
- **Runtime allocator dispatch / per-object allocator pointer**: violates the
  no-hidden-indirection constraint; placement is statically known.
- **New source syntax for placement**: premature; an experimental option serves
  M3 verification/benchmarking without committing public semantics.
