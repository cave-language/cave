# ADR 0066 — Typed EXAMINE mailbox metadata and a whole-response deadline

Status: adopted. Extends the read-only IMAP client (ADR 0065): `EXAMINE` now returns
typed mailbox summary metadata — `EXISTS`, `UIDVALIDITY`, `UIDNEXT` — each
present-or-absent, parsed only from a successful reply. It also fixes the reply
deadline to cover a **whole command response** rather than renewing per line.
Authentication, mailbox writes, and message retrieval remain deferred.

## Context

ADR 0065's `examine` returned only a status code. A mailbox summary needs the message
count and the UID anchors. Three things make this more than string-scraping:

1. **Presence vs value.** A server need not advertise every field, and an empty mailbox
   has `EXISTS 0`. "Absent" must be distinct from `0`.
2. **Trust ordering.** Untagged (`*`) data lines arrive *before* the tagged completion.
   Metadata must be returned only after the matching tagged `OK` — a tagged `NO`/`BAD`
   means the command failed and any fields seen are void.
3. **Deadline scope.** ADR 0065's reader passed `s.timeout` to each `cave_tls_recv`, so
   every received line reset the budget. A server that trickles one line just under the
   timeout, forever, would never trip it — the per-op budget is not a whole-response
   deadline.

## Decision

### Whole-response deadline

`cave_tls_now_ms` (the TLS shim's monotonic clock) is made non-static and declared in
Cave. A command computes **one** absolute deadline (`now + s.timeout`) when it starts
reading, and `read_line` passes the *remaining* time (`deadline - now`) into each
`cave_tls_recv`, failing with `Timeout` when it reaches zero. The budget therefore
shrinks across lines and is never renewed by progress on one line. This applies to the
greeting read and to every command response (CAPABILITY, EXAMINE, LOGOUT).

### Typed metadata

`examine` returns `Result<Mailbox, ImapError>`. `Mailbox` holds `has_exists`/`exists`,
`has_uidvalidity`/`uidvalidity`, `has_uidnext`/`uidnext` (accessed through `mailbox_*`
functions); numbers are IMAP 32-bit unsigned (`0..4294967295`). The reader scans each
untagged `* ` line for exactly the summary fields — `* <n> EXISTS`, `[UIDVALIDITY <n>]`,
`[UIDNEXT <n>]` — ignoring everything else (FLAGS, RECENT, PERMANENTFLAGS, …), so order
and interleaving do not matter. A recognized field whose number is malformed,
unterminated, or past `2^32-1` is rejected with `BadMetadata` (`err_code` 9). The
collected metadata is returned **only** on the matching tagged `OK`; a tagged `NO`/`BAD`
yields `Protocol` and no metadata.

The `imap-check` app gained the metadata as stdout — `EXISTS=<n|none>
UIDVALIDITY=<n|none> UIDNEXT=<n|none>` — and its usage exit moved to 10 (9 is now
`BadMetadata`).

## Verification

Against a mode-driven preauth server (e2e, gated on cc + libssl + python3):

- `imap_examine_returns_typed_metadata`: all three fields parsed (`EXISTS=3
  UIDVALIDITY=1 UIDNEXT=5`).
- `imap_examine_reports_missing_fields_explicitly`: only `EXISTS` sent → `EXISTS=5
  UIDVALIDITY=none UIDNEXT=none`.
- `imap_examine_handles_reordered_interleaved_metadata`: `UIDNEXT` before `EXISTS`, with
  FLAGS/RECENT/PERMANENTFLAGS interleaved → still `EXISTS=7 UIDVALIDITY=99 UIDNEXT=42`.
- `imap_examine_discards_metadata_on_tagged_no`: valid-looking fields then a tagged `NO`
  → `Protocol`, **no** metadata emitted.
- `imap_examine_rejects_bad_metadata_number`: a non-numeric `UIDVALIDITY` and an
  `EXISTS` past `2^32-1` → `BadMetadata`.
- `imap_examine_one_deadline_covers_whole_response`: a 600 ms budget against a server
  that trickles 3×300 ms ≈ 900 ms → `Timeout`, and the client returns well under the
  trickle total (the deadline was not renewed per line). A per-line budget would have
  completed.

493 workspace tests. The shim change (non-static clock) rebuilds the compiler; no Cave
compiler semantics change.

## Consequences

`EXAMINE` yields a typed, trustworthy mailbox summary, and the IMAP reader now has a
correct whole-response deadline — the right shape for later multi-line replies (`FETCH`,
`LIST`). The metadata reader is deliberately scoped to summary fields; a general
response-code/data parser is a later concern.

## Deferred

AUTH/credentials; mailbox writes; `FETCH`/`SEARCH`/`IDLE`/UID commands; the full set of
untagged responses and response codes (only EXISTS/UIDVALIDITY/UIDNEXT are typed here);
non-loopback/DNS.
