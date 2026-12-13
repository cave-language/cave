# ADR 0171 — `break` and `continue`

**Status:** Adopted (2026-12-10), for owner review. The owner asked,
on the night of 2026-12-10, to "bridge as much of the gap as you can"
before the beta. This reverses the "Not adopted: `break` itself" line of
ADR 0112. It was implemented in its own commit, so it can be reverted
alone.

## Context

Cave's only loop is `while`. With no way to leave it early, every
early-exit loop needs a flag in its condition (`var done = false`,
`while !done`). Every model in the A2 evaluations reached for `break`
first. ADR 0112 added a note for it and left the decision open. Both
models in the second beta journey (`dsum`, 2026-12-10) listed the missing
`break`/`continue` among the limitations that made the task harder.

## Decision

- `break` and `continue` are statements, and keywords. They take no label
  and no value.
- Each applies to the **innermost** enclosing `while`. Outside a loop
  (including at the top of a function inside a loop's caller) each is
  `E0324` (new): "`break` outside a loop".
- `break` continues after the loop. `continue` goes back to the loop's
  condition, which is evaluated again.
- **Scopes and destruction.** Every binding declared inside the loop body,
  and every `match` binder of an arm inside it, leaves scope on the way,
  innermost scope first and each scope in reverse declaration order,
  exactly as if control had reached the end of those blocks. A
  still-owned value is dropped once; a borrow held by such a binding ends.
- Statements after a `break` or `continue` in the same block are
  unreachable. Neither counts as a return for the definite-return check
  (`E0306`); `while` still never does.
- Like an identifier, `break` and `continue` end a statement at the end of
  a line (automatic termination).
- Anything after them on the same line, other than `;` or `}`, is `E0100`
  "`break` takes no value or label", reported once for the rest of the
  line (review of `4a62adf`). Without it, `break 5` parsed as `break`
  followed by a dead statement `5` and was silently accepted.

## Lowering and safety argument

The lowerer keeps a stack of open scopes (the slots each block's `let`s
and each match arm's binders declared) and a stack of open loops (header,
exit, and the scope depth outside the loop). A `break` or `continue`
emits `StorageDead` for every slot of the scopes opened inside the
innermost loop, in the order above, then a `Jump` to the exit or header.

That is the same instruction sequence the fall-through end of those
blocks emits, so every later pass sees an ordinary scope exit:

- **Drop elaboration** (ADR 0011) drops a still-owned slot before its
  `StorageDead`, and rejects conditional ownership there with `E0505`, as
  for any scope end. No drop flags are introduced.
- **Borrow checking** sees the storage end; a loan held by a slot ends
  with it, as at a block end.
- **Initialization and the IR verifier** see each slot's storage end at
  most once per path: the jump leaves the block, so its own fall-through
  `StorageDead`s are not reached on that path.

Hidden temporaries (a `match` subject and tag slot) are not ended at a
block end today, so they are not ended by `break` either; a move-only
subject is moved out in every arm.

## Compatibility

`break` and `continue` were ordinary identifiers; `let break = 1` was
valid and is now a parse error. No `.cave` file in the repository uses
either as a name. No beta has been released, so this is outside the
ADR 0169 promise; the release notes list it.

## Not adopted

Labelled `break`/`continue`, `break` with a value, and `for` loops. Each
is a separate decision.

## Tests

- `break_and_continue_control_the_innermost_loop`: sums, nested loops
  (`break` leaves only the inner one), the reference interpreter agrees,
  `E0324` outside a loop for both, and `let break = 1` is rejected.
- `break_and_continue_drop_owned_values_once`: owning `str`, `[str]` and
  `Option<str>` locals, and an owning `match` binder, left by `continue`
  and `break` from inside the arm; correct output, and clean under
  ASan/UBSan with leak detection under both placement strategies.
- The reference's chunked-read example now ends with `break`, and the
  suite still builds and runs it.
