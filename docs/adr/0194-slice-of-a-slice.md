# ADR 0194 — A byte slice can be sliced

**Status:** Adopted (2026-12-11), for owner review. This is a language
change made on the night of 2026-12-10/11 at the owner's request. It is
one revertible commit, and it accepts only programs that were E0300 errors.

## Context

ADR 0037 lets `buf[a:b]` form a read-only slice of a `bytes`/`[u8]`
buffer. A slice itself could not be sliced: `s[1:3]` with `s: &[u8]` was
E0300 "cannot slice `&[u8]`". ADR 0037 did not defer this; it was simply
never added.

Since ADR 0191, helpers take `&[u8]`, so a parser helper is given a slice.
It then cannot pass part of it on (`line[k:]`) without copying.
`fs::write_all` cannot take a slice either, because its loop writes
`buf[start:total]`.

## Decision

- If the place `s` has type `&[u8]` (a slice parameter or a slice
  binding), `s[i:j]` is a slice of type `&[u8]`. The open forms `s[i:]`
  and `s[:j]` (ADR 0188) work as for a buffer.
- The check is `0 <= i <= j <= len(s)`, and it traps otherwise, as
  ADR 0037 does.
- A new IR instruction, `SliceSub { dst, src, start, end }`, takes a
  slice *value*. In C it is `(cave_slice_u8){ src.ptr + i, j - i }` after
  `cave_slice_check`. The interpreter copies the sub-range, and the
  verifier checks the types.
- **Borrows:** `SliceSub` creates no loan. Its result carries the loans of
  `src`, through the borrow checker's value taint (ADR 0187), so:
  - growing the buffer while a sub-slice is live is E0402;
  - letting it outlive the buffer through a generic is E0414.
  A slice parameter's loans are the caller's; the call-scoped rules are
  unchanged.
- A slice *expression* is still not a place: `b[0:4][1:2]` stays E0315.
  Bind it first.

## Alternatives

- **Keep E0300 and tell users to pass `(buf, start, end)`.** Every helper
  then has to carry three parameters, and std cannot take slices fully.
- **Allow `b[0:4][1:2]` directly.** This is possible, but it would add a
  second place-less slicing path. Binding first matches how `len(f())`
  is handled.

## Consequences

- Helpers can take and narrow slices; `fs::write_all` can take one (a
  separate commit).
- No program that was valid changes meaning.

## Tests

`a_slice_can_be_sliced` covers:
- `s[k:]`, `a[:1]` and `b[0:0]`, with interpreter, C and ASan/UBSan
  agreeing;
- an out-of-range sub-slice, which traps;
- E0402 for growing the buffer while a sub-slice is live;
- E0414 for a sub-slice stored through a generic `&mut T` past its
  buffer.
