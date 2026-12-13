# smtp

A minimal SMTP client written entirely in Cave
([ADR 0062](../../docs/adr/0062-smtp-client.md),
[0063](../../docs/adr/0063-smtp-starttls.md)). It delivers one message over TLS in
either mode — **implicit TLS** (TLS from the first byte) or **required STARTTLS**
(connect plaintext, upgrade in-band, refuse to proceed unless the upgrade succeeds and
the peer verifies) — and does no authentication, retries, or queueing.

The transport lives in `std`: `net` does the TCP connect, and `tls` does the
client-side handshake, certificate **and hostname** verification, and the per-phase
absolute deadlines ([ADRs 0060/0061](../../docs/adr/0061-tls-absolute-deadlines.md)).
Everything SMTP — the command/reply dialogue, multiline reply parsing, and DATA
framing (CRLF line endings, dot-stuffing, the `.CRLF` terminator) — is in Cave, here.

## API (`src/smtp.cave`)

- `connect_implicit(port, ca_path, hostname, timeout_ms) -> Result<Session, SmtpError>`
  — connect to `127.0.0.1:port` over **implicit TLS**, verifying the server certificate
  against `ca_path` (empty = system trust store) and requiring it to match `hostname`.
  The handshake and every later read/write are bounded by `timeout_ms`. A whole
  reply (all its lines) must arrive within one `timeout_ms`, or it is `Timeout`;
  a reply line longer than 64 KiB, or a reply of more than 256 lines, is
  `Transport`. So a server that trickles bytes or never ends a reply cannot hold
  the client.
- `connect_plaintext(port, timeout_ms) -> Result<Session, SmtpError>` — connect
  **plaintext**, for a STARTTLS upgrade.
- `connect_plaintext_to(host, port, timeout_ms)` and
  `connect_implicit_to(host, port, ca_path, hostname, timeout_ms)` — the same, to
  any server by name or address ([ADR 0213](../../docs/adr/0213-smtp-connect-to.md),
  for owner review). The connect is bounded by `timeout_ms` (`Timeout` once it
  passes; `Connect` if the name does not resolve or the connection is refused). The
  DNS lookup is **not** bounded, and `timeout_ms` is not one overall budget:
  `connect_implicit_to` can spend it once connecting and again on the TLS handshake.
  The two functions above reach only 127.0.0.1.
- `starttls(&mut Session, ca_path, hostname, timeout_ms)` — send `STARTTLS` (require
  `220`), discard any buffered plaintext (RFC 3207), then upgrade the session to TLS
  verifying the certificate and hostname. After it the session's reads/writes are TLS.
  It does not check the capability itself: call `has_cap(&caps, "STARTTLS")` on the
  first `ehlo`'s capabilities first, and treat its absence as `NoStarttls`.
  Otherwise a server without STARTTLS answers with an error reply, and the result is
  `Protocol(502)` (or whatever code it sends).
- `greet(&mut Session)` — read the `220` greeting.
- `ehlo(&mut Session, domain, &mut caps)` — send `EHLO`, require `250`, and fill `caps`
  with the advertised capabilities; `has_cap(&caps, "STARTTLS")` tests for one.
- `mail_from(&mut Session, addr)` / `rcpt_to(&mut Session, addr)` — the envelope, each
  requiring `250`. **Each refuses (`NotEncrypted`, sending nothing) unless TLS is up.**
- `send_data(&mut Session, &msg)` — `DATA` (expect `354`), then the framed message
  (line endings normalized to CRLF, a `.`-leading line dot-stuffed, `.CRLF`
  terminator), then expect `250`. Every CR byte is dropped and each LF sent as CRLF,
  so a CR that is not followed by LF does not reach the server (SMTP does not allow
  a bare CR in message data). **Also refuses (`NotEncrypted`) unless TLS is up.**
- `rset(&mut Session)` — `RSET` (expect `250`): abort the current transaction, so
  after a rejected `rcpt_to` or `send_data` the next `mail_from` on the same session
  is accepted ([ADR 0215](../../docs/adr/0215-smtp-rset.md), for owner review).
  Only after a `Protocol(code)` rejection: after `Timeout` or `Transport` the
  session's state is unknown (a late reply could be read as `RSET`'s, or `RSET`
  land inside an unfinished message), so close it and connect again.
