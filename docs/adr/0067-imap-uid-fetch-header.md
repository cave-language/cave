# ADR 0067 — Read-only UID FETCH of a bounded header block

Status: adopted. Adds one read-only message-retrieval operation to the IMAP client
(ADR 0065/0066): `uid_fetch_header` fetches a bounded header block for a known UID with
`UID FETCH <uid> BODY.PEEK[HEADER]`, parsing the `{N}` literal by its declared byte
length and returning it only after the matching tagged `OK`. Authentication, mailbox
writes, and full-message retrieval remain deferred.

## Context

Everything the client read before (greeting, CAPABILITY, EXAMINE) was line-framed: a
reply is CRLF-terminated text. A fetched header is not — IMAP delivers it as a
**literal**: the untagged line ends with `{N}`, then exactly `N` octets follow (headers
contain CRLFs, blank lines, lines that begin with `.` or end with `)`), then the rest of
the response resumes. Reading a literal by line framing is wrong; it must be read by the
declared byte count, and the octets that follow the literal (the trailing `)` and the
tagged completion) must be preserved, not dropped. `BODY.PEEK` (not `BODY`) keeps the
fetch read-only — it does not set `\Seen`.

## Decision

`uid_fetch_header(s, uid, max_bytes) -> Result<bytes, ImapError>` sends `UID FETCH <uid>
BODY.PEEK[HEADER]` and reads the response under one absolute deadline (ADR 0066):

- **Literal detection**: `literal_size(line)` returns the count when a line ends with a
  `{<digits>}` marker, `-1` when there is none, `-2` when it is malformed. A declared
  length greater than `max_bytes` is rejected as `ReplyTooLong` **before** the literal is
  read (so an oversized literal is never buffered).
- **Byte-length read**: `read_exact(s, out, n, deadline)` drains `s.carry` first, then
  receives more under the *remaining* budget, leaving any octets past `n` in `s.carry`
  for the next line read. The connection closing before `n` octets is a truncated
  literal → `Transport`; the deadline passing → `Timeout` (the two are told apart by the
  clock, since `cave_tls_recv` returns `<= 0` for both).
- **Trust ordering**: the header bytes are returned only on the matching tagged `OK`; a
  tagged `NO`/`BAD` yields `Protocol` and no bytes, even after a literal arrived. An
  `OK` with no literal (e.g. the UID does not exist) returns empty.

`imap-check` gained a `<uid>` argument (`0` = no fetch, keep the metadata path);
non-zero fetches the header and writes the raw bytes to stdout.

## Verification

Against a mode-driven preauth server (e2e, gated on cc + libssl + python3):

- `imap_fetch_reassembles_split_literal`: a literal split across two reads with a gap is
  reassembled to the **exact** 85-byte header (CRLFs, a `)` line, a `.` line preserved).
- `imap_fetch_literal_and_completion_in_one_read`: the whole reply in one write — the
  literal is drained by length and the trailing `)` + tagged line (left in the carry
  buffer) are read correctly.
- `imap_fetch_rejects_oversized_literal`: a declared `{99999999}` past the 64 KiB bound →
  `ReplyTooLong`, before reading.
- `imap_fetch_rejects_truncated_literal`: a declared length then fewer octets then close
  → `Transport`.
- `imap_fetch_discards_header_on_tagged_failure`: a valid literal then a tagged `NO` →
  `Protocol`, no bytes emitted.
- `imap_fetch_one_deadline_covers_literal`: a literal trickled in thirds (≈900 ms) against
  a 600 ms budget → `Timeout`, returning under the trickle total (the deadline covers the
  literal read and is not renewed per chunk).

499 workspace tests. The implementation was additionally cross-checked against a real
Dovecot server (Mail-in-a-Box): its `UID FETCH BODY.PEEK[HEADER]` reply is
`* 1 FETCH (UID 1 BODY[HEADER] {104}` + 104 octets + `)` + tagged `OK` — the exact shape
this reader parses — and its EXAMINE `UIDVALIDITY 1795802070` exercised the 32-bit
unsigned range. (The real server is `* OK`, not `* PREAUTH`, so the preauth+loopback
client cannot drive it until LOGIN and non-loopback land; the probe message was removed
afterward.)

## Consequences

The IMAP client can retrieve a bounded piece of a message, with correct literal framing
and one whole-response deadline — the groundwork for richer FETCH (BODY parts, multiple
items, ranges). The reader captures a single literal; multi-literal and structured FETCH
responses are a later concern.

## Deferred

AUTH/credentials (so a real server cannot be driven yet) and non-loopback/DNS; mailbox
writes; full-message / body-part / multi-item / ranged FETCH; typed parsing of the FETCH
response envelope beyond the header bytes.
