# imap

A minimal, **read-only** IMAP client written entirely in Cave
([ADR 0065](../../docs/adr/0065-imap-client.md),
[0066](../../docs/adr/0066-imap-examine-metadata.md),
[0067](../../docs/adr/0067-imap-uid-fetch-header.md),
[0069](../../docs/adr/0069-net-connect-host.md),
[0070](../../docs/adr/0070-imap-authenticated-readonly.md),
[0071](../../docs/adr/0071-imap-fetch-uid-after-literal.md),
[0072](../../docs/adr/0072-imap-check-password-stdin.md),
[0073](../../docs/adr/0073-imap-credential-hardening.md)). It resolves and connects to a
server over **implicit TLS** — a **preauthenticated** server, or one that greets `* OK` and
requires `LOGIN` — and runs `CAPABILITY`, `EXAMINE` (open a mailbox read-only, returning
typed summary metadata), a bounded `UID FETCH … BODY.PEEK[HEADER]`, and `LOGOUT`. Mailbox
writes and full-message retrieval are deferred.

It exercises the **same shared TLS transport** as the SMTP client (ADR 0062/0063):
`net` does the TCP connect, and `tls` does the client-side handshake, certificate
**and hostname** verification, and the per-op absolute deadlines
([ADRs 0060/0061](../../docs/adr/0061-tls-absolute-deadlines.md)). Everything IMAP —
the tagged command dialogue, matching each command to its tagged completion, and the
bounded reply reader — is in Cave, here.

## Status: read-only workflow complete (IMAP work paused)

The read-only workflow is complete and is the intended use:

1. **Resolve + connect + verify TLS** — `connect_implicit` (preauth) or `connect_auth`
   (`* OK`) resolves the hostname, connects over implicit TLS, and verifies the server
   certificate and hostname (against a PEM CA or the system trust store).
2. **Authenticate** (for an `* OK` server) — `login(user, pass)`, with the password read
   from **stdin** so it never enters the process arguments. A preauth server skips this.