- `quit(&mut Session)` — `QUIT` (expect `221`). Then `close_session(&Session)`.
- `SmtpError` — `Connect`, `CertUntrusted`, `HostMismatch`, `Timeout`, `Transport`,
  `Protocol(code)`, `NoStarttls`, `NotEncrypted`, `BadArgument`; `err_code(e)` maps
  it to a small integer, the same 6 for every `Protocol(code)`. To get the server's
  reply code, match: `match e { Protocol(c) => { ... c ... } _ => { ... } }`. Reading a reply, `Timeout` means nothing arrived within
  `timeout_ms`, and `Transport` that the server closed the connection or the read
  failed otherwise ([ADR 0214](../../docs/adr/0214-smtp-read-errors.md), for owner
  review; both were `Timeout` before). A failed write is still `Timeout`.
  `ehlo` rejects a domain containing CR, LF or NUL, and
  `mail_from`/`rcpt_to` an address containing those or `<`/`>`, as `BadArgument`
  (10) before anything is sent, so an argument cannot smuggle in another command.
  This also refuses the rare quoted local part that contains `<` or `>`
  (`"a<b"@example.com`); the empty reverse-path `mail_from("")` (`MAIL FROM:<>`)
  is still accepted.

The **TLS-before-envelope** guarantee is enforced here in the library, not only in the
CLI flow: `mail_from`, `rcpt_to`, and `send_data` check that the session is encrypted
(`tls != 0`) and return `NotEncrypted` **without touching the socket** otherwise. So a
caller that connects plaintext and forgets to upgrade — or ignores a failed
`starttls` — still cannot leak the envelope or message body in the clear.
Struct fields are not private in Cave (ADR 0093, proposed), so a caller can build a
`Session` with a literal; one with a made-up nonzero `tls` stops the program on its
first command (exit 134, an invalid TLS handle), and nothing is sent in the clear.

## The `smtp-send` app

`app/` is `smtp-send <mode> <port> <ca> <hostname> <from> <to> <msgfile> [timeout_ms]`,
where `<mode>` is `implicit`, `starttls`, or `noupgrade` (a guard check: connect
plaintext and attempt the envelope without upgrading — the library refuses it): one
delivery of the contents of `<msgfile>`. Exit status is 0 on success, else the error
code (1 connect, 2 untrusted cert, 3 hostname mismatch, 4 timeout, 5 transport, 6
protocol, 8 STARTTLS not offered, 9 not encrypted; 7 usage).

```sh
# from packages/smtp (needs the cave compiler and quarry)
quarry build --compiler /path/to/cave --manifest app/quarry.manifest
./app/quarry-out implicit "$PORT" ca.pem mail.example.com from@a to@b message.eml
./app/quarry-out starttls "$PORT" ca.pem mail.example.com from@a to@b message.eml
```

## Verification

Against isolated local SMTP servers that capture the message
(`crates/cave-cli/tests/e2e.rs`): one implicit-TLS delivery runs EHLO (multiline reply)
/ MAIL FROM / RCPT TO / DATA / QUIT and the server receives the **exact message after
SMTP framing is removed** (un-dot-stuffed, terminator stripped, CRLF preserved); the
STARTTLS path upgrades a plaintext connection, re-EHLOs, and delivers the same exact
message; an untrusted certificate, a hostname mismatch, and a stalled handshake are
each rejected with their typed error without hanging; and in every STARTTLS failure
case (not offered, refused, stalled, cert/hostname) the server receives **no MAIL
FROM, RCPT TO, or message data**. A separate test drives the library directly (the
`noupgrade` app mode) to confirm the **library itself** refuses the envelope on a
plaintext session (`NotEncrypted`, exit 9) — the server again sees no MAIL FROM, RCPT
TO, or body — so the guarantee does not depend on the CLI's flow.

## Limits

Implicit TLS or **required** STARTTLS (no opportunistic/best-effort mode); no
authentication, retries, backoff, or durable queueing; one recipient, no pipelining;
loopback (no DNS resolution); capability replies beyond STARTTLS (SIZE/8BITMIME) are
parsed but not acted on. These are later slices; the verified transport and framing
build toward them.
