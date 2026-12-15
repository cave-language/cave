# ADR 0231: Name the signal that killed a program

- **Status:** Accepted by the owner 2026-12-13, for the next beta: the
  exit status is unchanged, `cave run` stays quiet on `SIGPIPE`, and
  `SIGSEGV`'s possible causes are listed without guessing which occurred.
  Not in 0.1.0-beta.1.
- **Date:** 2026-12-13

## Context

Recursion that exhausts the stack kills a Cave program with `SIGSEGV`
when it reaches the guard page (ADR 0224). `cave run` then exits 134, the
same status as a runtime trap, and prints nothing; `cave test` says
"killed by a signal". A person or an agent sees a silent failure with a
trap's exit status and no trap message, and has to guess.

## Decision

- When the program `cave run` ran was killed by a signal, `cave run`
  prints one line on stderr: `cave: the program was killed by signal 11
  (SIGSEGV)`, naming common signals by name. The exit status stays 134,
  so scripts see no change.
- For `SIGSEGV` it adds what causes it: a stack overflow (recursion too
  deep, or a local fixed array too large for the stack), or a fault in C
  code (`extern "C"` or a C library std uses). It does not say which,
  since it cannot be certain; a compiler or runtime bug is also possible
  in a beta. Bounds, division and shift errors are runtime traps that
  exit 134 by themselves, without a signal, so they never get this text.
- `SIGPIPE` (the program's output was closed, as in `cave run x.cave |
  head -1`) prints nothing, as before.
- `cave test` reports `FAILED (killed by signal 11 (SIGSEGV): ...)` with
  the same text in place of "killed by a signal".
- A runtime trap (exit 134 without a signal) is unchanged.

## Alternatives

- Exit with `128 + signal` (139 for `SIGSEGV`), as a shell does. More
  accurate, but it changes the documented status; it can be a later
  decision.
- A runtime stack-depth check: costs every call and is a language change.

## Consequences

- One extra stderr line from `cave run` after a signal death other than
  `SIGPIPE`. The program's own output is unchanged.

## Review

An independent review (approve with fixes) found the first wording, "in
safe Cave code this is a stack overflow", more certain than the facts
allow (C libraries std links, compiler bugs), and `SIGBUS` unjustified on
Linux; it also found the new `SIGPIPE` line noisy when output is piped.
All three are fixed as above.
