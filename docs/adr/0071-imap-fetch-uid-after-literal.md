# ADR 0071 — Attribute the FETCH literal from the whole record (UID after the literal)

Status: adopted. Refines the UID attribution of ADR 0068: the reader now holds a
record's header literal until the record is complete and reads the `UID` from the whole
record's structure, so a `UID` that **follows** the literal in the same record is matched
just as one that precedes it. Still returned only after the matching tagged `OK`.

## Context

ADR 0068 read the `UID` from a record's **opening line** and decided ownership before
reading the literal. But IMAP FETCH data items may appear in any order, so a server may
send the `BODY[HEADER]` literal first and the `UID` after it, in the same record:

```
* 1 FETCH (BODY[HEADER] {104}
<104 octets>
 UID 100)
```

The opening line (`* 1 FETCH (BODY[HEADER] {104}`) has no `UID`; the UID is on the line
after the literal. ADR 0068's reader would find no UID on the opening line, discard the
literal, and report `NoMatch` even though the record is for UID 100.

## Decision

Reading is restructured around a **record**, not a line. `read_record` consumes one
untagged FETCH record in full: a line ending in a `{N}` marker is followed by N octets and
then continues on the next line; a line with no trailing literal is the record's final
line. As it goes it accumulates the record's *structure* — every line, minus the literal
octets — and **holds** the first literal as the header (any later literal goes to a
throwaway). Only once the record is complete is the `UID` read from the accumulated
structure (via the existing `fetch_uid`, now fed the whole record), so it is found whether
it precedes or follows the literal. `uid_fetch_header` then keeps the held header iff the
record's UID equals the requested one, and still returns it only after the matching tagged
`OK` (a completed command that named no matching record is `NoMatch`).

The bounds are unchanged and now apply per record: each literal is rejected as
`ReplyTooLong` past `max_bytes` before it is read, a close mid-literal is `Transport`, and
the one whole-response deadline covers the record (`read_record` also caps its own
continuation lines). A record's structure excludes literal octets, so header content can
never be mistaken for a `UID` data item.

## Verification

Added to the fetch suite (e2e, preauth fixture):

- `imap_fetch_matches_uid_after_literal`: `* 1 FETCH (BODY[HEADER] {N}` + header +
  ` UID 100)` → the literal is held, the trailing UID 100 matched, the **exact** bytes
  returned after the tagged `OK`.
- `imap_fetch_unrelated_uid_after_literal_is_no_match`: the same shape with a trailing
  `UID 99` → the held literal is discarded, `NoMatch`.

All earlier fetch checks still pass unchanged — UID on the opening line, an unrelated
record before the requested one, split / same-read / oversized / truncated / tagged-NO /
trickle. 507 workspace tests.

## Consequences

UID attribution no longer depends on where the `UID` item sits in the record, matching the
order-independence IMAP allows (as ADR 0066 already did for EXAMINE metadata). The reader
now has a record abstraction, the natural place to add further FETCH data items (FLAGS,
INTERNALDATE, more body parts) later.

## Deferred

Unchanged: multiple body parts / items / ranges in one FETCH, structured parsing of the
record beyond the header literal and UID; AUTHENTICATE/SASL; mailbox writes.
