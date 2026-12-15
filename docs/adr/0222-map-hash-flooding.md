# ADR 0222 — Hash flooding in `std::ByteMap` and `std::Map`

**Status:** Option B chosen by the owner on 2026-12-12 for detailed
design. Before implementation, the design must specify lookup, growth
and removal across both indexes, preserve the observable entry order,
and be benchmarked on ordinary workloads. Proposed 2026-12-11. Not
implemented.

## Context

`ByteMap` (ADR 0175) and `Map<V>` (ADR 0184) index keys with 64-bit
FNV-1a. They use open addressing and linear probing. The hash is fixed,
so anyone who can choose keys can choose keys that collide. With `n` such
keys every insert and lookup is `O(n)`, and building the map is
`O(n²)`. The reference and the known-limitations page say so.

The 0.1 beta targets command-line tools and local automation, which
often read files from elsewhere. In the 0.1.0-beta.1 gate 4 runs, an
address-list cleaner, both models noted the unseeded hash as a risk for
untrusted input, per their reports. The docs state the limitation. It is
the main robustness gap in the two `std` containers that every
data-processing program uses.

Constraints:
- **No new cryptography** (CLAUDE.md §8). The `crypto` module "implements
  no cipher, hash or key derivation"; those come from an audited library
  behind a narrow boundary.
- **Deterministic output.** Entry order is insertion order (`keys` and
  `values` are public), and that must stay. Only the internal `slots`
  index may change.
- **No hidden cost.** Lookups must stay cheap enough for the
  million-key workloads in the journeys.

## Options

**A. A keyed hash with a random key.**
- Each map draws a key from `getrandom` in `map_new` and stores it, so
  no global is needed. The costs are a system call per map, and a new
  failure mode for `map_new`. A per-process key would need a
  runtime-initialised global, which Cave does not have.
- The index uses a keyed PRF designed against flooding, such as
  SipHash-1-3, as Rust and Python do.
- Writing SipHash in Cave is new cryptography under §8. Taking it from
  OpenSSL (`EVP_MAC` `SIPHASH`) costs a call into C per lookup, and links
  libcrypto into every program that uses a map. `std`'s `digest` module
  already links libcrypto, so that would not be a new dependency.
- Output stays deterministic; only the timing varies between runs.

**B. Bounded probing with a deterministic fallback (no secret).**
- Keep FNV-1a. When an insert's probe would exceed a fixed bound, the new
  key goes into a second index whose worst case does not depend on the
  hash.
- That index must be a balanced search tree, or something else with
  `O(log n)` insert, lookup and delete. A sorted array is not enough:
  each insert shifts elements, so building it from `n` adversarial keys
  stays `O(n²)`. Java's `HashMap` uses trees for this.
- No randomness, no cryptography, identical behaviour on every run.
- **The fallback is on the normal path.**
  - Review BP simulated linear probing at the 3/4 load limit with
    random hashes. The longest probe was 106 in a table of 2^16 slots
    (6 inserts over 64) and 146 in one of 2^20 slots (217 inserts over
    64).
  - So million-key workloads would use the fallback with ordinary keys
    too. Its cost and correctness matter for every large map, unless
    the bound grows with the table.
- **It is underspecified so far.** A long probe run mixes keys from many
  home slots, and an attacker needs collisions only in the masked low
  bits, not in the whole 64-bit hash. A design must define:
  - how a miss searches both indexes;
  - what happens to fallback keys when the table grows;
  - how removal keeps the fallback right in `Map`, where `map_remove`
    moves the last entry into the removed index (`ByteMap` has no
    removal).
- Costs: much more code in `std` (a balanced tree written in Cave), a
  second index to test, and a higher worst-case constant than a good
  keyed hash.

**C. Document only (the current state).**
- Programs that read hostile input use their own structure.
- This keeps `std` small, but leaves the default container quadratic on
  adversarial input, in a language that sells safety.

## Recommendation

**B, if its design can be completed; otherwise A with OpenSSL.**
- B needs no new cryptography and no secret. It keeps runs bit-for-bit
  reproducible, which the evaluation harness and the release gates rely
  on.
- B is the larger and riskier change (a balanced tree in `std`), and its
  fallback runs on ordinary large inputs (see above).
- A with a per-map key and OpenSSL's SipHash is smaller and well
  understood. It adds a system call per map and a C call per lookup.

The owner's choice decides which design to write in full. Neither should
be implemented without that choice and a benchmark of ordinary keys.

## Obligations if adopted

- Entry order, the public fields, and every function's result stay as
  they are. Only timing changes.
- Tests:
  - an adversarial key set (FNV collisions are easy to generate offline)
    must build in near-linear time;
  - a differential test against the current implementation on random
    keys must agree;
  - removal must keep working when the fallback index is in use.
- Benchmarks: ordinary keys (no regression beyond noise) and the
  adversarial set (bounded), at `-O0` and `--release`.
- Update the reference, `known-limitations.md`, and both ADRs'
  "not seeded" notes.
