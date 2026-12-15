# ADR 0214: `smtp` tells a closed connection from a timeout

Status: Adopted by the owner on 2026-12-12 as reviewed (proposed
2026-12-11). Implemented, and in 0.1.0-beta.1. A behaviour change in
`packages/smtp`: one error variant where another was returned.

## Context

Every failed read of a server reply returned `SmtpError::Timeout`, whether
nothing arrived within the deadline, the server closed the connection, or
the read failed. `Transport` ("the connection closed or a record I/O error
occurred") was returned only for a malformed reply line. Per its report,
Sonnet found this in beta journey 19: "every read problem, including a
closed connection, is reported as `Timeout`, so the real cause is lost".
For a sender, the two mean different things: a server that drops the
connection after the greeting (overload, a block list) is not slow.

## Decision

Reading a reply uses the status forms of the two receives:
`net::recv_status` with `net::is_would_block` on a plaintext session, and
`tls::recv_tls_status` on a TLS one. Only "nothing arrived within the
timeout" is `Timeout`; a close (with or without a TLS close-notify), a
reset or any other read error is `Transport`. Writes are unchanged: a
failed write is still `Timeout`, because `tls::send_tls` does not tell
its failures apart.

A caller that matched `Timeout` for a dropped connection now gets
`Transport` (`err_code` 5 instead of 4). That is the reason for owner
review: it changes a result for the same server behaviour.

## Evidence

`crates/cave-cli/tests/smtp_connect_to.rs`: a plaintext server that
greets and then closes after `EHLO` gives `Transport` (5); one that greets
and then goes quiet gives `Timeout` (4) with a 400 ms budget. The
existing TLS tests (a stalled implicit-TLS server is `Timeout`) still pass.
Outside the repository, the assessor's journey 19 reference `mailmerge`
still passed its 39 held-out checks against the changed package.

Review AQ ran plaintext, implicit-TLS and STARTTLS servers that close
(with and without a TLS close-notify), reset, stall, or cut a reply off:
each close, reset and cut-off is `Transport` and each stall `Timeout`,
and replies sent one byte at a time still parse. A plaintext read
interrupted by a signal is now `Transport` (it was `Timeout`). The
timeout bounded each read, not a whole reply, as before.

**Since `8b95771` (audit CB, in the fourth release candidate):** the
timeout bounds a whole reply, all its lines together, and a reply line
over 64 KiB or a reply over 256 lines is `Transport`. A `timeout_ms` of 0
or less makes every reply `Timeout` at once. The `Timeout`/`Transport`
split above is unchanged.