3. **Read** — `capability`, `examine` (typed `EXISTS`/`UIDVALIDITY`/`UIDNEXT`), and a
   bounded `uid_fetch_header(uid)` (a single message's header by UID), then `logout`.

Nothing in this client changes server state (`EXAMINE`, `BODY.PEEK`, no writes). Further
IMAP features — authentication beyond `LOGIN`, mailbox writes, and full-message or
multi-item FETCH — are **paused**; see *Limits* and the per-feature ADRs.

## API (`src/imap.cave`)

- `connect_implicit(port, ca_path, hostname, timeout_ms) -> Result<Session, ImapError>`
  — resolve `hostname` (a numeric address, `localhost`, or a DNS name) and connect to it
  on `port` over implicit TLS, verifying the server certificate against `ca_path` (empty =
  system trust store) and requiring it to match that same `hostname`, then read the
  greeting and require it to be `* PREAUTH` (no authentication). The handshake and every
  later read/write are bounded by `timeout_ms`.
- `connect_auth(port, ca_path, hostname, timeout_ms) -> Result<Session, ImapError>` — the
  same, but for a server that requires authentication: the greeting must be `* OK` (or
  `* PREAUTH`). Follow an `* OK` greeting with `login`.
- `login(&mut Session, user, pass) -> Result<i32, ImapError>` — `LOGIN <user> <pass>`
  (both sent as IMAP quoted strings — `"` and `\` are escaped), requiring a tagged `OK`.
  A `user`/`pass` containing **CR, LF, or NUL is rejected as `BadCredential` and nothing
  is sent** (a quoted string cannot hold those; allowing them would risk CRLF command
  injection). A server-rejected credential is `AuthFailed`. Credentials travel only inside
  the verified TLS channel and are never logged.
- `capability(&mut Session)` — `CAPABILITY`, require an `OK` completion.
- `examine(&mut Session, mailbox) -> Result<Mailbox, ImapError>` — `EXAMINE <mailbox>`,
  which opens the mailbox **read-only** (never sets `\Seen` or expunges), and returns
  typed summary metadata on the tagged `OK`.
- `uid_fetch_header(&mut Session, uid, max_bytes) -> Result<bytes, ImapError>` —
  `UID FETCH <uid> (UID BODY.PEEK[HEADER])` (`BODY.PEEK` so it is read-only — no `\Seen`;
  `UID` requested so each record names its message). Returns the header bytes **only after
  the matching tagged `OK` and only from the `FETCH` record whose `UID` equals `uid`** —
  the `OK` confirms completion, the `UID` confirms ownership. A completed command that
  never names the UID is `NoMatch`. See *FETCH literals* below.
- `logout(&mut Session)` — `LOGOUT` (the server also sends `* BYE`), require `OK`. Then
  `close_session(&Session)`.
- `Mailbox` — `EXISTS`, `UIDVALIDITY`, `UIDNEXT`, each **present-or-absent** (read with
  `mailbox_has_exists`/`mailbox_exists`, etc.). A `has_*` of `false` means the reply did
  not carry that field — distinct from a value of `0`. Numbers are IMAP 32-bit unsigned.
- `ImapError` — `Connect`, `CertUntrusted`, `HostMismatch`, `Timeout`, `Transport`,
  `Protocol`, `ReplyTooLong`, `NotPreauth`, `BadMetadata`, `NoMatch`, `AuthFailed`,
  `BadCredential`, `BadMailbox`; `err_code(e)` maps it to a small integer.
  `examine` rejects a mailbox name containing CR, LF or NUL as `BadMailbox` (14)
  and sends nothing, so a name cannot smuggle in another command.

Each command gets a unique per-session tag (`A1`, `A2`, …). The reply reader consumes
untagged (`*`) and continuation (`+`) lines until **the line tagged with that command's
tag** (matched by the tag followed by a space, so `A1` never matches `A10`), then
requires its status to be `OK`. Replies are bounded: each line is capped at 64 KiB and
each response at 256 lines, so a server cannot make the client read forever.

**EXAMINE metadata.** The reader scans each untagged `* ` line for exactly the summary
fields — `* <n> EXISTS`, `[UIDVALIDITY <n>]`, `[UIDNEXT <n>]` — and ignores everything
else, so field order and interleaved unrelated replies do not matter. A recognized field
whose number is malformed, unterminated, or past `2^32-1` is rejected (`BadMetadata`).
The metadata is returned **only after the matching tagged `OK`**: a tagged `NO`/`BAD`
yields `Protocol` and no metadata, even if valid-looking fields preceded it.

**One deadline per response.** `timeout_ms` is the budget for a *whole* command
response, not a per-line timeout: the client anchors one absolute deadline when a command
starts reading and spends the remaining time across all its lines (and across a literal's
octets), so a server that trickles bytes cannot renew the budget and keep the client
reading indefinitely.

**FETCH literals.** A fetched header is an IMAP *literal*, not line-framed: the untagged
line ends with `{N}` and exactly `N` octets follow — headers contain CRLFs, blank lines,
and lines that begin with `.` or end with `)`, so line framing cannot be used. The reader
reads the literal by its declared byte count, keeps any octets after it in the carry
buffer for the rest of the response, and bounds the declared length to `max_bytes` (a
larger literal is `ReplyTooLong`, rejected before it is read). A literal that ends early
(the connection closes) is `Transport`; the deadline passing is `Timeout`. The fetch asks
for `UID` explicitly (`(UID BODY.PEEK[HEADER])`). Each untagged `FETCH` record is read **in
full** — its header literal is held until the record is complete — and the `UID` is read
from the whole record's structure (every line, minus literal octets), so it is matched
whether it appears **before or after** the literal. A record for a different UID is
discarded (its literal still read, to stay byte-aligned), so the bytes returned are
provably the requested message's; a completed command that never names the UID is
`NoMatch`. This matches real servers: against Dovecot,
`UID FETCH <uid> (UID BODY.PEEK[HEADER])` returns `* 1 FETCH (UID 1 BODY[HEADER] {104}` +
104 octets + `)` + the tagged `OK`.

## The `imap-check` app

`app/` is `imap-check <port> <ca> <hostname> <mailbox> <uid> [timeout_ms] [user] [pass]`:
resolve+connect, and — with a non-empty `<user>` — accept an `* OK` greeting and `LOGIN`
(else require `* PREAUTH`); then CAPABILITY and EXAMINE `<mailbox>`. A `<pass>` of `-`
reads the password from **stdin** (one line) so it never appears in the process's argument
list — this is the recommended way. Passing a literal password argument is **deprecated**
(it is visible in the process list) and prints a warning. If `<uid>` is `0`,
LOGOUT and print the mailbox summary to stdout as one line —
`EXISTS=<n|none> UIDVALIDITY=<n|none> UIDNEXT=<n|none>`. Otherwise
`UID FETCH <uid> (UID BODY.PEEK[HEADER])` (bounded to 64 KiB), LOGOUT, and write the raw
header bytes to stdout. Exit status is 0 on success, else the error code (1 connect, 2
untrusted cert, 3 hostname mismatch, 4 timeout, 5 transport, 6 protocol, 7 reply too long,
8 not preauthenticated, 9 bad metadata, 10 no FETCH record named the UID, 12 auth failed,
13 credential contained CR/LF/NUL; 11 usage).

```sh
# from packages/imap (needs the cave compiler and quarry)
quarry build --compiler /path/to/cave --manifest app/quarry.manifest
# preauthenticated fixture
./app/quarry-out "$PORT" ca.pem localhost INBOX 0
# a real server (system trust store), password on stdin (`-`, not in argv)
printf '%s\n' "$PW" | ./app/quarry-out 993 "" imap.example.com INBOX 0  5000 user@example.com -
printf '%s\n' "$PW" | ./app/quarry-out 993 "" imap.example.com INBOX 42 5000 user@example.com -
```

## Verification

Against an isolated local preauthenticated IMAP server
(`crates/cave-cli/tests/e2e.rs`, gated on a C compiler + libssl + python3): the happy
path connects over trusted TLS, requires the `* PREAUTH` greeting, and runs CAPABILITY,
EXAMINE (reading past several untagged responses to the tagged completion), and LOGOUT,
each matched to its own tag; a stalled server (greeting, then no reply) hits the
client's absolute deadline rather than hanging; a non-PREAUTH `* OK` greeting is
refused (`NotPreauth`, no commands run); and an untrusted certificate and a hostname
mismatch are each rejected before any IMAP command — proving the shared TLS transport
verifies the peer for this second protocol too.

For the EXAMINE metadata (ADR 0066): typed `EXISTS`/`UIDVALIDITY`/`UIDNEXT` are parsed
from a normal reply; a reply missing a field reports it as `none`; reordered metadata
with unrelated untagged replies interleaved is collected correctly; a tagged `NO` after
valid-looking metadata yields `Protocol` with no metadata emitted; a malformed or
out-of-range number yields `BadMetadata`; and a server that trickles lines spaced to
exceed the budget trips the single whole-response deadline rather than renewing it per
line.

For UID FETCH (ADR 0067): a literal split across reads is reassembled to the exact bytes;
a literal followed by the tagged completion in one read keeps the trailing bytes in the
carry buffer; a declared length past the bound is rejected (`ReplyTooLong`) before
reading; a truncated literal (short, then close) is `Transport`; a tagged `NO` after a
valid literal yields `Protocol` with no bytes; and a literal trickled past the budget
trips the single whole-response deadline. An unrelated `FETCH` record (a different UID)
before the requested one is skipped and only the requested UID's bytes returned; a
completed command that never names the requested UID reports `NoMatch`. The reply shape
was also cross-checked against a real Dovecot server.

## Limits

Implicit TLS only; authentication is plaintext `LOGIN` within TLS (no `AUTHENTICATE`/SASL,
no `LOGINDISABLED` handling); the password can be passed as an argument or, with `-`, read
from stdin so it stays out of the process's argument list; no mailbox writes; `EXAMINE` returns the
`EXISTS`/`UIDVALIDITY`/`UIDNEXT` summary, and `UID FETCH` retrieves only a single
`BODY.PEEK[HEADER]` literal (no body parts, multiple items, or ranges), with other untagged
responses and response codes not parsed into typed data. Name resolution is blocking. These
are later slices; the verified transport, tagged dialogue, and literal reader build toward
them.

Validated read-only against a real Dovecot server (resolve, implicit TLS against the system
trust store, `LOGIN`, `EXAMINE`).
