# ADR 0039 — Owning sequence elements

Status: adopted. Builds on ADR 0013 (dynamic sequences), ADR 0011 (ownership,
moves, destruction), and ADR 0038 (owning struct fields). Scope: **push an owned
element, borrow an element, and drop the sequence**. Removal by value (reading an
element out), element replacement (`s[i] = v`), and partial field moves are
deferred.

## Context

A sequence element had to be copyable (`E0507`), so a dynamic sequence could hold
scalars and copyable aggregates but not values that own resources. Code that
builds up a list of owning records therefore packed them into a single byte
buffer by hand. Quarry's manifest parser is the motivating case: it tracked seen
dependency aliases in a NUL-separated `seen` byte buffer.

## Decision

A sequence `[T]` may now hold **owning** elements (a move-only `T`: a struct or
enum that owns resources). The sequence is, as always, move-only and needs-drop;
what changes is that its drop now drops every live element.

- **Push moves.** `push(s, v)` moves an owning `v` into the sequence; reusing `v`
  afterward is `E0500`.
- **Drop drops elements.** Dropping an owning-element sequence drops each element
  in `[0, len)` exactly once, then frees the backing. Under the data stack, the
  frame reclaims the element *storage*, but the elements' owned resources are
  dropped first (the per-element drop runs regardless of backing).
- **Growth preserves ownership.** Growing the backing (heap `realloc`, or a
  data-stack relocation that copies elements to the frame top) is a shallow copy
  of each element's representation — a move of the element headers — so every
  element's owned resource moves with it, owned exactly once. No element is
  dropped or duplicated by a grow.
- **Borrow an element.** `&s[i]` / `&mut s[i]` is a reference to element `i`
  (a new `SeqElemRef` IR instruction): it bounds-checks `i` and yields `&T`/`&mut
  T`. It **loans the whole sequence** (of the borrow's kind), so growing or moving
  the sequence while the element reference is live is rejected (`E0402`/`E0401`) —
  the reference cannot dangle across a reallocation. Like other borrows it is
  non-escaping and call-scoped.

### What stays deferred

- **Removal by value.** `let x = s[i]` on an owning element would remove it (and
  leave a hole to account for); reading an owning element out by value is rejected
  (`E0315`, "borrow it with `&s[i]`").
- **Element replacement.** `s[i] = v` on an owning element would drop the old
  element and move a new one in; rejected (`E0315`).
- **Nested owning-buffer elements.** A direct `bytes`/`str`/`[T]` element (a
  sequence of owning buffers) is still rejected — only an owning struct/enum
  element is allowed. (`[Dep]` works; `[bytes]` does not.)

These keep the first slice to the simplest ownership rules: append, borrow, drop.

## Consequences

Quarry collects parsed `dep` records into an owning `[Dep]` sequence and detects
duplicate aliases by inspecting each element through `&collected[k]` — replacing
the packed `seen` byte buffer. The same tools then carry its whole
manifest-to-graph path: the dependency graph is an owning `[Edge]` sequence
(`{from, alias, root}`) that `collect` fills in place, recursing into the *same*
accumulator through a reborrow (`&mut *edges`) so the transitive subtree
accumulates with no packed edge buffer and no element removal (merging two
sequences would need removal by value). Only the argv for `proc::spawn_wait`
keeps the packed byte form its API requires. The C representation is unchanged (`{ T* data;
len; cap }`), so growth and moves stay plain memory operations; the only new code
is the per-element drop loop in the sequence destructor and the `SeqElemRef`
instruction. No new diagnostic codes. Verified: push-with-growth preserves and
then frees every element (LeakSanitizer, both placements), element inspection by
reference, growth-while-borrowed is `E0402`, reuse-after-push is `E0500`,
value-read/replacement are `E0315`, and interpreter/native parity.

## Deferred

Removal by value, element replacement, partial field moves, and nested
owning-buffer elements. The append/borrow/drop rules are the base those extend.
