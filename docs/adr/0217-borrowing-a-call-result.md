# ADR 0217 — Borrowing a call's result as an argument (`g(&f())`)

**Status:** Option 2 chosen by the owner on 2026-12-12 and implemented on
the development branch after `v0.1.0-beta.1`.

## Context

In beta.1, `&` applies only to places (variables, fields, elements, dereferences).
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

## Decision

Option 2, shared (`&`) only. `&mut f()` stays an error: mutating a value
no one can read afterwards is almost always a mistake, and rejecting it
keeps the rule small.

## Lifetime and cleanup

- References do not escape (ADR 0007): a callee cannot return or store a
  reference it was given, so a temporary that outlives the call covers
  every use of the reference.
- The hidden slot is initialized before the call and dead after it; the
  borrow checker sees an ordinary shared loan on it for the call's
  duration, so no new loan rules are needed.
- On a normal return, lowering ends each carrier and its owner with
  `StorageDead`. Drop elaboration frees owning values there. If a later
  argument propagates an error or `None`, the enclosing function returns
  early. Drop elaboration frees the owners initialized on that path
  before the `Return`.
- Two temporaries in one call are ended in reverse order of creation,
  as call-scratch slots are today.
- The temporary uses the same reference-escape rules as a named local.
  A reference return type is E0412. A generic identity function cannot
  infer `T` as the temporary's reference type (E0407). Borrowed slices
  remain subject to the holder analysis of ADR 0187.
- Evaluation order is unchanged: arguments still evaluate left to right;
  the temporary is created at its argument's position.

## Costs and visibility

No hidden copy or allocation: the value already exists (the call made
it); only its binding is implicit. `cave analyze --memory` reports
the hidden slot like any other.

## Migration

A beta.1 program can spell the same operation as `let v = f()` followed
by `g(&v)`. A local binding is still required to keep the result for
later use or to mutate it. `let r = &f()` and `g(&mut f())` are E0315.
A borrow directly in a return operand is E0409.

## Verification

`shared_call_result_arguments` runs the same program in the interpreter
and native backend. It covers a struct that owns bytes, an integer passed
to a nested generic call, a byte buffer passed as a slice, and a later
argument containing `&&`. Both `?` arguments can return early. The test
checks evaluation order, checks reverse drop order in the IR, and runs
with sanitizers under heap and data-stack-all placement.
`call_result_borrows_require_a_shared_whole_argument` checks the rejected
forms, including a generic attempt to return the temporary's reference.
