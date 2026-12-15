# ADR 0002 — Integer overflow and literal typing

- Status: Accepted (provisional for overflow mode); literal rule amended by
  ADR 0229 (2026-12-13)
- Date: 2026-11-24

## Context

`CLAUDE.md` requires that overflow, division by zero, and literal behavior be
*defined* before being optimized, and that there be no implicit numeric
narrowing. The C backend must also avoid C undefined behavior.

## Decision

**Overflow of `+ - *` and unary `-` wraps** (two's-complement), as a defined
operation. The C backend implements this by computing in the corresponding
unsigned type and converting back, which is well-defined on two's-complement
targets (and mandated by C23). It does **not** rely on `-fwrapv`.

This is **provisional**: a checked/trapping arithmetic mode is expected later
and will interact with cost contracts such as `@no_panic`. Wrapping was chosen
for M1 because it is simple, total (never traps), and UB-free, giving a stable
baseline to differential-test against.

**Division / remainder by zero traps** (prints a message, exits 134) rather than
invoking UB. `MIN / -1` → `MIN`, `MIN % -1` → `0`.

**Integer literals are typed bidirectionally** (annotation, parameter/return,
other operand; else default `i32`). Literals are non-negative and range-checked
against their inferred type's maximum. There is no implicit `i32`/`i64`
conversion. (Amended by ADR 0229: a unary `-` applied directly to the
literal one past the type's maximum is that type's minimum, so
`-2147483648` and `-9223372036854775808` are valid.)

## Consequences

- Programs have fully defined integer semantics today; no reliance on compiler
  flags for soundness.
- The most-negative literal was not directly expressible (magnitude exceeds
  `MAX`; workaround `-MAX - 1`) until ADR 0229 made `-2147483648` and
  `-9223372036854775808` the minimums.
- Switching to (or adding) checked arithmetic later is a backend + spec change,
  not a frontend redesign, because arithmetic already routes through named
  helper operations in the TAST→C lowering.

## Alternatives considered

- **Trap on overflow (like debug Rust):** safer-feeling but requires per-op
  runtime checks and a panic/trap story before we have one; deferred.
- **C signed arithmetic directly:** rejected — signed overflow is UB in C.
- **Rely on `-fwrapv`:** rejected — makes correctness depend on a flag.

## Verification

`examples/widths.cave` and the `signed_overflow_wraps`, `i64_arithmetic_runs`,
and `division_by_zero_traps` e2e tests exercise these rules against the native
toolchain.
