# ADR 0040 — `pop`: remove the last element of an owning sequence

Status: adopted. Builds on ADR 0039 (owning sequence elements), ADR 0013 (dynamic
sequences), ADR 0011 (ownership, moves, destruction), and ADR 0021 (`Option`).
Scope: **removal of the LAST element only**, as the explicit operation `pop`.
Indexed removal (`s[i]` by value), element replacement (`s[i] = v`), and partial
field moves remain deferred.

## Context

ADR 0039 let a sequence `[T]` hold owning elements, but every owning element had
to leave the sequence by being dropped with it: there was no way to take one back
out. Reading an owning element out by value was rejected (`E0315`, "borrow it with
`&s[i]`") precisely because a general indexed move would leave a hole the sequence
would then have to account for. Removal from the **end** has no such hole: the
sequence simply gets one shorter. That makes it the natural first removal rule.

## Decision

`pop(s)` removes and moves out the **last** element of an owning sequence `s`,
yielding `std::Option<T>`:

- **Non-empty:** `pop` shrinks `len` by one and moves `s.data[len]` out into
  `Some(elem)`. The move is a shallow copy of the element's representation — the
  element's owned resources travel with it — and because `len` no longer covers
  that slot, the sequence's destructor never touches it. The popped value is the
  **caller's** to drop (or move on); the remaining `[0, len)` elements stay owned
  by the sequence.
- **Empty:** `pop` returns `None` and leaves the sequence unchanged.
- **Mutation.** `pop` requires a mutable sequence (`var`), like `push`. For the
  borrow checker it is a **write** to `s`: no reference into `s` may be live
  across it, so popping while an element is borrowed (`&s[i]`, which loans the
  whole sequence, ADR 0039) is rejected (`E0402`). The popped element therefore
  cannot alias a live borrow.
- **Result type.** `pop` yields `std::Option<T>`, so that type must be in scope
  (`use std::Option`); otherwise the call is rejected with a clear diagnostic.
  An owning `Option<T>` result that is discarded is rejected by the existing
  rule (`E0509`): it must be bound (`let p = pop(s)`) so its destructor runs.
  A copyable `Option<T>` (e.g. `Option<i32>`) may be discarded.

### Representation

The C representation is unchanged: a sequence is `{ T* data; size_t len; cap }`
and an `Option<T>` is a tag plus a one-field payload union. `pop` emits a branch:
empty builds `{ .tag = None }`; non-empty does `len -= 1` then builds
`{ .tag = Some, .u.vSome = { .f0 = data[len] } }`. The reference interpreter pops
the backing `Vec` and wraps the result the same way. No backing (heap or data
stack) is special-cased — popping reads the element and shrinks `len`; the
element's own storage (e.g. a `bytes` buffer it owns) is independent of the
sequence's backing array, so a popped record stays valid after the sequence is
dropped.

### What stays deferred

- **Indexed removal** (`let x = s[i]`) and **element replacement** (`s[i] = v`)
  on owning elements — still `E0315`. These need hole/compaction rules; end
  removal does not.
- **Partial field moves** on owning structs.
- **Nested owning-buffer elements** (`[bytes]`); only an owning struct/enum
  element is allowed (`[Dep]` works, `[bytes]` does not), as in ADR 0039.

## Consequences

A new `SeqPop` IR instruction carries the sequence place, the result value, and
the `Some`/`None` variant indices of the `Option<T>` instance; it is a write to
the sequence for the borrow checker and requires the sequence slot initialized.
No new diagnostic codes (reuses `E0402`, `E0500`, `E0509`, and `ARG_COUNT`).

Verified with `[Dep]` (an owning struct with two `bytes` buffers): growing the
sequence past its initial capacity (a realloc), popping the last record, and
inspecting that record **after the sequence has gone out of scope** — the record
owns its buffers independently of the sequence's freed backing. The remaining
records and the popped record are each dropped exactly once (ASan + UBSan +
LeakSanitizer clean under **both** allocation strategies). Also verified: an empty
pop yields `None`; repeated pops come out in reverse insertion order; popping
while an element is borrowed is `E0402`; interpreter/native parity. `cave analyze
--memory` reports the sequence as **eligible** for the data stack (it does not
escape) but the cost model places it on the **heap** ("cost-model-heap (no
measured advantage)") under the default build.

## Deferred

Indexed removal by value, element replacement, partial field moves, and nested
owning-buffer elements. End-removal is the base those extend.
