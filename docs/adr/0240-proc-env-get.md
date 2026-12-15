# ADR 0240: `proc::env_get` reads an environment variable

- **Status:** Accepted by the owner 2026-12-14, for the next beta: an
  empty value succeeds, and a missing variable leaves the output
  untouched. The claim about a value changing between the two reads is
  corrected (see Decision). Not in 0.1.0-beta.1.
- **Date:** 2026-12-14

## Context

A deployed service takes its port, data directory and secrets from its
environment (§17.9: "secret injection"; twelve-factor configuration).
Cave could read command-line arguments (`args`, ADR 0031) but not one
environment variable; the reference listed environment variables as not
supported. Programs had to pass everything as arguments, which puts
secrets in `ps` output.

## Decision

- Add to the built-in `proc` module, in Cave over two shim functions:
  `pub fn env_get(name: &str, out: &mut bytes) -> bool`.
  - Appends the value's bytes to `out`, as `args::get` appends an
    argument. Returns `false` and leaves `out` unchanged when the variable
    is not set; when `name` is empty or contains `=` or NUL (no such
    variable can exist, and a NUL would truncate the C string); or when
    the result would exceed `i32::MAX` bytes.
  - An empty value returns `true` and appends nothing, so "set but empty"
    differs from "unset".
  - The value is raw bytes, not necessarily UTF-8.
- The shim (`std/proc_shim.c`, header-checked like the rest) reads the
  value with `getenv`: `cave_proc_env_len` gives its length,
  `cave_proc_env_copy` copies at most the buffer's length and returns
  the value's full length (or -1 when unset), so a value that
  disappeared or changed length between the calls (possible only through
  foreign code) gives `false`. A replacement of the same length is not
  detected: the second read copies the new value and succeeds. The Cave side
  validates the name, makes a NUL-terminated copy, sizes a buffer, copies,
  and checks that the copied length matches.
- **Why `proc` and not a new `env` module.** A new built-in module name
  would hide a program's own `env.cave` (built-in modules take precedence
  over a same-named file), changing a valid program's meaning. `proc`
  already holds the process's other properties (`self_pid`).
- **No `set`.** `setenv` is not thread-safe with `getenv` in glibc, and
  a child's environment belongs with process spawning (not yet
  designed). Without a setter, the environment cannot change between the
  two shim calls.

## Consequences

- Configuration and secrets can come from the environment.
- Capabilities (§17.6): reading the environment is an external effect
  through `proc`'s foreign calls; it is visible wherever `proc` imports
  are, and a future capability manifest must name it.
- The reference interpreter traps on the foreign call, as for all of
  `proc`.
- `docs/spec` is owner territory and is updated on adoption.

## Alternatives

- **Return `Option<str>`.** Values need not be UTF-8, and `bytes` with
  `bool` matches `args::get`. Rejected.
- **One byte per call, as `args::get` does.** That is quadratic in the
  value's length (each call measures the string again); the copy call is
  linear.
- **Enumerate the environment.** Not needed for configuration; deferred.

## Review

An independent review of d22ae8b approved it. Addressed: the
machine-readable `features.json` names `env_get`; the copy call returns
the full length, so growth between the calls is caught as well as
shrinkage (at adoption the owner noted that a same-length replacement is
copied successfully; the Decision says so). Kept: the intermediate buffer (values are at most 128 KiB on
Linux).

## Verification

- e2e `proc_env_get_reads_the_environment` (native and ASan/UBSan, with
  a cleared environment): a value with a non-UTF-8 byte, an empty value,
  an unset variable, an empty name, a name with `=`, a name with NUL; a
  byte already in `out` survives every `false`.
- The reference example runs with `PORT` set and unset.
