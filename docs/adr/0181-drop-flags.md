# ADR 0181 — Drop flags for values moved on some paths

**Status:** Adopted (2026-12-10), for owner review. A language change made
on the night of 2026-12-10 at the owner's request to bridge the gap to the
beta; one revertible commit. It supersedes the `E0505` rejection of ADR
0011/0013. It only accepts programs that were rejected; no valid program
changes meaning.

## Context

ADR 0011 rejected an owning value that is owned on some paths and not
others at a point where it must be released (a scope end, a reassignment,
a return) with `E0505`, as an M3 scope choice: "drop flags may be revisited
later". The common shapes are ordinary code:

- `if new { push(seen, key) }`: insert a key only when it is new;
- `if is_utf8(buf) { let p = to_str(buf) ... }`;
- move a value and `break` out of a loop that can also end normally.

Every model in journey 5 hit it (per their reports), and the documented
fixes (create the value inside the branch, or move it into a discarding
function on the other path) distort the program.

## Decision

Drop elaboration gives each such slot a **drop flag**:

- **The flag** is a hidden `bool` slot, live for the whole function. It is
  set at the start of the function (`true` for a parameter, `false`
  otherwise) and after every instruction that changes the slot's
  ownership. A whole-slot store sets it; a move, a drop, and the slot's
  `StorageLive`/`StorageDead` clear it. On every path it therefore equals
  the drop elaboration's ownership state.
- **Where the dataflow says ownership is conditional** (possibly owned but
  not definitely owned), the drop becomes the new IR instruction `DropIf {
  place, flag }`, printed `drop _N if _F`. Elsewhere drops stay
  unconditional, and slots that are never conditionally owned get no flag.
- **Timing is unchanged.** The destructor runs at the point an
  unconditional drop would: scope end, before a reassignment, or before a
  return. Only whether it runs depends on the path. This matters for
  `File`, whose drop closes a descriptor.
- **Placement:** a sequence with a `DropIf` is treated as escaping, so the
  data-stack strategies keep it on the heap (always valid; ADR 0012).
- **Backends:** C emits `if (flag) { <drop> }`. The interpreter's drop is
  already unobservable.

Unchanged:
- Using the value after a possible move is `E0500`; the initialization
  checker runs before drop elaboration and is path-sensitive as before.
- Partial moves (`E0503`) and moves out through a reference (`E0510`) stay
  rejected.
- `E0505` is no longer reported. The code is kept and never reused.

## Safety argument

Exactly-once destruction is preserved on every path:
- At a drop point the flag is `true` exactly when the value is owned
  there, because every ownership change of the slot is followed by the
  matching flag store, and the flag is written at function entry before
  any use.
- After a drop the flag is cleared, so no path drops twice.
- A path that reaches scope end owning the value runs the drop, so nothing
  leaks.

The verifier checks that a `DropIf` names a whole slot and a `bool` flag
slot with live storage. The initialization checker has already rejected
every use of a possibly-moved value, so the guarded drop is the only read
of a conditionally owned slot.

## Alternatives

- **Keep E0505:** it is safe, but it rejects common correct programs.
- **Drop early, at the join where ownership becomes conditional:** this
  needs no flag, but it moves the release of a `File` to a point the
  source does not show.
- **Split blocks for the guarded drop:** that breaks the block-local SSA
  rule (a reassignment's new value is computed before the drop and stored
  after it).

## Tests

- `conditional_moves_get_a_drop_flag`. Eight programs that were `E0505`:
  a branch, a sequence push, an inner block, a match-arm binder, a move
  then reassignment, a conditional re-store, a parameter and a loop
  temporary, and `break`. Each runs with the expected output, and runs
  clean under ASan/UBSan with leak detection, on the heap and
  `data-stack-all` strategies. Its IR shows the guarded drop. A use after a
  possible move is `E0500` alone.
- `drop_if_flag_and_place_are_verified` (adversarial IR): a non-`bool`
  flag, a flag without live storage, and a bad place are rejected.
- **By hand (2026-12-10):** conditional moves of a `File` over 3000 opens,
  with a 64-descriptor limit and `close` wrapped to abort on `EBADF`.
  - No leak and no double close.
  - Forcing the flag to `true` in the emitted C reports a double close.
  - Forcing it to `false` exhausts the descriptors.
