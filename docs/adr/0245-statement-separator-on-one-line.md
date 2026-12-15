# ADR 0245: Two statements on one line require `;` (Cave 0.2)

- **Status:** Accepted by the owner 2026-12-14 for Cave 0.2. **Not
  implemented**: throughout 0.1 the current grammar stays, under the
  adopted compatibility policy (ADR 0169).
- **Date:** 2026-12-14

## Context

Statement termination (`docs/spec/grammar.md`) ends a statement at a line
break after a token that can end one, or at `;`. Nothing requires a break
or `;` between two statements on the same line, so these compile today:

```cave
let x: i32 = 3 4          // two statements: `let x: i32 = 3` and `4`
let x: i32 = 3 let y = 4  // two statements
```

The first is accepted with warning E0207 for the unused `4`. Such a line
is almost always a mistake (a missing operator, a stray value), and other
languages with newline termination (Go) reject it. Requiring a separator
now would reject programs that build on 0.1, so the change waits for 0.2.

## Decision (for 0.2)

- Two statements on the same line must be separated by `;`.
- A line break remains a sufficient terminator, as today.
- The last statement of a block may still end at `}` (`{ return 1 }`).
- Statements that contain blocks are unaffected inside their braces: the
  rule applies between consecutive statements of one block.
- The error is one `E0100` per missing separator, "expected `;` or a line
  break between two statements", with a certified fix inserting `; `
  where the second statement starts. A note names the likely mistake when
  the second statement is a bare value (a missing operator).

## Migration (0.1 → 0.2)

| 0.1 source (accepted) | 0.2 form |
|---|---|
| `let x: i32 = 3 let y = 4` | `let x: i32 = 3; let y = 4`, or two lines |
| `x = 1 y = 2` | `x = 1; y = 2` |
| `print(a) print(b)` | `print(a); print(b)` |
| `let x: i32 = 3 4` | usually a mistake: `let x: i32 = 34` or `3 + 4`; `let x: i32 = 3; 4` keeps the 0.1 meaning (and E0207) |
| `if c { f() } g()` | `if c { f() }; g()`, or `g()` on the next line |
| `{ return 1 }` | unchanged |

Before 0.2 ships, a warning in 0.1.x may flag these lines (diagnostic only;
a separate decision), and `cave fmt` keeps whitespace only, so the fix is
the compiler's certified edit, not a reformat.

## Consequences

- `docs/spec/grammar.md` and the language reference are updated when 0.2
  implements this; until then they say two statements may share a line,
  pending this decision.
- Programs that put two statements on a line without `;` stop compiling in
  0.2; the error's fix migrates them mechanically.

## Alternatives

- **Change it in 0.1.** Rejects programs that build today; ruled out by
  the compatibility policy.
- **A warning only, permanently.** Leaves `let x = 3 4` valid, which hides
  a likely typo behind a warning about an unused value.
- **Require a line break (no `;`).** Removes an existing, documented
  terminator.
