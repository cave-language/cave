# ADR 0038 — Owning fields in structs

Status: adopted. Builds on ADR 0006 (aggregates), ADR 0011 (ownership, moves,
destruction), ADR 0013/0015 (owning sequences and `bytes`/`str`), ADR 0022
(owning enum payloads and drop elaboration), and ADR 0028 (`File`). Scope:
**whole-value** moves and drop only. Partial field moves and owning *array*
elements are deferred.

## Context

A struct could hold only copyable fields: an owning `[T]`/`str`/`File` field was
rejected (`E0506`, "not allowed inside structs or arrays"), because structs were
value-copy with no destructors. So code that logically owns a group of resources
had to keep them in parallel locals or pack them into a single buffer by hand.
Quarry's manifest parser is the motivating case: a `dep:alias=root` line yields
two owned byte buffers kept as two separate locals.

## Decision

A struct may now **own** fields. A struct is **move-only** and **needs drop** iff
any field is (recursively through nested structs and enums). This reuses the
existing ownership machinery:

- **Construction** moves each owning field value into the struct (as a `let`/
  `return` does), so a field's source is consumed, not copied-and-double-freed.
- **Whole-value move.** Moving the struct (`let q = p`, a `return`, or passing it
  by value) transfers every field at once; the source is invalidated and using it
  afterward is `E0500`.
- **Drop.** When an owning struct goes out of scope (and is not moved out), a
  generated per-struct destructor `cave_drop_<struct>` drops each needs-drop field
  exactly once, in declaration order. Field types are emitted in dependency order,
  so each field's drop function already exists.
- **Replacement.** Assigning to an already-initialized owning struct (`r = …`)
  drops the previous value before the overwriting store (ADR 0011), so the old
  struct's fields are freed exactly once; a store into a moved-out (unowned)
  struct drops nothing.

The move/drop oracle (`EnumTable`) gains the struct field types so its
copyable/needs-drop recursion sees through struct fields; a cycle guard keeps the
walk terminating (cyclic structs are already rejected). The C representation is
unchanged — a plain `struct` of the field C types — so moves stay a representation
copy and no field is specially boxed.

### What stays restricted

- **Owning array elements.** Arrays remain value-copy with no element destructors,
  so an owning element (`[bytes; N]`, a move-only enum) is still rejected
  (`E0506`). Lifting that needs element-wise destruction and is deferred.
- **Partial field moves.** A field is moved only as part of the whole struct; you
  cannot move one owning field out and leave the struct partly valid. Fields are
  read and borrowed (`len(s.f)`, `&s.f`, `s.f[i]`) but not individually consumed.
  This keeps the first slice to one clear rule (whole-value ownership).

References as struct fields remain forbidden (`E0507`, they could escape).

## Consequences

Quarry parses a `dep:alias=root` value into one owning `Dep { alias: bytes, root:
bytes }` via `split_dep`, replacing a pair of parallel locals and giving the two
buffers a single move/drop lifetime. `File` may now sit in a struct and closes on
the struct's drop. No new diagnostic codes (`E0506` is reused, with a message now
scoped to arrays). Verified: whole-struct move transfers both fields, drop frees
each exactly once (LeakSanitizer), replacement drops the previous value,
use-after-move is `E0500`, interpreter/native parity, and ASan/UBSan/LeakSanitizer
clean under both sequence placements.

## Deferred

Partial field moves, owning array elements, and owning sequence elements. The
whole-value move/drop rule is the base those extend.
