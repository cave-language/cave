# ADR 0029 — Explicit integer conversions (`as`)

Status: adopted. Unblocks the manifest/byte-parsing workload identified by the
ADR 0028 close-out checkpoint. Implicit conversions stay disabled.

## Context

Cave has **no** integer conversions at all: `i32`, `i64`, and `u8` never mix,
implicitly or explicitly. That rule kept the early type system honest, but the
manifest-reading checkpoint (ADR 0028 close-out) showed it now blocks real work.
Byte parsing constantly needs to move a value between widths:

- `fs::read_file` returns an `i64` count, but `len`/indexing use `i32`, so a read
  loop is forced to carry an `i64` index *only* to compare against the count;
- a parsed `u8` byte cannot be combined with an `i32` length or offset, nor
  accumulated into a wider running value — so byte arithmetic is impossible.

The workload asks for exactly one thing: an **explicit, value-checked** cast
between the three integer types. This ADR adds it and nothing more.

## Decision

### 1. Syntax: `expr as T`

A new postfix-ish cast expression `expr as T`, where `T` is one of the integer
types `u8`, `i32`, `i64`. `as` is a keyword.

**Precedence** (unchanged elsewhere): `as` binds **looser than** the unary and
postfix operators (`-`, `!`, `&`, `*`, `.`, `[]`, `?`) and **tighter than** the
multiplicative operators (`* / %`). So:

- `-x as u8` parses as `(-x) as u8`;
- `a + b as i64` parses as `a + (b as i64)`;
- `a as i64 as u8` is a left-associative chain `((a as i64) as u8)`.

This matches the familiar Rust reading and keeps `as` from capturing a
surrounding arithmetic expression by surprise.

### 2. Semantics: value-preserving, or trap

A cast evaluates its operand once and converts the value to the destination
type. The conversion is **exact**: a value representable in the destination is
carried through unchanged; a value **outside the destination's range traps**
(defined behavior — the `cave_trap` path, stderr message
`integer conversion out of range`, exit status 134), rather than truncating or
wrapping.

Concretely, by destination:

| to \ from | `u8`            | `i32`                         | `i64`                         |
|-----------|-----------------|-------------------------------|-------------------------------|
| `u8`      | identity        | trap unless `0 ≤ v ≤ 255`     | trap unless `0 ≤ v ≤ 255`     |
| `i32`     | always fits     | identity                      | trap unless `INT32_MIN ≤ v ≤ INT32_MAX` |
| `i64`     | always fits     | always fits                   | identity                      |

Negative values converting to `u8` therefore trap (the range check is
`0 ≤ v`), as do the just-out-of-range endpoints (`256 as u8`, `-1 as u8`).
For `i64` to `i32`, `let v: i64 = 2147483648` followed by `v as i32` traps
at runtime. The bare `2147483648 as i32` is rejected at check time with `E0302`
because the operand defaults to `i32` and is out of range. The identity and
widening cases never trap.

The operand is checked with **no expected-type hint**, so `as` takes the
operand's own type and then converts it; a cast does not reach back into literal
typing. (`300 as u8` thus traps at run time rather than being a literal-range
compile error — uniform with `x as u8` for a runtime `x`.)

### 3. Implicit conversions stay disabled

Nothing else changes. `i32`/`i64`/`u8` still never mix in arithmetic,
comparison, assignment, argument passing, or return position without a written
`as`. The existing "no implicit conversion between `i32` and `i64`" diagnostic
(E0300, with its *convert explicitly* note) now has a cast to point at.

### 4. Rejection

The checker rejects a cast whose **operand** or **target** is not one of
`u8`/`i32`/`i64` with a new diagnostic **E0714** (`BAD_CAST`). Examples:
`b as bool`, `s as i32` (a `str`), `x as File`. Casting an integer to its own
type is allowed (a no-op).

### 5. Lowering and backends

- **TAST**: `TExprKind::Cast { expr, to }` (`ty == to`).
- **IR**: `InstrKind::Cast { dst, src, from, to }` — both scalar integer values.
  The op reads one value and writes one; it is transparent to borrow/move/drop
  analysis (no places, no ownership). The verifier checks `from`/`to` are
  integers and match `src`/`dst`.
- **C backend**: the no-check conversions emit a plain cast
  (`v_dst = (int64_t)v_src;`); the three narrowing conversions emit a
  range-checked helper (`cave_cast_i64_i32`, `cave_cast_i32_u8`,
  `cave_cast_i64_u8`) that calls `cave_trap` **before** narrowing.
- **Interpreter**: reads the source as an `i128`, range-checks against the
  destination, traps on overflow, else produces the destination value. The C
  backend and the interpreter agree on every boundary.

## Alternatives considered

- **Silent truncation / wraparound (C `as`).** Rejected: silent narrowing is the
  exact footgun Cave avoids; costs and failure modes must be observable. A trap
  is defined and visible.
- **Saturating conversion.** Rejected: hides logic errors (a bad length silently
  clamps) — wrong for a parser.
- **`From`/`Into` library conversions.** Deferred: needs traits/where-bounds. A
  primitive `as` is the minimal unblocker; a trait-based widening-only `From`
  can layer on later.
- **Implicit widening (`u8`→`i32`→`i64`).** Rejected: reintroduces hidden
  coercions and two ways to write one thing. One canonical, explicit idiom.
- **Compile-time range error for literal operands** (`300 as u8`). Rejected for
  uniformity: the cast's range check is a runtime property, identical for
  literal and non-literal operands.

## Consequences

- Byte parsing is now writable: a `u8` widens for arithmetic/indexing, and an
  `i64` read count narrows to an `i32` index with a checked `as`.
- One new append-only diagnostic (**E0714**); no existing code renumbered.
- No change to the ownership, borrow, or placement models — `Cast` is a pure
  scalar value op.
- Still deferred: `bool`↔int casts, pointer/enum casts, `From`/`Into`
  conversions, and any implicit coercion.
