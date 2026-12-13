# ADR 0065 — Read-only IMAP client over implicit TLS

Status: adopted. Adds `imap`, a second mail-protocol Quarry, to exercise the shared TLS
transport with a different wire protocol. This first slice is **read-only** and
**preauthenticated**: connect over implicit TLS, require a `* PREAUTH` greeting, and run
`CAPABILITY`, `EXAMINE`, and `LOGOUT`. Authentication, mailbox writes, and message
fetching are deferred.

## Context

The SMTP client (ADR 0062/0063) proved the `std` TLS transport — TCP connect, client
handshake with certificate+hostname verification, and absolute per-op deadlines — for
one protocol. A second protocol over the same transport is worth having both for its own
sake (IMAP is central to the email domain) and as evidence the transport is genuinely
protocol-neutral. IMAP differs from SMTP in shape: it is **tagged** (each client command
carries a tag; the server's matching tagged line completes it, possibly after several
untagged `*` data lines) rather than SMTP's numeric reply codes. Keeping this slice
read-only and preauthenticated lets it land without credential handling or any command
that changes server state.

## Decision

A new package `packages/imap` (`src/imap.cave` + an `imap-check` app), independent of
`smtp`, reusing only `std`'s `net` and `tls`:

- **Transport**: `Session { fd, tls, timeout, carry, tagnum }`; reads/writes go through
  the TLS record layer (ADR 0060/0061) bounded by one absolute deadline. This is the
  same transport the SMTP client uses; IMAP is implicit-TLS only, so (unlike SMTP's
  STARTTLS) `tls` is always set and there is no plaintext dispatch.
- **Preauth**: `connect_implicit` reads the greeting and requires `* PREAUTH`; a
  non-PREAUTH `* OK` greeting (login required) is `NotPreauth` — this slice does no AUTH.
- **Tagged dialogue**: each command gets a per-session tag (`A1`, `A2`, …). The reply
  reader consumes untagged (`*`) and continuation (`+`) lines until **the line tagged
  with that command's tag** — matched by the tag followed by a space, so `A1` does not
  match `A10` — then requires the status to be `OK` (`NO`/`BAD` → `Protocol`).
- **Bounded replies**: each line is capped (64 KiB) and each response is capped (256
  lines), so a misbehaving server cannot make the client read forever.
- **Commands**: `capability`, `examine` (read-only mailbox open — never `\Seen`, never
  expunge, so `EXAMINE` rather than `SELECT`), `logout`. `ImapError` →
  `err_code` 1 Connect / 2 CertUntrusted / 3 HostMismatch / 4 Timeout / 5 Transport /
  6 Protocol / 7 ReplyTooLong / 8 NotPreauth.

## Verification

Against an isolated local preauthenticated IMAP server (e2e, gated on cc + libssl +
python3):

- `imap_examines_preauth_mailbox`: trusted TLS, `* PREAUTH` greeting, then CAPABILITY,
  EXAMINE (reading past several untagged responses to the tagged completion), and
  LOGOUT — each matched to its own tag.
- `imap_times_out_on_stalled_reply`: greeting then no reply → `Timeout`, within a bound
  (no hang).
- `imap_rejects_non_preauth_greeting`: a `* OK` greeting → `NotPreauth`, no commands
  run.
- `imap_rejects_untrusted_certificate_or_hostname`: a bad CA → `CertUntrusted`; a wrong
  hostname → `HostMismatch`, each before any IMAP command — the shared TLS transport
  verifies the peer for this second protocol too.

487 workspace tests. No new diagnostic codes (no compiler change; this is a Quarry).

## Consequences

The `std` TLS transport now carries two independent mail protocols, with the
protocol-specific framing (SMTP numeric replies vs IMAP tagged completions) living in
each Quarry. The tagged-dialogue + bounded-reply reader is the foundation for later IMAP
slices.

## Deferred

`LOGIN`/`AUTHENTICATE` and credential handling; mailbox writes (`SELECT` for write,
`STORE`, `EXPUNGE`, `APPEND`); `FETCH`/`SEARCH`/`IDLE`/UID commands; parsing CAPABILITY
and EXAMINE untagged data into typed values; non-loopback/DNS.
