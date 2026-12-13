# ADR 0062 — Cave-native SMTP client (implicit TLS)

Status: adopted. Scope: a Cave-native SMTP client Quarry that delivers one message
over IMPLICIT TLS (the connection is TLS from the first byte). The transport —
TCP connect, client-side TLS verification, and deadline handling — lives in `std`;
the SMTP command/reply dialogue, reply parsing, and DATA framing live in Cave.
Authentication, retries, queueing, and STARTTLS are deferred.

## Context

Granite (server) runs over TLS with per-phase absolute deadlines (ADRs 0060/0061).
The flagship workload needs a mail CLIENT. Implicit TLS first keeps the transport and
SMTP behavior testable before STARTTLS adds an in-band upgrade. The client is a real
consumer of the TLS transport and the first Cave package that speaks a request/reply
line protocol.

## Decision

### `std` additions (transport)

- `net::connect_loopback(port)` — a loopback TCP connect (re-added; the SMTP client is
  its first user now).
- `tls::client_ctx(ca_path)` — a client context with peer verification; `ca_path`
  empty uses the system trust store, else loads that PEM CA.
- `tls::connect_tls(ctx, fd, hostname, timeout_ms)` — the client handshake, verifying
  the certificate chain AND that it matches `hostname` (also sent as SNI), bounded by
  one absolute deadline. It returns distinct codes: `-3` hostname mismatch, `-2` other
  certificate failure, `-4` handshake failure (including the deadline). Verification
  happens during the handshake (`SSL_VERIFY_PEER` + `SSL_set1_host`), so a bad chain or
  wrong name fails the connect.
- The record I/O (`cave_tls_recv`/`cave_tls_send`) and their absolute deadlines are
  the same as the server's (ADR 0061); the client declares them like Granite does.

### `smtp` Quarry (Cave)

`packages/smtp` holds a `Session` and the dialogue: `connect` (TCP + TLS +
verification, mapping the TLS codes to `CertUntrusted`/`HostMismatch`/`Connect`),
`greet` (read `220`), `ehlo`, `mail_from`, `rcpt_to`, `send_data`, `quit`. Replies are
read line by line over TLS into a carry buffer and parsed for the 3-digit code, with
**multiline replies** consumed (`code-text` continuation lines until a final
`code<SP>text`). A read that does not complete within the deadline is `Timeout`. DATA
framing is pure Cave: normalize line endings to CRLF, **dot-stuff** a line beginning
with `.`, and append the `.CRLF` terminator. Errors are typed (`SmtpError`), with a
small `err_code` for diagnostics. First consumer: `packages/smtp/app` (`smtp-send`),
which reads a message file and runs one delivery, exiting 0 or the error code.

## Verification

Through Quarry, against an isolated local implicit-TLS SMTP server that captures the
message (e2e tests, gated on cc + libssl + python3):

- **One verified delivery, exact message**
  (`tls_smtp_delivers_exact_message`): connect (cert trusted, hostname matched), EHLO
  with a **multiline** reply, MAIL FROM, RCPT TO, DATA, QUIT — and the server receives
  the **exact message after removing SMTP framing** (un-dot-stuffed, terminator
  stripped; CRLF endings and a `.`-leading line round-trip byte for byte).
- **Untrusted certificate** (`tls_smtp_rejects_untrusted_certificate`): an empty CA
  (system store) rejects the self-signed cert — `CertUntrusted`.
- **Hostname mismatch** (`tls_smtp_rejects_hostname_mismatch`): the cert is trusted but
  does not match the expected hostname — `HostMismatch`.
- **Stalled reply** (`tls_smtp_times_out_on_stalled_reply`): a server that greets then
  never replies to EHLO hits the client's absolute deadline — `Timeout`, within a
  bound (no hang).
- 477 workspace tests.

## Consequences

Cave has a working SMTP-over-TLS client built on the same verified transport as the
server, with framing and reply parsing in Cave. One delivery works end to end through
Quarry — the gate the task set before adding more.

## Deferred

STARTTLS (in-band upgrade); authentication (AUTH); retries, backoff, and durable
queueing; multiple recipients and pipelining; non-loopback / DNS-resolved hosts;
8BITMIME/SIZE and other capability-driven behavior; and BDAT/CHUNKING.
