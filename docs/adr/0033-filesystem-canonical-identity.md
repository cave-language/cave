# ADR 0033 — Filesystem-canonical package identity (`fs::realpath`)

Status: adopted. Tightens ADR 0032's package identity so Quarry's cycle
detection uses the *filesystem*-resolved directory, not a textually normalized
path. Adds one `fs` primitive, `realpath`.

## Context

ADR 0032 detected dependency cycles by canonical package identity, where
"canonical" was a *textual* `.`/`..` normalization of the source directory. That
distinguishes the same package reached by different relative spellings, but two
paths can still reach the same directory through a **symlink** — which textual
normalization does not resolve. A cycle (or a shared package) hidden behind a
symlink would be identified as two different packages.

## Decision

### 1. `fs::realpath`

A new foreign binding resolves a path to its canonical, symlink-free absolute
form via POSIX `realpath(3)`:

```cave
pub extern "C" fn realpath(path: &bytes, out: &mut bytes) -> i64 = "cave_fs_realpath"
```

Like `read`/`write`, it is a *direct* binding (an exclusive `&mut` cannot be
reborrowed by a Cave wrapper): the caller passes a NUL-terminated path and a
pre-sized `out` buffer (PATH_MAX = 4096), and gets back the canonical length
(`>= 0`, written into `out`) or `-errno` (`< 0`) on failure. The header-checked
shim calls `realpath` through `<stdlib.h>`. Because glibc gates `realpath` on the
default feature set, the C backend now also emits `#define _DEFAULT_SOURCE`
(alongside `_POSIX_C_SOURCE`) before any system header for a program that crosses
the FFI boundary.

### 2. Quarry uses filesystem identity for cycles

Quarry's `canonical(dir)` resolves an existing dependency source directory through
`fs::realpath` and uses the result as the package's identity for cycle detection.
Two paths — including a symlinked one — that reach the same directory now compare
equal, so a cycle that closes through a symlink is caught, and an acyclic chain
that merely reuses an alias for two *different* directories is not a false cycle.

The **declared path and alias are preserved in diagnostics**: a cycle still reports
the alias chain (`pa -> qmod -> pb`), and a **resolution failure** (realpath
fails, e.g. a path component is missing or unreadable) reports the declaring
manifest and the exact path tried, distinct from the "dependency source not
found" message for a missing module file.

## Alternatives considered

- **Keep textual `.`/`..` normalization.** Rejected: it cannot see through
  symlinks, so symlinked cycles/aliases misidentify packages. (It also relied on
  owning-`var` reassignment, which this slice's predecessor fixed; realpath makes
  it moot.)
- **`stat` + device/inode identity.** A valid alternative canonical key, but it
  needs a struct across the FFI (not yet supported) and a stable string for the
  chain anyway; `realpath` yields a comparable string directly.
- **Canonicalize paths passed to the compiler too.** Not needed: the compiler's
  scoped edges match by the exact path strings Quarry emits (consistently), and
  the loader opens files through them; only the cycle-detection *identity* needs
  symlink resolution. Keeping the emitted edges textual avoids perturbing the
  compiler interface.

## Consequences

- Cycle detection is sound across symlinks; alias reuse across distinct packages
  is correctly not a cycle. Regressions: a symlink cycle, and an acyclic
  same-alias-two-packages chain.
- One new `fs` primitive (`realpath`); no new diagnostic codes. `_DEFAULT_SOURCE`
  is now defined for FFI programs (glibc default features).
- Canonical identity requires the directory to **exist** (realpath resolves real
  paths); dependency roots are checked to exist first, so this holds.
- Still deferred (ADR 0032): diamonds and two packages providing a same-named
  module — these test whether the *compiler* distinguishes package identity from
  the importing alias, the next step.
