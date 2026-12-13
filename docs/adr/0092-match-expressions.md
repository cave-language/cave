# ADR 0092 — Exhaustive match expressions

- Status: Proposed
- Builds on: [ADR 0018](0018-tagged-unions.md) (tagged unions and statement match), ADR 0022 (owning enums)

## Context and scope

ADR 0018 deliberately deferred value-producing matches. Today `match` is a
statement with block arms. The real `parse_uint` in
[`packages/echo/app/src/main.cave`](../../packages/echo/app/src/main.cave) uses
`Some(value) => { return value }` and `None => { return dflt }` after its length
check. A value-producing match would also allow the selected value to initialize
an immutable local, without repeating a return in every arm. This is a proposal,
not implemented syntax or a change to the existing statement and its diagnostics.

## Proposed spelling

Recommend expression arms, with commas separating arms:

```cave
let parsed: i64 = match parse_nonnegative_i64(b) {
    Some(value) => value,
    None => dflt,
}
return parsed
```

The expression immediately after `=>` yields the arm value; it is not a block
with an implicit final expression. As an alternative, `Some(value) => { value }`
would require new block-value and statement-termination rules; `Some(value) =>
{ yield value }` would introduce a new control-flow keyword. Both add machinery
for this use case. Existing `match s { Some(x) => { return x } ... }` remains a
statement with the current grammar and behavior. The expression form is initially
allowed only as an immutable `let` initializer, optionally annotated; direct
`return match` and general expression nesting are deferred. Echo can use the
local followed by `return` as above, retaining its existing length check.

## Proposed semantics and obligations

- Evaluate the scrutinee exactly once. Select its variant, bind that arm's
  positional payloads, then evaluate only that arm's expression once. No other
  arm is evaluated; source arm order has no observable selection effect. Normal
  expression evaluation and effects within the selected arm remain in force.
- Require exactly one arm for every variant, with the existing positional binding
  and arity rules. Missing, duplicate, unknown variants and wrong binder counts
  are errors; no wildcard, guards, nested or alternative patterns in this slice.
  Reuse E0701–E0704 where applicable, without changing statement diagnostics.
- An annotated initializer supplies the expected type to each arm, using existing
  expression typing rules. Without an annotation, infer one common type from
  non-diverging arms; require exact agreement under existing typing rules, with
  no new coercions or implicit copies. Diagnose incompatible arms at the arm
  with a reference to the expected or previously inferred type. A diverging arm
  contributes no result type; all-diverging arms require an annotation in this
  slice. Divergence must use an already supported diverging expression; this
  proposal does not introduce `return` expressions or block expressions.
- Initially reject a move-only scrutinee, any move-only payload type, or a
  move-only result, including when only one variant carries such a payload. This
  is a restriction on the new form only: existing statement matches retain ADR
  0022 ownership behavior. Copyable scrutinees and bindings follow current copy
  rules. A future extension must prove path-sensitive moves, initialization,
  borrow validity and exactly-once cleanup on every normal and diverging path,
  including inactive payloads and partial evaluation, in both backends.
- Lower to a single dispatch and a typed result join initialized exactly once on
  every continuing path. Verify IR initialization and ownership; neither backend
  may evaluate unselected arms. Preserve existing match statements, syntax and
  diagnostic codes. Document grammar, diagnostics and semantics only after owner
  adoption; implementation must include parser, checker, IR, interpreter and C
  backend coverage.

## Acceptance matrix for a future implementation

The oracle is explicit output and exit status for execution, and rejection with
an appropriate diagnostic for invalid sources; run the same accepted programs in
both interpreter and native builds, comparing each with the oracle, not merely
with each other.

| Case | Expected oracle |
|---|---|
| Annotated `Some(42)` and inferred `None`, default 7 | interpreter and native exit 0, print `42\n7\n` |
| Scrutinee and arms with observable counters | scrutinee runs once, selected arm once, other arm zero times in both backends |
| One diverging arm and one `i64` arm | continuing path yields its `i64`; diverging path does not reach the join in either backend |
| Missing, duplicate, unknown or wrong-arity arm | check fails with E0701, E0702, E0703 or E0704 respectively |
| Mismatched arm types or all-diverging unannotated arms | check fails with a type/inference diagnostic |
| Move-only subject, payload or result | check fails conservatively; no ownership check is weakened |
| Existing exhaustive returning statement match; same match missing `None` | native prints `42\n7\n`; missing arm fails check with E0701 |

## Owner decisions before implementation

Ratify the expression-arm spelling and initializer-only scope; exact exhaustiveness
and diagnostic reuse; expected/inferred typing and the all-diverging rule; the
copyable-only restriction and its eventual ownership proof obligations; and the
interpreter/native parity and compatibility gates. If the language has no supported
diverging expression suitable for an arm, keep that matrix case deferred until one
exists rather than introducing one here. Adoption requires the corresponding
normative specification and decision-index updates separately.
