# ADR 0224: Native builds ask for stack-clash protection

- **Status:** Adopted by the owner on 2026-12-12 as reviewed.
  Implemented, and in 0.1.0-beta.1 (tag `v0.1.0-beta.1` at `3349f16`).
- **Date:** 2026-12-12

## Context

A fixed array is a local value, so `var a: [u8; 3000000]` puts it in
the function's C stack frame. The generated C also holds a temporary of
the same size for the initializer, so without `--release` this frame is
about 6 MB (measured; at `-O2` GCC may remove the copy or the array).

Linux leaves an unmapped guard gap below the stack. A function whose
frame is larger than that gap can move the stack pointer past it in one
step. Its first write then lands below the gap, which is the "stack
clash" class of bug. If memory happens to be mapped there, the write
corrupts it instead of faulting. That is an out-of-bounds write from
safe Cave, which CLAUDE.md §1 rules out.

C compilers prevent this with `-fstack-clash-protection`, which touches
each page of a large frame in order, so the guard page always faults
first. Some distributions' compilers turn it on by default (the Gentoo
GCC 16 used for development does). **Debian 13's GCC 14, the release
target, does not** (`gcc -Q --help=common` reports it disabled), and the
`cave` driver did not pass it.

The fuzz campaign of 2026-12-12 led here: a mutant whose recursion never
ended overflowed the stack. Overflow itself is a clean fault. Checking
why it was clean showed that the default differs between systems.

The practical risk today is low. Cave programs are single-threaded, and
on Linux the region just below the main stack is normally unmapped for
far more than a typical frame. But the guarantee should not depend on a
distribution's compiler defaults.

## Decision

The driver passes `-fstack-clash-protection` to the C compiler on every
native build (`build`, `run`, `test`), next to `-std=c11` and
`-ffp-contract=off`.

## Consequences

- No program changes meaning. A large frame gains a probe loop, and
  small frames are unchanged. The cost is a few instructions for each
  page of a large frame.
- The flag needs GCC 8 or later, or clang 11 or later, on x86-64. An
  older compiler rejects it, and the build fails with its error. GCC 14
  (Debian 13) and clang 23 were checked on x86-64, and both emit probes.
- On some other targets a compiler accepts the flag but emits no probes,
  without a warning (review BT saw this with clang 23 for armv7). Linux
  x86-64 is the only release target. A port must check for probes in its
  own output.
- C compiled by hand from `--emit-c` needs the flag too. The header
  comment of the generated C lists it.
- Deep recursion still ends in `SIGSEGV` when the stack is exhausted.
  This ADR makes sure that it does, rather than writing elsewhere. A
  message on stack overflow (a signal handler on an alternate stack) is
  a separate question.
- The hidden temporary that doubles a large fixed array's stack use is
  recorded as a known limitation. Removing it is a backend change for
  later.

## Tests

`native_build_passes_stack_clash_protection` (e2e) builds through a
recording `--cc` wrapper and checks the flag is present.
