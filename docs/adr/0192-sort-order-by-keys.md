# ADR 0192 — Stable sorts of an index order by key sequences

**Status:** Adopted (2026-12-11). This is a std-only addition: it adds
three public functions and changes no language rule.

## Context

std sorts `[i32]`, `[i64]` and `[bytes]` in place (ADR 0176), with a
heapsort that is not stable. Cave has no function values, so there is no
sort with a caller's comparison.

In beta journey 6 (2026-12-11) both models had to order a per-domain map
by count (most first), then by domain. Each wrote its own heapsort over a
sequence of structs (per their reports). Sorting records by one or more keys
is common in the reports and tools Cave targets.

## Decision

```cave
pub fn index_order(n: i32) -> [i32]
pub fn sort_order_by_i64(order: &mut [i32], keys: &[i64], descending: bool)
pub fn sort_order_by_bytes(order: &mut [i32], keys: &[bytes], descending: bool)
```

- `index_order(n)` is `0, 1, ..., n - 1`; empty when `n <= 0`.
- A sort reorders `order`, whose entries index `keys`, so that the keys
  they name ascend, or descend with `descending`. Bytes compare as
  `bytes_cmp` does.
- **Stable:** entries with equal keys keep their relative order. Sorting
  by a secondary key and then by the primary key orders by both.
- `order` may be any sequence of indices: a subset, or with repeats.
- Every index is bounds-checked before sorting, so a bad one traps even
  when no comparison would reach it (a one-element order).
- Heapsort over positions, with ties broken by position: O(n log n)
  comparisons, no recursion. It allocates two `[i32]` of `len(order)`.

The keys stay where they are. The caller keeps the data in parallel
sequences (or in a map, whose `keys` and `values` are sequences) and reads
it through the order.

## Alternatives

- **A comparison function parameter.** Needs function values, which Cave
  lacks.
- **A stable in-place sort of `[i64]`/`[bytes]` only.** Sorting keys alone
  loses the record each belongs to.
- **Sorting structs by a named field.** Needs reflection or a new language
  form.

## Consequences

- Multi-key ordering of records needs no hand-written sort.
- The reference's "not yet implemented" list now names only a custom
  comparison function as missing.

## Tests

`stable_order_sorts_by_key` covers ascending, descending, a partial order,
ties, bytes keys, an empty order, and 400 random keys checked for order and
stability. It also runs under ASan/UBSan and checks that a bad index traps.
