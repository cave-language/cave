# ADR 0037 — Read-only byte slices

Status: adopted. Builds on ADR 0007 (references), ADR 0013/0015 (sequences and
`bytes`), and ADR 0025 (FFI borrowed buffers). Scope: **read-only** `u8` slices
only. Mutable slices and string (`str`) slicing are deferred.

## Context

`bytes` (`[u8]`) is an owning buffer; a whole-buffer borrow `&bytes` lowers to a
`(const uint8_t *, size_t)` pair at the FFI boundary (ADR 0025). There was no way
to name a **sub-range** of a buffer as a borrowed view, so code that must advance
through a buffer copied the remainder. `fs::write_all` is the motivating case: a
short `write` returns fewer bytes than offered, and the wrapper rebuilt a fresh
owning buffer of the unwritten tail on every pass (O(n²) copying) because it could
not pass `buf[start..]` by reference.

## Decision

Add a first-class **read-only byte slice**: a borrowed `(ptr, len)` view over a
contiguous `u8` range of a `bytes`/`[u8]` buffer.

### Type

`Ty::ByteSlice` — a non-owning, copyable view (like a shared reference). It needs
no drop, owns no storage, and is kept out of aggregates and sequences (as
references are). Its written and `Display` form is **`&[u8]`** — a shared `&[u8]`
parameter/binding is a read-only slice, **distinct from the whole-buffer
reference `&bytes`** (a header pointer). `&mut [u8]` stays the whole-buffer
mutable reference (mutable slices are deferred). The same escape rules as a
reference apply — a slice may not be returned (`E0412`) or placed in an aggregate
— so a slice parameter's borrow is **call-scoped**: the owner is usable again
once the call returns.

### Expression

`base[start:end]` is a half-open range `[start, end)` where `base` is `bytes`,
`[u8]`, or `&bytes` (auto-dereferenced), and `start`/`end` are integers. It yields
a `ByteSlice`.

- **Checked.** At runtime the compiler enforces `0 <= start <= end <= len(base)`;
  any violation traps (the same trap as an out-of-bounds index), identically in
  the interpreter and the native backend. `start == end` is a valid **empty**
  slice (length 0). The empty slice's pointer is still within the buffer.
- **Borrow.** Forming `base[a:b]` takes a **shared loan** on `base` for the
  slice's lifetime (lexical, ADR 0007), so while the slice is live the owner
  cannot be mutated (`push`/`[i]=`/assign → `E0402`) or moved (`E0501`), and no
  `&mut` of it may be formed (`E0401`). Reads of the owner remain allowed.

### Operations

- `len(s) -> i32` — the slice length.
- `s[i] -> u8` — a checked read (`i < len(s)`, else trap).
- A `ByteSlice` may be passed where an `extern "C"` function expects a **read
  `&bytes`** buffer (ADR 0025): both expand to the same `(ptr, len)` ABI, so no
  copy and no new marshalling. It may **not** be passed to `&str` — a slice
  carries no UTF-8 guarantee and may split a multibyte character, so a foreign
  `&str` parameter requires a real `&str`/`str` — nor to `&mut bytes`
  (read-only), nor to an ordinary (non-foreign) Cave `&bytes` parameter.

### Lowering and representation

Three IR instructions: `SliceNew { dst, seq, start, end }` (bounds-check + build
the view, and — for the borrow checker — a shared loan on `seq`), `SliceLen { dst,
slice }`, and `SliceGet { dst, slice, index }` (checked element read). The borrow
checker models `SliceNew` exactly like a shared `Borrow` of `seq`; `SliceLen`/
`SliceGet` read the slice value and are the sanctioned use of that loan, so they
are not re-checked (the dereference-skip, ADR 0007). The native representation is

```c
typedef struct { const uint8_t *ptr; size_t len; } cave_slice_u8;
```

`SliceNew` computes `ptr = base.data + start` and `len = end - start` after the
checks; an FFI read-buffer argument passes `(s.ptr, s.len)`. The interpreter holds
a slice as `(buffer handle, start, len)` and bounds-checks identically.

## Consequences

`fs::write_all` advances a slice through the original buffer (`write(fd,
buf[start:total])`) with no per-pass copy. The acceptance test uses a native
fixture whose `write` accepts only a few bytes per call and confirms the complete
output arrives in order; a second fixture that accepts one chunk then returns an
error confirms `write_all` reports failure and makes no further write call. Quarry
matches a manifest `dep` key directly from a slice (`slice_eq_bytes(mtext[pos:c],
…)`) instead of copying the key range into a fresh buffer.

## Alternatives considered

- **Reuse `&bytes` as the slice type** (make it a fat pointer). Rejected: `&bytes`
  is a borrow of a buffer *place* and pairs with `&mut bytes` (which must stay a
  header pointer so it can grow); diverging their representations is worse than a
  distinct view type.
- **A `slice(buf, a, b)` builtin** instead of `[a:b]`. The range expression is the
  conventional, mechanically obvious spelling and leaves `[a:b]` available for
  mutable/string slices later.

## Deferred

Mutable byte slices (`&mut` views), `str` slices (which must preserve the UTF-8
invariant), slices of non-`u8` sequences, and slice-of-slice. The range syntax,
the `&[u8]` type, and the `ByteSlice` representation are the stable base those
build on.
