# ADR 0176 — `swap` for sequence elements, and `std` sorts

**Status:** Adopted (2026-12-10), for owner review. Part of the owner's
request on the night of 2026-12-10 to bridge the gap to the beta. It
answers the owner question ADR 0128 recorded ("no swap or indexed removal
is added: that is a language change for the owner"). One commit,
revertible alone.

## Context

An owning element cannot be read out of a sequence by value (`E0315`), and
there was no other way to move one to a different position, so sorting
owning records meant draining a sequence with `pop` into another one
(ADR 0128). Models found this route slowly (A2 sort evaluation) or wrote
quadratic code; journey 5 (2026-12-10) listed sorting as a gap. `std` had
no sort at all, since a library sort cannot be written without a swap.

## Decision

### `swap(s, i, j)`

- A builtin, like `push` and `pop`. `s` is a mutable owning sequence
  (`[T]` or `bytes`, through `var` or `&mut [T]`); `i` and `j` are
  integers of any integer type.
- Both indices are bounds-checked **before** anything moves; either out of
  range stops the program (exit 134), as indexing does.
- The elements are exchanged in place. Ownership stays with the sequence:
  nothing is moved out, copied deeply or dropped, so there is no window in
  which an element is uninitialized. `swap(s, i, i)` does nothing.
- For the borrow checker it is a write to `s`, like `push`, `pop` and
  `s[i] = v`: no reference into `s` may be live across it (`E0402`). It
  never relocates the backing, so it emits no `MayInvalidate`.
- `str` is rejected (`E0300`): exchanging bytes could break UTF-8.
- Like `pop`, the name is not reserved: a program that defines its own
  `fn swap` calls it, so no accepted program changes meaning.

IR: a new instruction `SeqSwap { seq, a, b }`, checked by the verifier
(integer indices, a sequence place), treated as a use of `seq` by the
initialization checker and as a write by the borrow checker. The C backend
bounds-checks both indices, then exchanges the element values through a
temporary (a shallow copy each way, which for an owning element moves its
handle). The interpreter traps on either bad index and uses `Vec::swap`.

### `std` sorts

`std::sort_i32(&mut [i32])`, `std::sort_i64(&mut [i64])` and
`std::sort_bytes(&mut [bytes])` (in `bytes_cmp` order), written in Cave
with `swap`: heapsort, O(n log n) comparisons in the worst case, no
allocation, no recursion. They are not stable; equal elements of these
types are indistinguishable. Records are sorted with a user-written sort
over `swap` (the reference shows a stable insertion sort); a generic sort
needs trait bounds or function values, which do not exist yet.

## Alternatives

- **Indexed removal (`remove(s, i)`)**: also asked for in ADR 0128, but
  removal shifts every later element (O(n)) and is not needed for
  sorting. Deferred.
- **`swap(&mut a, &mut b)` on two places**: needs two exclusive borrows
  into one sequence, which the reference model rejects; the index form
  needs no new borrowing rule.
- **A builtin `sort`**: would need comparison for every type in the
  compiler. Library code belongs in Cave.

## Tests

- `swap_exchanges_sequence_elements_in_place`: copyable, owning-struct,
  `bytes`, nested-sequence and struct-field sequences; mixed index types;
  `swap(s, i, i)`; bounds traps on either index in C and the interpreter;
  borrow conflict, `str`, immutable sequence, bad index type, wrong arity,
  use after move; a user `fn swap`; ASan/UBSan with leak detection.
- `std_sorts_match_a_reference`: the three sorts against Rust's sort on
  seeded inputs of lengths 0–100, with `i64::MIN`/`MAX`, duplicates, and
  byte strings with NUL, 0xFF and shared prefixes; ASan/UBSan.
- `seq_swap_is_verified` (IR adversarial): a well-formed `SeqSwap`
  verifies; a non-integer index, a dead slot and a non-sequence place are
  rejected.
- The reference's two sorting examples now use `swap` and
  `std::sort_bytes`; their run tests, including the stability check, pass
  unchanged.
