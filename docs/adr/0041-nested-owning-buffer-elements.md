# ADR 0041 — Nested owning-buffer sequence elements (`[bytes]`)

Status: adopted. Builds on ADR 0039 (owning sequence elements), ADR 0040 (`pop`),
ADR 0013 (dynamic sequences), and ADR 0011 (ownership, moves, destruction).
Scope: a dynamic sequence `[T]` may now hold an **owning buffer** element —
`str`, `bytes` (`[u8]`), or a nested sequence `[U]`. A `File` element and a
reference element stay deferred/rejected.

## Context

ADR 0039 let a sequence hold an owning **struct** element (`[Dep]`) but kept
rejecting a direct `bytes`/`str`/`[U]` element — a *nested owning buffer* — as
deferred. Code that needed a list of buffers had to pack them into one buffer by
hand. Quarry's cycle detection is the motivating case: it threaded the ancestor
path as two packed NUL-separated byte buffers (canonical roots and aliases).

The rejection came from one conflation in the type resolver: a sequence element
was resolved in the **same context as a fixed-array element** (`ArrayElem`). A
fixed array must stay copyable (ADR 0022 — arrays are value-copy with no element
destructors), so that context rightly forbids owning buffers. A *sequence* has a
destructor that drops every element, so it does not need that restriction — the
restriction was only ever incidental to sharing the context.

## Decision

Sequence elements resolve in their own context (`SeqElem`), distinct from a
fixed-array element. In it:

- **`str`, `bytes`, and a nested `[U]` are allowed** as sequence elements. So
  `[bytes]`, `[str]`, and `[[i32]]` are legal types.
- **A reference element is rejected** (`E0407`) — a `&T` element could dangle.
- **A `File` element is rejected** (`E0506`), deferred: `File` is an owning
  handle, not a buffer, and is not needed yet.
- **A move-only enum element stays rejected** (`E0506`), as before.

The ownership rules are exactly ADR 0039's, now exercised with buffer elements:

- **Push moves.** `push(s, buf)` moves the inner buffer in; reuse is `E0500`.
- **Drop drops every element.** The outer sequence's destructor drops each inner
  buffer (freeing its backing), then frees its own backing. This already worked
  mechanically: codegen emits a drop function for every sequence type in
  dependency order (inner before outer), so `[bytes]`'s destructor calls the
  `[u8]` drop function on each element.
- **Growth preserves ownership.** Growing the outer backing copies each element's
  header (the inner buffer's `{ptr,len,cap}`) — a move — so every inner buffer's
  storage travels with it, owned exactly once.
- **Borrow, don't read out.** An inner buffer is inspected by reference
  (`&s[i]`); reading it out by value is still removal-by-value (`E0315`). `pop`
  (ADR 0040) moves the last inner buffer out, and it stays valid after the outer
  sequence is dropped (it owns its storage independently of the outer backing).

### Placement

No placement change was needed. An inner buffer that is `push`ed into a sequence
**escapes its frame** (the sequence may outlive the current scope), so the escape
analysis already marks it ineligible for the data stack and falls back to the
**heap**. This is the required safety property: placement keeps an inner buffer
on the heap wherever it cannot prove the buffer's lifetime. The outer sequence is
placed by the usual rules (eligible when non-escaping, else heap).

### What stays deferred

- **`File` elements** (`[File]`).
- **Indexed removal** (`let x = s[i]`), **element replacement** (`s[i] = v`), and
  **partial field moves** — unchanged from ADR 0039/0040.

## Consequences

The only code change is the `SeqElem` resolution context in the type checker;
the IR, interpreter, borrow/init/drop checkers, and C backend already handled a
`Ty::Seq` element uniformly (the drop machinery, growth, `push`/`pop`/`&s[i]`).

Quarry's cycle detection now uses **typed storage**: the ancestor path is a pair
of `[bytes]` stacks (canonical source roots and aliases) instead of two packed
NUL-separated buffers. Each recursion `push`es the dependency's id/alias and
`pop`s them on the way out (ADR 0040), so the stack is the path from the root and
shrinks as recursion unwinds. Membership is an element-by-element `bytes_eq`
scan, and the reported alias chain is unchanged. Verified: `[bytes]` push
(ownership transfer), growth across a realloc (every inner buffer preserved),
`pop` (the popped buffer outlives the outer sequence), and drop (every remaining
inner buffer freed) are leak- and double-free-clean under ASan+UBSan+LeakSanitizer
in **both** placements; interpreter/native parity; `[[i32]]` also runs; `[File]`
is `E0506` and a reference element is `E0407`. Quarry's ordinary, alternate-alias,
and symlink cycle cases still report the correct alias chain and are
sanitizer-clean, and a successful transitive build (balanced push/pop) is clean.

## Deferred

`File` elements, indexed removal, element replacement, and partial field moves.
