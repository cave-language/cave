# ADR 0177 — `print` prints text

**Status:** Adopted (2026-12-10), for owner review. Part of the owner's
request on the night of 2026-12-10 to bridge the gap to the beta. One
commit, revertible alone.

## Context

`print` took only integers. Printing a word needed a `bytes` buffer,
`std::append_str` and `fs::write_all`, three imports deep. Every beta journey
so far started with a model writing `print("...")` and getting `E0303`;
journey 5 (2026-12-10) listed text output among the gaps. It is the first
thing a newcomer types.

## Decision

`print(x)` also accepts text and prints its bytes, then a newline:

- a **string literal**, `print("done")`: the literal is a fresh temporary,
  which the call consumes and drops;
- a **borrow** of a `str` or `bytes`, `print(&s)` (shared or exclusive), as
  for any call argument;
- a **byte slice**, `print(b[0:4])`.

An owning `str` or `bytes` *variable* passed by value, `print(s)`, is still
`E0303`, with a note to write `print(&s)`: accepting it would move `s`, and
a later use would fail with a confusing `E0500`. Other types are `E0303`
as before, now worded "expects an integer or text argument".

The bytes are written as they are: no UTF-8 check (a `str` is already
valid; `bytes` may be anything) and no escaping. Output goes through the
same buffer as integer `print`, so ordering with `fs` writes and `proc` is
unchanged.

IR: a new call target `PrintText`, verified to take one argument that is a
text reference, a byte slice or an owning `str`. C: `cave_print_text(ptr,
len)` (`fwrite` and a newline), followed by the drop of an owning
temporary. The interpreter captures the bytes; its output is a Rust
`String`, so non-UTF-8 bytes appear there as replacement characters (the C
backend writes them unchanged).

## Alternatives

- **Formatting (`print("n = {}", n)`)**: needs varargs or a format
  language; deferred. `std::append_*` plus `fs::write_all` remains the way
  to build a line.
- **Accepting `print(s)` and moving `s`**: rejected, see above.
- **A `println`/`print` split**: one name, always a newline, keeps integer
  and text printing alike.

## Compatibility

Every newly accepted program was `E0303` before.

## Tests

`print_prints_text`: literals (including empty and in a loop), `&str`
with UTF-8, a `&str` parameter, `&bytes`, a slice, mixed with integers;
C, interpreter and ASan/UBSan with leak detection (the dropped literal
does not leak); `print(s)` with the note, `&[i32]`, `bool` rejected.
