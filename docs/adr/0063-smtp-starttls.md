# ADR 0063 — Required STARTTLS for the SMTP client

Status: adopted. Adds a second TLS mode to the SMTP client (ADR 0062): **required
STARTTLS** — connect in plaintext, upgrade to TLS in-band, and refuse to proceed
unless the upgrade succeeds and the peer verifies. Implicit TLS stays available.
AUTH, retries, and queueing remain deferred.

## Context

Implicit TLS (ADR 0062) is TLS from the first byte. Most submission/relay servers use
STARTTLS: a plaintext greeting and EHLO, then an in-band upgrade. "Required" means the
client treats TLS as mandatory — it must see the `STARTTLS` capability, the upgrade
must succeed, and the certificate and hostname must verify, or it aborts **before**
sending any envelope or message. The new wrinkle for the transport is that one session
is plaintext for its first few lines and TLS afterward.

## Decision

### Session dispatches on the transport

`Session` now holds `{ fd, tls, timeout, carry }` with `tls == 0` meaning plaintext.
Reads and writes dispatch on it — plaintext over `net` (with the socket timeout), else
the TLS record layer (ADR 0061) — so the same `Session` carries the plaintext STARTTLS
dialogue and the upgraded TLS dialogue. This is the same seam Granite uses for its
`Conn`; here it also flips mid-session.

### Upgrade policy in Cave

- `connect_plaintext(port, timeout)` opens a plaintext session (`tls == 0`).
- The client reads the greeting, sends `EHLO`, and `ehlo` now returns the advertised
  **capabilities**; the consumer requires `STARTTLS` via `has_cap` (keyword match),
  failing with `NoStarttls` if it is absent.
- `starttls(s, ca, host, timeout)` sends `STARTTLS` (requiring `220`; a refusal is
  `Protocol`), **discards any buffered plaintext** (RFC 3207, against a
  plaintext-injection attack), then performs the client handshake over the same socket
  with certificate+hostname verification under one absolute deadline (reusing
  `tls::connect_tls`), and sets `s.tls` on success. The handshake deadline is now a
  distinct `connect_tls` code (`-5`), surfaced as `Timeout`.
- After the upgrade the client sends `EHLO` **again** and uses the capabilities
  advertised over TLS, then MAIL FROM / RCPT TO / DATA / QUIT.

The deadline-aware transport stays in `std`; the upgrade policy — require the
capability, upgrade, re-EHLO, abort on any failure — is in Cave. The `smtp-send` app
gained a leading `<mode>` argument (`implicit` | `starttls`).

## Verification

Through Quarry, against a mode-driven local STARTTLS server that logs every command it
receives (e2e tests, gated on cc + libssl + python3):

- **Upgrade and deliver** (`tls_smtp_starttls_upgrades_and_delivers`): plaintext greet,
  EHLO, require + perform STARTTLS (cert + hostname verified), EHLO again over TLS,
  deliver the **exact message**.
- **Not offered** (`..._aborts_when_not_offered`): an EHLO reply without `STARTTLS` →
  `NoStarttls`.
- **Refused** (`..._aborts_when_rejected`): a `454` to the STARTTLS command →
  `Protocol`.
- **Stalled handshake** (`..._aborts_on_stalled_handshake`): `220` then no handshake →
  `Timeout`, within a bound (no hang).
- **Certificate / hostname failure** (`..._aborts_on_certificate_or_hostname_failure`):
  a bad CA → `CertUntrusted`; a wrong hostname → `HostMismatch`.
- In **every failure case** the test asserts the server received **no `MAIL FROM`,
  `RCPT TO`, or message data** (from its command log). Implicit-TLS delivery is
  unchanged. 482 workspace tests.

## Consequences

The SMTP client speaks both implicit TLS and required STARTTLS over the same verified,
deadline-bounded transport, with the "require TLS, else abort before the envelope"
policy in Cave. The `Session` transport seam (plaintext ↔ TLS mid-stream) is reusable
for other upgrade protocols (e.g. IMAP STARTTLS later).

## Deferred

Opportunistic (best-effort) STARTTLS; AUTH; retries/backoff/durable queueing; multiple
recipients and pipelining; DNS/non-loopback; and capability-driven behavior beyond the
STARTTLS requirement.
