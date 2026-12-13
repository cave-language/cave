# ADR 0036 — Mutable reborrowing for ordinary calls

> **Amended by ADR 0144 (2026-12-08):** a write through a reference is checked against the loans on it. The earlier argument, that access through a reference needs no re-check, did not hold for shared loans made through the same reference.

Status: adopted. Extends ADR 0007 (the lexical, non-escaping reference model) and
ADR 0008 (reference-provenance invariants). Does **not** add lifetime syntax,
change the FFI (ADR 0025), or relax the non-escaping guarantee.

## Context

ADR 0007 forbade *reborrowing* — forming a new borrow through a dereference,
`&mut *r` or `&*r`. A function that received a `&mut T` parameter therefore could
not pass it on to another ordinary Cave function: the reference could be neither
copied nor moved (it is exclusive and non-copyable, ADR 0007), and `&mut *r` was
rejected (E0409, "cannot reborrow through a dereference"). The frontend, the IR
verifier, and the borrow checker all encoded this restriction.

The restriction made a common, safe pattern impossible. Quarry's argument builder
is the motivating case: a helper that owns a `&mut bytes` wants to append to it by
calling `proc::arg_append(&mut bytes, …)` and then keep using the buffer. The only
workaround was to not factor such helpers out at all.

## Decision

Allow reborrowing through a reference in the positions a borrow is already
allowed (a `let` binding or a call argument):

- `&mut *r` is permitted when `r` is `&mut T`; `&*r` is permitted when `r` is
  `&T` or `&mut T`. A `&mut` reborrow through a shared `&T` is rejected (E0408),
  as with any `&mut` of a non-mutable place — a deref place carries the
  reference's own mutability.
- The reborrow is a fresh, shorter loan. When it ends (lexically, at its
  carrier's `StorageDead`), the original reference is usable again.
- A reborrow cannot escape: references still may not be returned (E0412) or
  stored into anything outliving the current frame, so a reborrow is strictly
  shorter-lived than the reference it came from.

## Safety argument (why the dereference-skip stays sound)

ADR 0007's borrow checker does not re-check access *through* a reference (`*r`),
because the creation and direct-access rules maintain the aliasing invariant. A
reborrow must not create an unchecked second path to the referent. It does not,
because of one fact about lowering: **every access through `*r` first loads `r`**
(the reference value is read from its slot to form the `Deref`). So the checker
models a reborrow `&mut *r` / `&*r` as a **loan on the reference slot `r`
itself** (whole-slot, with the reborrow's `&mut`/`&` kind). Then the existing,
unchanged machinery does the rest:

- A second reborrow, or any read/write of `*r`, first loads `r` — a direct read
  of slot `r` — which conflicts with a live exclusive loan on `r` (E0403) and so
  is rejected while the reborrow is live.
- The reborrow's own creation runs the ordinary borrow-vs-live-loan check on slot
  `r`, so `&mut *r` while a shared `&*r` is live (and vice versa) is a conflict
  (E0401); two shared reborrows do not conflict.
- The loan's region is its carrier's storage lifetime, so it is released exactly
  when the reborrow goes out of scope, restoring use of `r`.

The dereference-skip is therefore preserved: the referent is still only reachable
through `r`, and `r` is now exclusively (or shared-) loaned for the reborrow's
lifetime. This *replaces* the "no reborrowing" restriction with an equivalent
safety argument, as ADR 0007 §6.1 requires.

To keep the loan attributable, the IR verifier accepts a `Borrow` of a
dereference only in its sanctioned form: `Deref(v)` where `v` is a `Load` of a
bare (unprojected) reference slot. Any other dereferenced borrow root is rejected
("borrow of a dereference must reborrow through a reference slot"). Lowering only
ever produces the sanctioned form.

A projected reborrow (`&mut (*r).f`) is modeled conservatively as a whole-slot
loan on `r` — sound, occasionally over-restrictive; the motivating cases reborrow
the whole referent. The C backend needs no change: `Borrow` of `Deref(v)` emits
`&(*v)`, which is `v`.

## Alternatives considered

- **Region/NLL inference** to end loans at last use rather than scope. Out of
  scope; Cave stays lexical for now (ADR 0007). Lexical regions already make the
  motivating pattern work, because a reborrow passed as a call argument lives only
  for that call.
- **Tracking the referent's own slot** instead of the reference slot. The
  referent of a parameter reference has no slot in this frame (abstract origin),
  and modeling on the reference slot is both sound and simpler.

## Consequences

Helpers that take `&mut T` compose. Quarry's `push_arg(&mut bytes, &bytes)`
reborrows into `proc::arg_append` and reads the buffer afterward. No new
diagnostic codes (reuses E0401/E0403/E0408/E0412); E0409's reborrow-specific
message is removed. Regressions pin: reuse-after-reborrow runs, sequential and
shared reborrows, and rejection of overlapping `&mut`, use-through-original while
reborrowed, `&mut` while shared, `&mut` through `&`, and escape by return.
