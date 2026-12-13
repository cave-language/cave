# ADR 0064 — Library-enforced TLS boundary for the SMTP envelope

Status: adopted. Moves the "TLS before any envelope or message data" guarantee from
the `smtp-send` CLI flow into the `smtp` library itself, so no caller of the Quarry can
transmit `MAIL FROM`, `RCPT TO`, or message data over a plaintext session.

## Context

ADR 0062/0063 give the CLI two TLS modes. The CLI's *flow* enforces TLS — implicit
mode upgrades before the envelope, and STARTTLS mode aborts (via `?`) on a failed or
missing upgrade before reaching `mail_from`. But that is a property of the app's call
sequence, not of the library. An ordinary Cave program using the `smtp` Quarry directly
could call `mail_from`/`rcpt_to`/`send_data` on a plaintext `Session` (one from
`connect_plaintext`, before `starttls`, or after a `starttls` whose error it ignored)
and leak the envelope and body in the clear. A security boundary should hold at the
library API, not only in one consumer.

## Decision

`mail_from`, `rcpt_to`, and `send_data` each check `encrypted(s)` (`s.tls != 0`) first
and return the new `SmtpError::NotEncrypted` **without touching the socket** when the
session is not TLS. `connect_implicit` sets `tls` during the handshake and a successful
`starttls` sets it on upgrade, so the guard passes exactly when the transport is
actually encrypted. The guard is defense in depth: it holds even if a caller ignores a
`starttls` failure and proceeds. `err_code(NotEncrypted) == 9`.

## Verification

`tls_smtp_library_refuses_envelope_without_tls` (e2e): a new `noupgrade` app mode
connects plaintext, greets, EHLOs, then calls the envelope commands directly on the
plaintext session. The library returns `NotEncrypted` (exit 9); the server — which
advertised and would accept STARTTLS — receives **EHLO but no `MAIL FROM`, `RCPT TO`,
or message body** (asserted from its command log and an empty capture file). The
existing implicit and STARTTLS deliveries are unchanged. 483 workspace tests.

## Consequences

The TLS-before-envelope guarantee is a property of the `smtp` Quarry's API, testable
without the CLI. The same `encrypted` seam is the natural hook for a future
"require-TLS vs allow-plaintext" policy if a plaintext mode is ever wanted (none is
today).

## Deferred

Unchanged from ADR 0063: opportunistic STARTTLS, AUTH, retries/queueing, multiple
recipients, DNS/non-loopback.
