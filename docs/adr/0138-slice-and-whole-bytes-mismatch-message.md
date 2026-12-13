# ADR 0138 — Name a byte slice and a whole `bytes` reference apart in a mismatch

**Status:** Adopted (2026-12-08).

## Context

A read-only byte slice `buf[a:b]` (ADR 0037) has the type written `&[u8]`.
A reference to a whole `bytes` buffer, `&bytes`, also prints as `&[u8]`,
because `bytes` is `[u8]`. The two are distinct types, and neither
converts to the other implicitly. So passing one where the other is
expected gave:

```
error[E0300]: expected `&[u8]` for this argument, found `&[u8]`
```

That message contradicts itself and has no note. A Postfix-log evaluation
bound `let line = data[s:e]`, and checking how it could reuse `std` helpers
found this: `std::bytes_starts_with_str(line, &p)` takes `&bytes`, so it
hits the message.

## Decision

In `expect_ty`, for exactly this pair:
- **A slice where `&bytes` is expected:** "expected a reference to a whole
  `bytes` buffer (`&bytes`) for this argument, found a byte slice
  (`&[u8]`, from `buf[a:b]`)". Note: "a slice cannot be turned into a
  whole-buffer reference: copy the range into its own `bytes` with
  `std::append_byte_slice`, or pass the whole buffer `&buf`".
- **`&bytes` where a slice is expected:** "expected a byte slice (`&[u8]`)
  for this argument, found a reference to a whole `bytes` buffer
  (`&bytes`)". Note: "pass the whole buffer as a slice:
  `buf[0:len(buf)]`".

After review of 4cd581f:
- **The mutable combinations are covered too.** A slice where `&mut bytes`
  is expected: "… found a read-only byte slice", with the note "a slice
  is read-only and cannot be made mutable; pass the buffer itself:
  `&mut buf`". `&mut bytes` where a slice is expected: the slice note.
- **E0706** ("type parameter `T` is used as both …") names the two apart
  when they print the same. For example, "both a whole-buffer reference
  `&bytes` and a byte slice `&[u8]`".
- **The first note now ends** "…; or, if you meant the whole buffer, pass
  `&buf`". Passing the whole buffer changes what a computing callee sees,
  so it is not an equivalent conversion.

Code and span are unchanged. Every other type still prints as before. A
global display change (printing `&bytes` everywhere) would touch many
messages, so it was left for a later decision.

## Consequences

- No program changes meaning.
- Both suggested conversions are checked to run.
- The reference says that a slice may be bound with `let` (a lexical
  borrow, like `let r = &x`), and that it is not interchangeable with
  `&bytes`.
- Test: `slice_and_whole_bytes_mismatch_names_them_apart`.
