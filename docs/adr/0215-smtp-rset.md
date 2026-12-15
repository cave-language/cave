# ADR 0215: `smtp::rset`

Status: Adopted by the owner on 2026-12-12 as reviewed (proposed
2026-12-11). Implemented, and in 0.1.0-beta.1. An additive Quarry API in
`packages/smtp`.

## Context

After a rejected `RCPT TO` or a rejected message, the server's mail
transaction stays open, and a strict server answers the next `MAIL FROM`
with 503. The package had no `RSET`, so a session could not send another
message after a rejection: a caller had to open a new connection. In
beta journey 19 (`mailmerge`) both models, and the assessor, opened one
connection per recipient. That is fine for a few messages, but bulk
sending, the owner's domain, reuses connections.

## Decision

`rset(s: &mut Session) -> Result<i32, SmtpError>` sends `RSET` and
requires `250` (any other reply is `Protocol(code)`). It carries no
envelope data, so, unlike `mail_from`, it is allowed before TLS is up.

It is documented for use after a `Protocol(code)` rejection only. After
`Timeout` or `Transport` the session's position in the dialogue is
unknown: a late reply to the timed-out command would be read as
`RSET`'s, and after a timed-out data write `RSET` would be sent inside
the message body, so the caller closes the session instead (review AS).

## Evidence

- `crates/cave-cli/tests/smtp_rset.rs`: `RSET` is sent as one line; a 250
  is `Ok(250)` and a 502 is `Protocol(502)`.
- Outside the repository, the assessor changed the journey 19 reference
  to send every message on one STARTTLS session, calling `rset` after a
  rejection. Against the held-out grader's strict server it passed 39/39
  with one connection for the mixed list, where the reference uses eight.
  Without the `rset` call, every message after the first rejection got
  503 and two checks failed.
