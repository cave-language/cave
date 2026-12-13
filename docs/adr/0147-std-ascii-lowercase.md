# ADR 0147 — `std::ascii_lower` and `std::bytes_lower_ascii`

**Status:** Adopted (2026-12-08).

## Context

Two evaluations in a row normalized email domains to lowercase: the
address de-duplicator and the CSV delivery report
(`docs/ai/evaluations.md`). Each agent wrote `if c >= 65 && c <= 90 {
c = c + 32 }` by hand. std already had a private `ascii_lower`, used by
`bytes_eq_ignore_ascii_case` (ADR 0125), but nothing public.

## Decision

```cave
pub fn ascii_lower(c: u8) -> u8
pub fn bytes_lower_ascii(b: &mut bytes)
```

- **Where:** both are written in Cave in `std/std.cave`.
- **What changes:** only `A`-`Z`. Every other byte is kept, so valid
  UTF-8 stays valid.
- **Cost:** `bytes_lower_ascii` works in place. It keeps the length,
  allocates nothing, and takes linear time.
- **No Unicode case folding.**
- **Docs:** a reference section with a runnable example, which the test
  suite runs.

## Alternatives

- **A copying `to_lower_ascii(b: &bytes) -> bytes`:** this needs a hidden
  allocation. In place is the cheaper primitive, and a copy is one
  `append_bytes` away.
- **Uppercase as well:** nothing has asked for it yet. It can follow the
  same shape.
- **`str` versions:** these would need mutation of `str`, which is
  immutable text. Use `bytes` for normalization.
