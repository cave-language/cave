# ADR 0218 — `std::bytes_from_str`: copy text into bytes

**Status:** Adopted (2026-12-11).

## Context

`to_bytes(s)` moves its `str`. To get bytes and keep the text, programs
write `var b: bytes = seq_new()` then `std::append_str(&mut b, &s)`. In
beta journeys 21 and 23 both models wrote this pair, or a helper wrapping
it (Haiku's `text_body` and `bytes_of`, Sonnet's `to_buf`); the assessor's
journey 21 reference hit E0500 by using text after `to_bytes`, and the
assessor's journey 22 tests needed a helper (`bb`) of the same shape. The
E0500 note added for journey 21 suggested the two-line copy.

## Decision

```cave
pub fn bytes_from_str(s: &str) -> bytes
```

A new `bytes` holding a copy of `s`'s UTF-8 bytes. It borrows `s`;
linear time and storage; it cannot fail except as any sequence growth
can. It is ordinary Cave in `std` (`append_str` into a new buffer).

The E0500 note for a `to_bytes` move and the E0300 note for text passed
where bytes are expected now suggest `std::bytes_from_str(&s)`.

## Alternatives

- **Let `to_bytes` borrow.** That changes a builtin's meaning; programs
  relying on the move would keep compiling with different cost, and the
  existing moving form is the cheap one.
- **A name like `copy_to_bytes`.** `bytes_from_str` follows std's
  `bytes_*_str` family (`bytes_eq_str`, `bytes_find_str`).

## Evidence

Test `bytes_from_str_copies_and_keeps_the_text` (interpreter and native),
and the updated `use_after_to_bytes_move_suggests_a_copy`, which runs the
suggested program.
