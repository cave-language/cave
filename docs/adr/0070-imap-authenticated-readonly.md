# ADR 0070 — Authenticated read-only IMAP access (LOGIN)

Status: adopted. Adds `LOGIN` so the IMAP client can authenticate to a server that
greets `* OK` (login required), then do its existing read-only work (CAPABILITY /
EXAMINE / UID FETCH). Combined with non-loopback connect (ADR 0069), the client can now
reach a real IMAP server read-only. Mailbox writes and full-message retrieval remain
deferred.

## Context

ADR 0065 required a `* PREAUTH` greeting and did no authentication, so only a
preauthenticated fixture could be driven. A real server greets `* OK` and requires
`LOGIN` (or `AUTHENTICATE`) before any mailbox command. This slice adds the minimal,
read-only-friendly case: plaintext `LOGIN <user> <pass>` over the already-verified TLS
channel (so credentials are only ever sent encrypted). `AUTHENTICATE`/SASL remains out
of scope.

## Decision

- **Greeting:** `connect_implicit` (require `* PREAUTH`) is unchanged. A new
  `connect_auth` shares the TLS dial and accepts an `* OK` (or `* PREAUTH`) greeting; a
  `* BYE`/other greeting is `Protocol`. The common connect+handshake is factored into an
  internal `dial`.
- **LOGIN:** `login(s, user, pass)` sends `LOGIN <user> <pass>` with both as IMAP quoted
  strings — `put_quoted` wraps in `"` and backslash-escapes `"` and `\`, so a password
  with those characters is transmitted correctly. A tagged `OK` succeeds; a tagged
  `NO`/`BAD` is the new `AuthFailed` (`err_code` 12), distinct from a generic `Protocol`.
  The password is never logged by the library.
- **App:** `imap-check` gained optional trailing `[user] [pass]` arguments. A non-empty
  `user` selects the authenticated path (`connect_auth` + `login`); omitted keeps the
  preauth path. Everything after login (CAPABILITY / EXAMINE / UID FETCH) is unchanged
  and read-only (`EXAMINE`, `BODY.PEEK`).

## Verification

Against an isolated `* OK` fixture that verifies credentials — the expected password
contains a `"` and a `\`, exercising the quoted-string escaping (e2e):

- `imap_authenticated_examine`: `* OK` greeting, LOGIN (escaped password), EXAMINE →
  typed metadata.
- `imap_authenticated_uid_fetch`: LOGIN then an authenticated `UID FETCH` → the exact
  header bytes.
- `imap_rejects_bad_credentials`: a wrong password → `AuthFailed` (12), no mailbox work.

505 workspace tests.

**Real-account compatibility check (read-only).** The Cave `imap-check` was run against a
real Mail-in-a-Box / Dovecot server (`box.theultr.com:993`) with the full stack —
DNS-resolved host (ADR 0069), implicit TLS verified against the **system trust store**
(empty CA), `* OK` greeting, `LOGIN`, `EXAMINE INBOX` — and returned
`EXISTS=0 UIDVALIDITY=1795802070 UIDNEXT=2`, exit 0. The mailbox was empty, so there was
no existing message to `UID FETCH`; read-only access was respected (nothing was
appended), so EXAMINE metadata is the read-only check. Credentials were passed to the
client only, never logged.

## Consequences

The IMAP client is now a working read-only client against real servers: resolve, verify
TLS, authenticate, and read mailbox metadata and message headers. `LOGIN` sends the
password in the clear *within TLS* — acceptable here, but a server advertising
`LOGINDISABLED` would reject it, and `AUTHENTICATE`/SASL and app-password flows are the
path to broader compatibility.

## Deferred

`AUTHENTICATE`/SASL (CRAM-MD5, XOAUTH2, …) and `LOGINDISABLED` handling; mailbox writes;
full-message / body-part / ranged FETCH; credential sources beyond CLI arguments (a
password on the command line is visible in the process list — fine for a test, not for
production).
