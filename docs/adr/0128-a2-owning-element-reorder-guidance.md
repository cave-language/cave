# ADR 0128 — A2: guidance for reordering owning sequence elements

**Status:** Adopted (2026-12-08).

**Amended (2026-12-10, `d102a0e`):** the E0315 headlines quoted in Decision 1
were reworded, because they said a sequence element "cannot be borrowed",
although borrowing it is allowed and is the fix they give. The owning headline
now reads "an owning sequence element cannot be projected or used in place";
the copyable one reads "a sequence element cannot be projected in place". The
advice itself is unchanged.

## Context

An A2 evaluation (`docs/ai/evaluations.md`, 2026-12, sort on Haiku) asked a
fresh agent to sort a `[Player]` by score, where `Player` has an owning
`name: str`. Its first attempt, a swap through a temporary, gave four E0315
errors:
- **`players[j].score`:** "a sequence element cannot be borrowed or
  projected; use `s[i]` to read …". The agent called this misleading,
  because for an owning element `s[i]` cannot be read either.
- **`let tmp = players[j]`:** "cannot read an owning element … borrow it
  with `&s[i]`". Borrowing cannot move the value, so the advice cannot
  produce a swap.

The agent found the only working route, moving elements with `pop` and
`push`, on its own.

## Decision

These are text changes only. No swap or indexed removal is added: that
is a language change for the owner. It is recorded as an owner question.
1. **The projection headline** for an owning element type now reads: "a
   sequence element cannot be projected or borrowed in place; bind a borrow
   of the owning element first (`let r = &s[i]`), or write it with
   `s[i] = v`". The `let` is needed: an element borrow cannot be written
   directly as an argument (review nit).
   - Copyable elements keep the existing text, where `s[i]` does read.
2. **The by-value read error** adds a note: "to move owning elements to
   other positions (to sort, say), `pop` them from the end and `push` them
   into another sequence; there is no swap or indexed removal yet".
3. **The reference's "Owning sequence elements" section** gains:
   - that there is no swap;
   - the `pop`/`push` pattern, checked to move an owning struct;
   - how an insertion sort uses it;
   - comparing by field through `&s[i]`.

## Verification

Test `owning_element_messages_point_to_borrow_and_pop_push` checks:
- the owning-element headline, and the copyable one unchanged;
- the `pop`/`push` note;
- that the pattern moves an owning struct.
