# ADR 0143 — `std::bytes_cmp`: byte-order comparison

**Status:** Adopted (2026-12-08).

## Context

Several evaluations sorted or deduplicated text: word frequency, the
inverted index, and address normalization (`docs/ai/evaluations.md`).
std had `bytes_eq` but no ordering, so each agent wrote its own
comparison loop. The reference's only sorting recipe compares an integer
field.

## Decision

```cave
pub fn bytes_cmp(a: &bytes, b: &bytes) -> i32
```

- Written in Cave in `std/std.cave`.
- **Returns** `-1`, `0` or `1`.
- **Compares** bytes as unsigned `u8`, at the first difference; a proper
  prefix sorts first.
- **Order:** the C-locale (`memcmp`-then-length) order, not a Unicode
  collation.

A new reference section, "Sorting byte strings", sorts a `[bytes]` with
the pop/push insertion sort from ADR 0128 and skips adjacent duplicates.
The test suite runs it.

## Alternatives

- **A `bool` "less than" (`bytes_lt`):** a three-way result also answers
  equality and descending order with one call, as C's `memcmp` and
  Rust's `cmp` do.
- **A generic sort in std:** that needs generic functions over `&mut`
  sequences, and a generic function cannot take `&mut` (ADR 0137). It is
  deferred.
- **`str` comparison:** `str` reaches its bytes through `to_bytes`. A
  `str_cmp` can follow if evaluations show a need.

## Consequences

- A new public `std` item. No program changes meaning.
- Tests:
  - `bytes_cmp_orders_unsigned_prefix_first` (empty, prefix, equal, and
    byte 200 > `b`);
  - `reference_sorting_bytes_example_runs`.
