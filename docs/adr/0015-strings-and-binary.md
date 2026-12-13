# ADR 0015 — Strings and binary data (`u8`, `bytes`, `str`)

- Status: Accepted (spec); implemented incrementally in M3.3
- Date: 2026-11-24
- Builds on: ADR 0004 (five-axis memory), ADR 0012/0013 (owning sequences),
  ADR 0014 (data-stack backing), ADR 0007/0008 (reference model/provenance).

## Context

M3.3 introduces text and binary data. Email/networking and future AI workloads
need to receive, store, inspect and transmit **arbitrary bytes without UTF-8
validation**, and separately to handle **validated UTF-8 text**. The design must
reuse the owning-sequence machinery (ADR 0012–0014), stay placement-agnostic,
and preserve all ownership/relocation/destruction guarantees.

## Decision

### Canonical model — four representations

| Representation | Type | Meaning |
|---|---|---|
| owning raw bytes | `bytes` | an owning, growable buffer of `u8`; **no** encoding invariant |
| owning text | `str` | an owning buffer with an enforced **UTF-8** invariant |
| borrowed byte view | `&bytes` / `&mut bytes` | a reference to a whole byte buffer |
| borrowed text view | `&str` | a reference to a whole string |

Sub-range *slice* views (`b[i..j]`) are a fat-pointer capability that needs a
reference-model extension; they are **specified here but deferred** (see
"Deferred"). Whole-buffer views reuse the existing `&T` reference model
unchanged.

### `u8` scalar

A new unsigned 8-bit integer type. Literals `0..=255`; **wrapping** arithmetic
modulo 2^8 (ADR 0002 discipline); comparisons and equality; **no implicit
conversion** to/from `i32`/`i64` (explicit conversions are a later, separate
feature). `print(u8)` prints the unsigned integer value. `u8` is copyable, so it
is a valid sequence element.

### `bytes` is `[u8]` (an alias, not a new abstraction)

`bytes` is a spelling of `[u8]` — the exact same type, reusing the sequence
allocation/growth/drop/placement machinery with **zero duplication** (answers
the directive's §2 question). `seq_new`/`push`/`len`/indexing all apply. It is
placement-agnostic (heap or data-stack) for free. Raw bytes carry **no** UTF-8
obligation: network data is received and inspected as `bytes` without
validation.

### `str` — owning, UTF-8-validated, same storage shape

`str` has the **same physical representation** as `[u8]` (pointer/len/cap) so it
reuses sequence allocation and is placement-agnostic, but it is a **distinct
type** carrying the invariant *"the bytes are valid UTF-8."* The invariant is
established once, at construction, and not re-checked by operations that cannot
break it (§6). `str` is move-only and needs-drop like any owning buffer.

Construction paths (the only ways to obtain a `str`):
- **string literals** `"..."` — valid UTF-8 by construction (the lexer decodes
  the source and rejects invalid escapes);
- **validated conversion** from `bytes` — a checked operation that either yields
  a `str` or reports invalid UTF-8; it **never silently replaces** invalid bytes
  (§3). Lossy decoding, if ever added, must be a distinct, explicitly-named
  operation.

`bytes_of(str)` exposes the underlying bytes (borrow or move) without
validation, since valid UTF-8 is valid bytes.

### Indexing and Unicode semantics

- **Byte length** is O(1) (`len` returns the byte count).
- Indexing `s[i]` into `bytes`/`str` is **byte-indexed** and O(1). For `str`,
  byte indexing yields a `u8`; it does **not** pretend to return a character.
- **No hidden linear-time character indexing.** Code-point and grapheme
  iteration, when added, will be explicit, obviously-not-O(1) operations.
- **Slicing** (deferred) must land on UTF-8 boundaries for `str` and trap/err on
  an interior boundary; it preserves validity. Byte slicing of `bytes` is
  unrestricted.
- No implicit Unicode normalization. Embedded NUL bytes are ordinary data; Cave
  strings are **not** NUL-terminated. C-string interop is a later, explicit FFI
  facility.

### Conversions are explicit and named

Borrow, copy, move, UTF-8 validation, allocation, and (future) lossy decoding
are **distinct, visible** operations — no implicit coercion among `u8`/`bytes`/
`str`/`i32`. A human or LLM can tell from the operation whether it borrows,
copies, moves, allocates, or validates. Where ownership permits, bytes→str
validated transfer should be **zero-copy** (validate in place, reinterpret the
owning buffer) rather than copying.

### Performance and placement

No hidden allocations, deep copies, reference counting, or runtime metadata.
Already-validated UTF-8 is never re-validated. Both owning types use the
existing sequence allocators (heap/data-stack); there is **no** string-specific
allocator. `cave analyze` reports their backing like any sequence.

## Staged implementation plan

1. **M3.3a (this slice)** — `u8` scalar and `bytes = [u8]` raw byte buffers,
   reusing the sequence machinery end to end. No `str`, no literals yet.
2. **M3.3b** — byte/string literals (`"..."`), lexer decoding and escapes.
3. **M3.3c** — `str` owning type with the UTF-8 invariant; validated
   `bytes`→`str` conversion (rejecting invalid/overlong/surrogate/truncated
   input) and `str`→`bytes`.
4. **M3.3d** — whole-buffer `&bytes`/`&str` views (reuse `&T`); specify and
   verify a reference-model extension for sub-range slice views before exposing
   them.

## Deferred (with a path, not a promise)

Sub-range slice views (fat pointers), code-point/grapheme iteration, Unicode
normalization, lossy decoding, C-string interop, and explicit numeric
conversions. Each is named here so the model is complete, but none is
implemented until specified and verified.

## Alternatives rejected

- **`bytes` as a distinct abstraction over `[u8]`**: would duplicate allocation
  logic for a name; rejected in favor of an alias.
- **`str` as validated `[u8]` with no distinct type**: loses the type-level
  invariant that lets operations skip re-validation; rejected.
- **Returning a "character" from `s[i]`**: implies hidden decoding and
  non-constant indexing; rejected — indexing is byte-indexed and O(1).
- **Silent replacement of invalid UTF-8 (U+FFFD)**: hides corruption; rejected —
  validation fails loudly, lossy decoding is opt-in only.
