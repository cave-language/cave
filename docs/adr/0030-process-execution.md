# ADR 0030 — Synchronous process execution (`proc::spawn_wait`)

Status: adopted. Scoped to what Quarry needs to invoke the Cave compiler for a
local-dependency build (the next blocker identified by the manifest checkpoint).
Asynchronous spawning, pipes/redirection, environment control, and PATH search
stay deferred.

## Context

A Cave-native Quarry can already read and resolve a manifest (open by path,
chunked reads, exact key matching, path building), but it cannot *build*: there
is no way to run the compiler or linker. The one missing primitive is process
execution. This slice adds the smallest synchronous operation that a build step
needs: run an explicit executable with an argument list and wait for it.

## Decision

### 1. One synchronous operation

A built-in **`proc`** module (injected and shim-linked like `fs`, ADR 0026)
exposes:

```cave
pub fn spawn_wait(path: &str, argv: &bytes) -> ProcResult
```

It runs the executable at `path` with the argument vector `argv`, **inherits
the standard streams** (stdin/stdout/stderr — no redirection), and **waits** for
the child. Execution is `execv`-style: `path` is used literally (no `PATH`
search) and there is **no shell**, so arguments reach the child verbatim —
spaces and shell metacharacters are preserved literally.

It is built on a **header-checked `posix_spawn` + `waitpid` shim**
(`std/proc_shim.c`), mirroring the `fs` shim: the calls are compiled against the
real `<spawn.h>`/`<sys/wait.h>` declarations, not a Cave-emitted prototype.

### 2. The argument vector is a packed, caller-owned byte buffer

Cave has no list-of-buffers type (owning sequences do not nest), so `argv` is a
single caller-owned `bytes` buffer in which each argument — possibly empty — is
followed by one NUL (`0`). Each argument is NUL-terminated in place, so the shim
points `argv[i]` directly into the buffer with no copying. **The packed list is
the whole argv, including `argv[0]`** (conventionally the program name); because
the executed file is the separate `path`, `argv[0]` and the executable may
differ (as with `execv`).

A helper builds the buffer with validation in ordinary Cave:

```cave
pub fn arg_append(buf: &mut bytes, arg: &bytes) -> bool
```

It rejects an **interior NUL** in `arg` (which would split one argument in two)
by returning `false`, and **preserves an empty argument** (it appends just the
terminator). `spawn_wait` also rejects an interior NUL in `path`
(`SpawnError(EINVAL)`), and the **shim validates the packed buffer** before
building `argv` (it must be non-empty and NUL-terminated), so a malformed buffer
is a reported error, never a memory fault.

(Building the argv in a loop currently requires forming a fresh `&mut buf` borrow
at each `arg_append` call; a helper that takes `&mut bytes` and forwards it is
not expressible while exclusive references cannot be reborrowed — a known
ergonomic limitation, not a blocker.)

### 3. Outcomes are kept separate

`spawn_wait` returns a typed result that keeps a launch failure distinct from how
the child finished:

```cave
pub enum ProcResult {
    Exited(i32),      // child ran and exited normally; i32 is the exit code 0..255
    Signaled(i32),    // child was killed by a signal; i32 is the signal number
    SpawnError(i32),  // posix_spawn failed (or the argv buffer was malformed); errno
    WaitError(i32),   // waitpid failed; errno
}
```

A spawn error (or a bad buffer) is reported **separately** from a child's exit
code and from a terminating signal. `posix_spawn` reports its failure through its
return value (not `errno`); `waitpid` failures carry `errno`.

Because Cave enums/structs do not cross the FFI boundary, the shim encodes its
outcome as a single non-negative `i64` — `tag*1000 + payload`, tag in
`{0:exited, 1:signaled, 2:spawn-error, 3:wait-error}` — and the Cave wrapper
decodes it with ordinary `/` and `%` (no bit operations; every payload is
`< 1000` on Linux, so the split is exact). `waitpid` is retried on `EINTR`.

### 4. Native-only, like the rest of the FFI

The reference interpreter has no FFI, so a program that calls `spawn_wait` traps
at the foreign call (as with every `fs` foreign call) — such programs are
native-only.

## Alternatives considered

- **`system()` / a shell.** Rejected: the shell re-parses the command, so spaces
  and metacharacters in paths/arguments would be mangled or dangerous. Direct
  `argv` passing is both safer and what a build needs.
- **`fork` + `execve` directly.** `posix_spawn` is the portable, vfork-optimized
  primitive for exactly this (spawn + exec), with no error-prone post-`fork`
  pre-`exec` window. `fork`/`exec` can come later if fine-grained control (fd
  remapping, chdir) is needed.
- **`posix_spawnp` (PATH search).** Rejected for this slice: the directive wants
  an explicit path, and an explicit path is what Quarry has (it knows where the
  compiler is). PATH search can be a later option.
- **A real `[bytes]` argv type.** Blocked by the aggregate restriction (owning
  sequences do not nest). The packed NUL-separated buffer is the pragmatic
  stand-in and is exactly what the shim needs to build `argv` without copying.
- **An out-parameter for the result.** Would need a new `&mut i32` FFI param
  shape; the single-`i64` tagged encoding needs no FFI extension and decodes
  with arithmetic Cave already has.
- **Capturing the child's output.** Deferred: this slice inherits the streams,
  which is what invoking a compiler needs; pipes are a separate, larger feature.

## Consequences

- Quarry can now invoke the compiler/linker: a Cave program builds an app with a
  local `--dep` and runs the result (the acceptance test). Dependency resolution
  was already expressible; execution closes the gap for a local build.
- One new built-in module (`proc`) and its shim; no new diagnostic codes, no
  language changes (both the helper and the wrapper are ordinary Cave).
- Still deferred: asynchronous spawning, output capture / pipes / redirection,
  environment control, working-directory and fd remapping, `PATH` search, and a
  first-class argument-list type (awaiting owning values in aggregates or a
  borrowed-slice argv). Directory enumeration (`opendir`/`readdir`) for source
  discovery is the companion capability a fuller build driver will want next.
