# ADR 0139 — `std::bytes_find_str`: find text in a buffer

**Status:** Adopted (2026-12-08).

## Context

`std` could compare buffers (`bytes_eq`, `bytes_eq_str`) and test a
prefix (`bytes_starts_with_str`, ADR 0131), but not search. A Postfix-log
evaluation had to find `status=`, `to=<` and `]: ` inside each line, and
hand-wrote a search loop. Log, header and protocol parsing, the flagship
workloads, all need this. It is a library function written in Cave (the
project's Cave-native `std` rule), not a language change.

## Decision

```cave
pub fn bytes_find_str(input: &bytes, needle: &str, from: i32) -> i32
```

- **The result** is the first offset `i >= from` where `input[i..i+len(needle)]`
  equals `needle`'s bytes, or `-1` if there is none.
- **An empty `needle`** is found at `from`. That matches the usual
  convention, and keeps "search again from the match plus its length" a
  terminating loop for a nonempty needle.
- **A `from` outside `0..=len(input)`** gives `-1`, with no trap, so a
  caller's offset arithmetic at the end of the buffer is safe.
- **Overflow:** the bound `m > n - from` is checked with
  `0 <= from <= n`, so `n - from` cannot overflow. `i + j < n` holds
  inside the loop.
- **Arguments:** both are shared borrows; nothing is allocated. The naive
  algorithm takes O(n·m) time, which is enough for line-sized inputs. A
  faster algorithm can replace it later without changing the contract.
- **The argument order** follows `bytes_starts_with_str(input, prefix)`,
  with the offset last.
- **It takes `&bytes`, not a slice,** like the other `std` byte helpers.
  To search part of a buffer, pass the whole buffer with an offset, as
  the reference describes.

## Consequences

- A new public `std` item. No existing program changes meaning, except
  one that defines its own `bytes_find_str` and also imports `std`'s, as
  with any `std` addition.
- Test: `bytes_find_str_execution_and_inspection` covers both the
  interpreter and native code, the edge cases, and `--inspect`.
