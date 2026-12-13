# ADR 0003 — A portable C backend first

- Status: Accepted
- Date: 2026-11-24

## Context

`CLAUDE.md` §5 prescribes starting with a small portable C backend to validate
semantics end to end, then adding Cranelift and LLVM once the IR stabilizes.

## Decision

M1 ships a single backend that emits **C11** and invokes a host C compiler
(`$CC`, else `cc`) to produce a native executable. The generated C is written to
be free of undefined behavior (see ADR 0002 for arithmetic; every subexpression
is fully parenthesized; value-returning functions end in an unreachable trap so
the C compiler sees no fall-through path).

User identifiers are mangled to `cv_`-prefixed names and locals to `cv_l<id>`
using globally unique binding ids, so C scoping/shadowing and keyword collisions
cannot occur. `main` maps to C `int main(void)`.

The runtime support (`cave_trap`, print, and arithmetic helpers) is emitted
inline as a prelude, so M1 has no separate runtime library or link step beyond
the C compiler.

## Consequences

- The compiler depends on a C toolchain at build/run time. The CLI surfaces this
  clearly, and e2e execution tests skip (rather than fail) when no C compiler is
  present.
- Generated C is verbose (helper calls for arithmetic) but obviously correct and
  easy to audit. Performance is not a goal of this backend.
- When Cranelift/LLVM backends arrive, the C backend remains the differential
  oracle (`CLAUDE.md` §8).

## Verification

All `examples/` and the e2e suite compile through `cc` (gcc 16 / clang 23 on the
development machine) and produce the expected output and exit codes.
