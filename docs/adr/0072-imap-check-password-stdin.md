# ADR 0072 — Password input via stdin for imap-check

Status: adopted. Gives `imap-check` a way to supply the LOGIN password that keeps it out
of the process's argument list: a `<pass>` argument of `-` reads the password from stdin.
The compatibility check against the real account was re-run read-only using this path.

## Context

ADR 0070 added authenticated access with `imap-check … <user> <pass>`, passing the
password as a command-line argument. A process's arguments are world-readable on a shared
host (`ps`, `/proc/<pid>/cmdline`), so a password there can leak. A credential needs an
input path that is not argv.

## Decision

A `<pass>` of `-` makes `imap-check` read the password from **stdin** — one line, up to
the first LF (a preceding CR is stripped, so a CRLF line works) — instead of the argument
list. The username stays an ordinary argument (less sensitive); only the password moves.
Reading uses `fs::read(0, …)` (std already exposes it); no new std surface. A literal
password argument still works, for the test fixtures.

Stdin was chosen over an environment variable: an env var is also outside argv but is
still readable via `/proc/<pid>/environ` and tends to be inherited by children, whereas a
piped stdin line is consumed once and not exposed. A password file would add a path to
manage and clean up. The library (`login`) already never logs the password; this closes
the remaining argv exposure in the CLI.

## Verification

- `imap_password_from_stdin_keeps_it_out_of_argv` (e2e): the app is spawned with the
  `<pass>` argument `-` and the password (containing `"` and `\`) written to its stdin;
  it authenticates and returns the mailbox metadata. The password is never in the argv the
  test builds.
- 508 workspace tests.

**Real-account compatibility check (read-only).** `imap-check` was run against
`box.theultr.com:993` with the password piped on stdin (argv carried only the username and
`-`): DNS resolve, implicit TLS against the system trust store, `* OK`, LOGIN, `EXAMINE
INBOX` → `EXISTS=0 UIDVALIDITY=1795802070 UIDNEXT=2`, exit 0. The mailbox was empty, so no
existing message to `UID FETCH`; read-only access was respected (nothing appended).

## Consequences

The documented way to authenticate against a real server no longer puts the password in
the argument list. This is a CLI affordance, not a credential store; broader credential
handling (keyrings, OAuth tokens) and `AUTHENTICATE`/SASL are out of scope.

## Deferred

Environment-variable and password-file inputs; prompting with terminal echo disabled;
credential stores; `AUTHENTICATE`/SASL (ADR 0070's deferred list).
