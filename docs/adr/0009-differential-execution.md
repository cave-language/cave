# ADR 0009 — Differential execution and the reference interpreter

- Status: Accepted
- Date: 2026-11-24

## Context

As Cave gains optimization passes and additional backends (Cranelift, LLVM), a
miscompilation could silently change a program's behavior. We want an
independent executable semantics to compare against, so divergence is caught by
tests rather than discovered in the field.

## Decision

Implement a **reference interpreter** over the **same typed IR** that the
backends consume (`cave-ir::interp`), and treat its result as the semantic
oracle for differential testing.

Key properties:

- **Reuses the typed IR**, so it does not duplicate or re-specify the language.
  It walks the CFG and executes instructions directly.
- **Implements exactly the defined behavior** (ADR 0002): wrapping
  two's-complement arithmetic; trapping division-by-zero and out-of-bounds
  indexing with exit status 134; value-copy aggregates; references as shared
  mutable handles (`Rc<RefCell<Value>>` plus a projection path) that correctly
  model `*r` reads/writes and cross-frame parameter references.
- **Bounded**: a fuel counter makes nontermination a test failure, not a hang.
- **Observable result only**: printed output and exit status — the same
  observable surface the five-axis model defines (ADR 0004). It does not expose
  addresses, so it stays independent of physical placement.

Differential tests compare, for a corpus of programs, the interpreter's
`(output, exit)` against the compiled-C executable's. The corpus includes
control flow, recursion, aggregates, references through functions and array
elements, i64 arithmetic, and a trapping program.

## Scope and future extension

The interpreter covers the current subset (M1 + M2.2 aggregates + M2.3
references). As the language grows, the interpreter grows with it, and the same
corpus is run against each backend and optimization level:

```
reference interpreter  ─┐
compiled C             ─┤  must agree on (output, exit) for every program
future Cranelift       ─┤
future LLVM            ─┤
opt vs unopt           ─┘
```

An optimization pass is correct only if it preserves this agreement; a backend
is "supported" only when it agrees across the corpus (`CLAUDE.md` §8).

## Consequences

- One more module, no new dependencies, and a cheap but high-value guard against
  miscompilation from day one.
- The interpreter is a second implementation of the IR's dynamic semantics;
  keeping the two in sync is itself a useful forcing function for pinning down
  under-specified behavior (it surfaced nothing new for the current subset).
- It is **not** a substitute for the verifier or the borrow checker — it runs
  only already-verified, already-borrow-checked programs.
- **Blind spot**: the interpreter consumes the same lowered IR as the backend,
  so a bug in TAST→IR *lowering* would affect both identically and escape the
  differential test. The test catches *codegen* (IR→C) and future backend/opt
  divergences, not lowering bugs. Closing this needs an independent oracle at
  the source/TAST level (or an independent lowering), which is future work.

## Verification

`cave-ir::interp` unit tests check the interpreter against expected output for
loops, recursion, aggregates, references, overflow wrapping, and a bounds trap.
A `cave-cli` differential test confirms the interpreter and the compiled-C
executable agree (output and exit) across a corpus, including a trapping case.
