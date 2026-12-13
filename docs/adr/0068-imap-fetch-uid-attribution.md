# ADR 0068 — Attribute the fetched literal to the requested UID

Status: adopted. Refines the UID FETCH of ADR 0067: the client now asks for `UID`
explicitly alongside `BODY.PEEK[HEADER]` and returns the header only from the `FETCH`
record whose `UID` equals the one requested. The matching tagged `OK` confirms the
command completed; the `UID` confirms the bytes belong to the message the caller asked
for.

## Context

ADR 0067 returned the first literal in a successful FETCH response. That conflates two
facts a caller needs kept separate: *the command completed* (the tagged `OK`) and *these
bytes are that message's header* (the record's `UID`). A server may legitimately send
other untagged `FETCH` records in the same response (an unsolicited update, a pipelined
result), and returning the first literal would hand back the wrong message's header. A
completed command that returns no record for the requested UID is also a distinct outcome
("no such message") that the first-literal reader could not tell from success.

## Decision

The command is `UID FETCH <uid> (UID BODY.PEEK[HEADER])` — `UID` requested explicitly so
every `FETCH` record names its message. While reading the response (under the one
whole-response deadline of ADR 0066):

- `fetch_uid(line)` reads the `UID <n>` data item from a record's intro line (the number
  after `UID ` where `UID` follows `(` or a space, so it is the data item and not part of
  another token).
- The UID is on the intro line, *before* the literal, so ownership is decided first: a
  matching record's octets are read into the result buffer; any other record's literal is
  still read — into a throwaway — to stay byte-aligned for the rest of the response.
- The result is returned only on the matching tagged `OK` **and** only if a record named
  the requested UID. A completed command that never named it is the new `NoMatch`
  (`err_code` 10). A tagged `NO`/`BAD` remains `Protocol`.

The size bound (`ReplyTooLong`), the truncated-literal (`Transport`) and deadline
(`Timeout`) checks are unchanged and apply to every literal, matching or skipped. The
`imap-check` usage exit moved to 11 (10 is now `NoMatch`).

## Verification

Added to the fetch suite (e2e, preauth fixture):

- `imap_fetch_skips_unrelated_record_and_returns_requested_uid`: an unrelated
  `* 1 FETCH (UID 99 …)` with its own literal arrives before the requested
  `* 2 FETCH (UID 100 …)`; the decoy literal is read and discarded and **only UID 100's
  exact bytes** are returned.
- `imap_fetch_reports_no_match_when_uid_absent`: a `FETCH (UID 99)` then a tagged `OK`
  but never UID 100 → `NoMatch`, no bytes.

The existing split / same-read / oversized / truncated / tagged-NO / trickle checks still
pass (the fixtures name UID 100, which the client requests). 501 workspace tests. The
`(UID BODY.PEEK[HEADER])` form matches real Dovecot, which already returns `UID` in a
`UID FETCH` response (`* 1 FETCH (UID 1 BODY[HEADER] {…}`).

## Consequences

A returned header is now provably the requested message's: completion and ownership are
checked independently. The reader still captures a single matching record; multi-record
and structured FETCH responses remain a later concern. This closes the UID FETCH design
begun in ADR 0067.

## Deferred

Unchanged: AUTH/non-loopback (next slices), mailbox writes, full-message / body-part /
multi-item / ranged FETCH.
