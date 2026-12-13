# ADR 0217 — Borrowing a call's result as an argument (`g(&f())`)

**Status:** Proposed (2026-12-11), for owner review. Nothing is implemented.

## Context

`&` applies only to places (variables, fields, elements, dereferences).
`g(&f())` is E0315: "a function call's result is a temporary value, not a
place … bind it first". The note is accurate, and every model followed
it, but the error is now the most frequent one in the beta journeys:

| Journey | Who | E0315 on `&f(...)` (per its report) |
|---|---|---|
| 19 (mailmerge) | Sonnet | 1 (`&to_bytes(u)`) |
| 21 (hooks) | assessor's reference | 2 (`&to_bytes(id)`) |
| 22 (fix addr) | Sonnet | about 10 (`&rep(98, 63)`) |
| 22 (fix addr) | Haiku | 18 (`&bb("...")`) |

Earlier journeys show the same error (journey 13 Haiku, "call result
borrowed"; journey 15 Sonnet, `len(f())` twice). The pattern is a helper
that builds a value (often `bytes`) passed straight to a function taking
`&T`, and in journey 22 a `bytes` passed to a `&[u8]` parameter, which
also needs ADR 0191's whole-buffer-to-slice conversion. Each costs a compile round trip and a
`let` whose only purpose is the borrow.

## Options

1. **Keep rejecting** (status quo). Simple, and the note already gives
   the fix. Cost: repeated round trips, longer test code.
2. **Argument-position temporaries, shared borrows only.** Accept
   `&EXPR` where `EXPR` is a call and the `&` is a whole argument of a
   call. Other non-place values (literals, arithmetic) stay errors; a
   string literal for a `&str` parameter is already accepted (ADR 0189). Lowering stores the value in a hidden
   slot scoped to the call (the existing call-scratch slots used for
   block-creating operands), passes `&slot`, and ends the slot after the
   call returns, running its drop then (for an owning type such as
   `bytes`).
3. **Rust-style temporary lifetime extension** (`let r = &f()` lives to
   the end of the block). More general, but a reference binding with a
   hidden owner is exactly the kind of implicit rule §4.1 asks to avoid,
   and it interacts with ADR 0007's lexical references.

## Recommendation

Option 2, shared (`&`) only. `&mut f()` stays an error: mutating a value
no one can read afterwards is almost always a mistake, and rejecting it
keeps the rule small.

## Safety argument (to be checked in review before implementation)

- References do not escape (ADR 0007): a callee cannot return or store a
  reference it was given, so a temporary that outlives the call covers
  every use of the reference.
- The hidden slot is initialized before the call and dead after it; the
  borrow checker sees an ordinary shared loan on it for the call's
  duration, so no new loan rules are needed.
- Drop: the temporary is dropped after the call returns, on every path,
  including an early return via `?` inside a later argument. The
  call-scratch lowering ends scratch slots (`StorageDead`) only on the
  fall-through path after the call; on an early return it is drop
  elaboration that drops every still-owned slot before the `Return`
  (review AV observed `drop` before the early return for ADR 0189's
  literal temporary with a later `h(x)?` argument). The new slot must be
  an owning slot visible to drop elaboration in the same way.
- Two temporaries in one call are ended in reverse order of creation,
  as call-scratch slots are today.
- A call result cannot hold a reference: returning one is E0412, and a
  reference inside a struct, array, `Option` or generic is E0407. The
  argument relies on those rules; relaxing either reopens it.
- Evaluation order is unchanged: arguments still evaluate left to right;
  the temporary is created at its argument's position.

## Costs and visibility

No hidden copy or allocation: the value already exists (the call made
it); only its binding is implicit. `cave analyze --memory` should report
the hidden slot like any other.

## Migration

Additive: every program accepted today keeps its meaning. E0315 stays for
`&mut f()`, for `&f()` outside argument position, and for non-call
non-places such as literals passed to `to_bytes`.

## Tests required if adopted

Accept and run `g(&f())` with `f` returning `bytes`, a struct with
owning fields, and an integer; a `bytes` temporary for a `&[u8]`
parameter (ADR 0191); temporaries in two arguments, with their drop
order; a temporary with a later `?` argument that returns early (no leak
under ASan, drop runs once); a later argument containing `&&` or `||`
(the deferred-carrier path); `g(&f()?)`; nested `g(&h(&f()))`. Reject
`&mut f()`, `let r = &f()`, `return &f()`, `&(a + b)`. The interpreter
and native output agree.
