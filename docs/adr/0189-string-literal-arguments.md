# ADR 0189 — A string literal is accepted where a call expects `&str`

**Status:** Adopted (2026-12-11), for owner review. This is a language change made
on the night of 2026-12-10 at the owner's request. It is one revertible commit, and
it accepts only programs that were E0300 errors.

## Context

A string literal is an owning `str` value. A function that reads text
takes `&str`. So `f("abc")` was E0300, and the idiom was to bind the
literal first and then pass a reference to it: `let s = "abc"`, then `f(&s)`.

Every model writes `f("abc")`. It was the most common first error in the A2
evaluations. In the mailstat journey of 2026-12-11, it accounted for all 12
errors of the first check, and the extra bindings added about 15 lines.

## Decision

When an argument of a call to a Cave function is a string literal and the
parameter's type is `&str` (a shared reference), the argument is a shared
reference to a temporary. The temporary holds the literal and lives for the
call. It is the same as binding the literal in a block around the call:

- **Lowering.** The literal is stored in a scratch `str` slot that starts
  before the argument and ends after the call, in the same way that `&x`
  and slice arguments get carrier slots. A borrow of that slot is the
  argument. Drop elaboration frees the temporary at its `StorageDead`, so
  no hidden heap value outlives the call.
- **Borrow checking.** The reference cannot escape: references are
  non-escaping (ADR 0007). The borrow ends with the call.
- **Generics.** This also applies to an instance parameter that is
  concretely `&str`, such as `first::<str>("zz")`. When `T` would have to
  be inferred from the literal, it stays E0705, as before.

The following are unchanged:

- A `&mut str` parameter still rejects a literal (E0300 with its note). A
  mutable temporary would be silently discarded.
- A binding `let r: &str = "x"` is still E0300. Only call arguments have a
  scope that ends.
- `&"x"` is still E0315, with its certified binding edit.
- `extern "C"` functions are excluded: their argument conversions are
  ADR 0025's.

## Costs

The literal is built as an owning `str`, exactly as `let s = "abc"` builds
it, so there is no new hidden allocation beyond what the explicit idiom
did. The cost stays visible at the call site as a literal.

## Tests

`string_literal_argument_for_str_ref` checks the following, with C, the
interpreter and ASan/LSan agreeing:

- a single call, and two literal arguments in one call;
- a call in a loop, and a call beside `?` in a later argument;
- an explicit generic instance;
- the three rejections.

The earlier literal tests now target `&"..."`.
