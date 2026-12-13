# ADR 0191 — A whole buffer is accepted where a function takes a slice

**Status:** Adopted (2026-12-11), for owner review. This is a language and
std change made on the night of 2026-12-10 at the owner's request. It is
one revertible commit, and it accepts only programs that were E0300 errors.

## Context

A slice `&[u8]` is a `(pointer, length)` view. A `&bytes` is a reference to
a whole buffer. Before this change, neither converted to the other:

- A function taking a slice needed `f(buf[0:len(buf)])`.
- std's read-only byte helpers took `&bytes`, so a slice, such as a line
  of a file, could not be compared or searched without copying it first.

The 2026-12-11 mailstat journey hit this. The agent copied every line
into its own buffer to call `bytes_find_str`.

## Decision

1. **Coercion.** When an argument of a call to a Cave function is a
   *shared* reference to a whole `bytes` buffer and the parameter is
   `&[u8]`, the argument is the slice of all of the buffer. This applies
   to any form of the reference:
   - `&buf` or `&h.data`;
   - a `&bytes` binding or an element reference `&xs[i]`;
   - a `&mut bytes` binding, which is reborrowed shared first (`&*r`).

   The coercion is a typed node lowered at the call. The reference is
   materialized in the call's carrier slot, then `SliceNew(*r, 0,
   len(*r))` goes into another carrier slot. So the slice borrows the
   buffer shared for the call, exactly like an explicit `buf[0:len(buf)]`.
   Nothing is copied.
2. **std.** The read-only byte helpers take `&[u8]`:
   - `bytes_eq`, `bytes_cmp`, `bytes_eq_str`, `bytes_eq_ignore_ascii_case`;
   - `bytes_starts_with_str`, `bytes_find_str`;
   - `append_bytes` (its source), `clone_bytes`;
   - `parse_i64_decimal`, `parse_nonnegative_i64`.

   Every former call still checks: `&b`, `&xs[i]` and references are
   coerced. Slices are now accepted too.

Unchanged:

- **An explicit `&mut buf`.** It is still E0300 where `&[u8]` is wanted.
  The author asked for exclusive access, and a read-only slice is
  probably not what was meant.
- **A slice where a function takes `&bytes`.** This is still E0300. The
  function may need the buffer itself.
- **`extern "C"` calls.** ADR 0025's rules apply.
- **`std::ByteMap` and `std::Map` key parameters.** These are still
  `&bytes`; changing them is a separate step.

## Tests

`a_whole_buffer_is_accepted_for_a_slice` checks the following with C and
ASan/LSan:

- every reference form;
- std helpers given an element reference and given a slice;
- the two rejections.

The std signature assertions in the inspection tests are updated.
