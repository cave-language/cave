# ADR 0115 — CLI: a closed output pipe is a quiet exit 141, not a panic

**Status:** Adopted (2026-12-08).

## Context

A reviewer found that `cave analyze main.cave --inspect fs | head -3`
panicked: "failed printing to stdout: Broken pipe (os error 32)", with exit
101. Rust ignores SIGPIPE, so a write to a closed pipe returns EPIPE, and
`println!` panics on it.

Piping into `head` is how agents and people page long output. A panic
there breaks the owner's ruling that checking never crashes, and it looks
like a compiler fault.

## Decision

`main` installs a panic hook and runs `cli_main` under `catch_unwind`.
- **A panic whose message is std's "failed printing to stdout" or
  "failed printing to stderr" with "Broken pipe":**
  - the hook prints nothing;
  - the process exits with status **141**, the status a shell reports for
    a process ended by SIGPIPE (128 + 13), so pipelines see the usual
    status.
- **Every other panic** goes to the default hook and is re-raised, so it is
  unchanged (message, exit 101).
- **Safe Rust only.** The crate keeps `#![forbid(unsafe_code)]`: restoring
  the default SIGPIPE disposition would need `unsafe` or a new dependency.

## Limits

- **Matching on text.** The detection matches std's panic message text.
  If a future toolchain rewords it, the old behaviour (a panic) returns. The
  test would catch that.
- **What `cave run` covers.** The compiled program it runs is a separate
  process with its own SIGPIPE behaviour, so this covers only the compiler's
  own output.

## Verification

Test `closed_stdout_is_a_quiet_sigpipe_exit` runs `--inspect` on a
generated module whose listing is about 155 KB, over twice a 64 KiB
pipe buffer, then closes the read end without reading. It asserts exit 141
and no "panicked" on stderr.
- **Why it is deterministic.** The child blocks on the full pipe, so it
  sees EPIPE whenever the read end closes. A first version used
  `--inspect std` (873 bytes), which could finish before the close and exit
  0 (review of 50c7551).
- **A manual check.** With the reader waiting one second before closing,
  the exit is still 141.
