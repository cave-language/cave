# ADR 0073 — Credential hardening: stdin as the password path, reject control chars

Status: adopted. Makes stdin the documented way to pass the `imap-check` password and
deprecates the positional password argument, and — in the library — rejects CR, LF, or
NUL in either `LOGIN` argument before the command is sent. This is the last IMAP change
before pausing IMAP feature work; the read-only workflow is documented.

## Context

ADR 0072 added stdin as a password input path but kept the positional password as the
primary documented form. A password in argv is world-readable, so the secure path should
be the documented one. Separately, `login` escaped only `"` and `\` for the IMAP quoted
string — but a quoted string also cannot contain CR, LF, or NUL. A credential carrying a
CR/LF would break the quoted string and could inject a second IMAP command (CRLF
injection); a NUL is likewise invalid. These must be refused, not escaped.

## Decision

- **stdin is the documented path.** The README and the app's help present `-` (read the
  password from stdin) as the way to authenticate; a literal positional password is
  marked DEPRECATED and now prints a one-line warning to stderr ("visible in the process
  list; use '-' to read it from stdin"). It still works, so fixtures and existing scripts
  are unaffected.
- **Reject control characters in the library.** `login` validates `user` and `pass` with
  `safe_credential` first and returns the new `BadCredential` (`err_code` 13) **without
  sending anything** if either contains byte 13 (CR), 10 (LF), or 0 (NUL). Validation is
  in the library (`login`), so every consumer is protected, not just the CLI.

## Verification

- `imap_login_rejects_control_chars_in_credentials` (e2e): a password with a CR (via
  stdin), a NUL (via stdin), and an LF (embedded in the positional argument — argv can
  hold an LF) each yield exit 13, and the fixture's **command log shows the server
  received no LOGIN** (indeed no command). The log records only command words, never
  arguments.
- `imap_login_accepts_special_characters_in_password` (e2e): a valid password containing
  a `"` and a `\`, supplied on stdin, is escaped correctly and authenticates (exit 0,
  metadata returned), and the command log shows `LOGIN` was sent and accepted.
- 510 workspace tests. (The real-account read-only compatibility check stands from ADR
  0072; the live inbox is empty, so `UID FETCH` remains fixture-verified.)

## Consequences

The documented authentication path keeps the password out of argv, and a malformed
credential can never reach the wire as part of a `LOGIN` command. With this, the read-only
IMAP client — resolve, verify TLS, authenticate (or preauth), CAPABILITY / EXAMINE / UID
FETCH a header — is complete and documented, and **IMAP feature work is paused** here.

## Deferred (IMAP, paused)

`AUTHENTICATE`/SASL and `LOGINDISABLED`; mailbox writes; full-message / body-part /
multi-item / ranged FETCH; a terminal password prompt and credential stores;
non-blocking resolution. These resume when IMAP work is picked up again.
