# ADR 0175 — `std::ByteMap`

**Status:** Adopted (2026-12-10), for owner review. Part of the owner's
request on the night of 2026-12-10 to bridge the gap to the beta. One
commit, revertible alone.

## Context

Beta journey 5 (`dsum`, 2026-12-10) asked models to total values per key.
Both passed every held-out test, but the solutions that searched a sequence
linearly were about 100 times slower than a hash table at 200,000 lines. A
lookup table is needed by most of the flagship workloads (deduplication,
log aggregation, header tables, rate limits). Cave has no generic structs
or trait bounds yet, so a generic `Map<K, V>` cannot be written.

## Decision

Add a concrete map to `std`, written in Cave:

- `pub struct ByteMap { keys: [bytes], values: [i64], slots: [i32] }`.
  Entries are stored in insertion order in `keys`/`values`; `slots` is an
  open-addressing (linear probing) index whose length is a power of two,
  kept at most three quarters full, holding `entry + 1` or 0 for empty.
- Functions: `byte_map_new`, `byte_map_len`, `byte_map_get` (returns
  `Option<i64>`), `byte_map_contains`, `byte_map_index` (entry index or -1),
  `byte_map_put` and `byte_map_add` (both return the entry index).
- Keys are borrowed: a new key is copied once; an existing key allocates
  nothing. `add` wraps like `+`.
- Values of other types are kept by the caller in their own sequence, using
  the entry index (`byte_map_index`) or the value as a position.
- The hash is 64-bit FNV-1a, computed with the operators of ADR 0173.

The struct's fields are readable (Cave fields have no visibility of their
own), which gives iteration without returning references (ADR 0007 forbids
escaping references). Writing the fields directly can break lookups, but
not memory safety: every access is bounds-checked.

## Limitations, stated in the reference

- **Not seeded.** A fixed hash lets an attacker choose colliding keys and
  make each operation linear. Programs taking keys from untrusted input
  must bound the number of keys. A seeded hash needs a randomness source in
  `std`; that is a later slice.
- No removal (it would need tombstones or backward-shift deletion and
  would break the insertion-order indices).
- `i32` entry indices, matching `len`.

## Alternatives

- **Wait for generic structs.** Rejected for the beta: the need is
  measured now, and a later `Map<K, V>` can coexist under its own name.
- **Sorted sequence with binary search.** O(n) insertion.
- **A builtin map type in the compiler.** Rejected: library code belongs in
  Cave (CLAUDE.md §12), and it would need new typing rules.

## Compatibility

`std` gains the names `ByteMap` and `byte_map_*`. They are reachable only
as `std::…` or by `use std::ByteMap`, so no existing program changes
meaning.

## Tests

`std_byte_map_matches_a_hash_map`: 400 seeded `add`/`put`/`get` operations
on short keys (the empty key, NUL and 0xFF bytes) compared with Rust's
`HashMap`, then insertion-order iteration and `byte_map_index` for every
entry; the index grows at least twice; also under ASan/UBSan with leak
detection. `reference_byte_map_example_runs` runs the reference's example.
