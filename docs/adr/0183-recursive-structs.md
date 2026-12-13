# ADR 0183 — Recursive structs through sequences

**Status:** Adopted (2026-12-11), for owner review. A language change made
on the night of 2026-12-10 at the owner's request to bridge the gap to the
beta; one revertible commit. It accepts only programs that were rejected
(E0313); no valid program changes meaning.

## Context

The previous commit (1ab8e73) made every recursive type one E0313, where a
struct holding a sequence of itself used to overflow the compiler's stack.
But a tree is the natural shape for a parsed document, a directory
listing, or a syntax tree, and keeping nodes in a flat sequence by index
is a workaround a model has to be told about. A sequence holds a pointer,
a length and a capacity, so `struct Node { kids: [Node] }` has a fixed
size. Only the C backend's type emission stood in the way.

## Decision

- **E0313 covers by-value recursion only:** a struct or enum reaching
  itself through fields, payloads, arrays and other structs, without a
  sequence in between. Through a sequence (`[Node]`, also mutual or in a
  generic instance `Tree<T> { kids: [Tree<T>] }`) is accepted. The note on
  E0313 now points to the sequence form.
- **C backend.** Every named struct and enum is forward-declared
  (`typedef struct X X;`). The definitions then follow in dependency
  order. A sequence of a struct or enum needs only that forward
  declaration, so its element's definition is collected outside the
  current chain, after the sequence. Last come every helper's prototype
  (push, drop, frame push), then the helpers, because a recursive type's
  destructors call each other.
- Recursive enums are accepted too, but are of little use. An enum holding
  a sequence of itself owns data, so it cannot itself be a sequence
  element (E0506) or be matched through a reference. Lifting those
  restrictions is separate work.

## Safety argument

Ownership is unchanged: a node owns its sequence, which owns its elements.
Drop is the existing recursive destructor chain (`cave_drop_Node` drops
`kids`, whose drop drops each element), now able to recur through
prototypes. Its stack depth is proportional to the tree's depth, like any
recursive walk. The borrow checker sees ordinary projections
(`&t.kids[i]`). No new IR. Placement treats a node's sequence like any
other owning field.

## Alternatives

- **Keep E0313 and document the flat-sequence idiom:** this works, but is
  less direct for every tree-shaped task.
- **An explicit `Box<T>`:** a single-child recursion (a linked list) still
  needs one. That is a separate owning-heap design (M4).

## Tests

- `recursive_structs_through_a_sequence_are_trees` builds:
  - a tree with owning names, walked by recursive functions over `&Node`
    and `&mut Node`;
  - a subtree popped and a subtree replaced;
  - a generic `Tree<str>`;
  - a mutual `A`/`B` pair;
  - a recursive enum value.

  It runs directly and under ASan/UBSan on both placements.
- `recursive_types_are_one_error_not_a_crash` keeps the by-value cases
  (direct, enum payload, struct-and-enum, generic instance) as one E0313
  each.
