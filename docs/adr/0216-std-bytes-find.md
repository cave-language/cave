# ADR 0216 — `std::bytes_find`: find bytes in a buffer

**Status:** Adopted (2026-12-11).

## Context

`std::bytes_find_str` (ADR 0139) searches a buffer for a `&str`. In beta
journey 20 both models had to search a response body for a needle read
from a file as `bytes`, which need not be UTF-8, and both hand-wrote a
search loop, as the Postfix-log evaluation had before ADR 0139. Turning
the bytes into a `&str` first (`try_to_str`) would reject a valid
non-UTF-8 needle.

## Decision

```cave
pub fn bytes_find(input: &[u8], needle: &[u8], from: i32) -> i32
```

The contract is ADR 0139's with the needle as bytes:
- the first offset `i >= from` where `input[i..i+len(needle)]` equals
  `needle`, or `-1`;
- an empty `needle` is found at `from`;
- a `from` outside `0..=len(input)` gives `-1`, with no trap;
- `m > n - from` is checked after `0 <= from <= n`, so `n - from` cannot
  overflow, and `i + j < n` inside the loop;
- both arguments are shared borrows; nothing is allocated; naive
  O(n × m) time; not constant-time.

It is ordinary Cave in `std`, not a language change. `bytes_find_str`
is unchanged.

## Alternatives

- **Let `&str` coerce to `&[u8]`** so one function serves both. That is a
  language change with wider consequences, for owner review, not a
  library addition.
- **A faster algorithm** (two-way, memchr-first). Deferred until a
  benchmark shows the naive search matters.

## Evidence

Test `bytes_find_execution_and_native`: present, absent, `from` past a
match, empty needle at 0, at `len` and past it, negative `from`, a needle
longer than the input, non-UTF-8 bytes (0xFF, 0x00), a slice argument,
interpreter and native output identical.
