# ADR 0093 — Struct field visibility across modules

- Status: Proposed
- Builds on: [ADR 0017](0017-module-system.md), [ADR 0089](0089-a2-manifest-search.md)

## Context and checkpoint

ADR 0017 makes top-level declarations private to their defining file unless
`pub`, but does not specify field visibility. At this task's bound checkpoint,
`modules_field_visibility_current_behavior_adr_0093` exercises the public CLI:
importing a non-`pub` function fails `check` with E0602; assigning a field of
an imported public struct and constructing it with a literal in another module
both pass `check` and `build`. These observations are limited to those cases.
Consequently, invariants such as the provenance of Granite requests are
currently a library convention, not enforced by field visibility.

## Alternatives (proposals)

1. **Recommend per-field `pub`, private by default.** This follows ADR 0017's
   default and lets authors expose data fields while keeping invariant-bearing
   fields private. Existing cross-module uses require migration.
2. **Public by default, opt-in private.** Less migration, but an omitted marker
   unintentionally exposes new fields and weakens the default for invariants.
3. **Module-opaque structs.** No cross-module field access or literals; a small
   rule and strong encapsulation, but even plain records need accessor and
   constructor APIs, with significant churn.

## Recommended rules (all proposed, not current semantics)

- A field declaration may have `pub`; unmarked fields are visible only in the
  struct's defining module. `pub struct` exports the type, not its fields;
  marking a field `pub` does not export an otherwise private struct. Module
  identity follows ADR 0017, not a package or import alias. Existing item
  visibility still applies.
- Outside the defining module, reading or writing a field requires that field
  to be public. A literal requires every declared field to be public, including
  when qualified or imported; no partial initialization or privacy bypass is
  introduced. Within the defining module all fields remain accessible.
- Every field segment in a nested projection is checked against the defining
  module of that segment's struct. Shared and mutable references to fields,
  including projections through references, require the same visibility as
  access to that field; existing mutability, ownership, borrowing and lifetime
  rules still apply. Whole-value operations do not grant field access.
- Proposed diagnostics: propose E0606 for a private field projection and E0607
  for a literal with inaccessible fields, subject to checking the registry again
  at implementation time. Report the use and declaration
  spans and defining module, and explain a constructor/accessor alternative;
  do not automatically suggest making a field public. Existing E0602 remains
  the item visibility diagnostic. The exact new numbers are proposals to be
  allocated, not existing codes.
- Check access at the source use site using the defining module and declaration,
  before generic instantiation or lowering. Instantiation in a different module
  cannot change access; generic bodies are checked in their defining module.
  This applies to any future generic structs as well as supported generic code.
- The interpreter and C backend must consume the same checked program and reject
  the same source before execution or code generation. Visibility does not alter
  field order, representation, data layout, ABI or FFI; foreign or unsafe code
  is not confined by source-level visibility. Verification must cover both
  execution paths, nested access, references, literals and generic instances.
- Proposed API manifest and inspect output for a public struct expose public
  fields only, in declaration order, and explicitly indicate whether hidden
  fields exist and whether external literal construction is available, without
  revealing private names or types. Version the schema and specify old-artifact
  handling and API-diff compatibility before deployment; never infer public
  visibility from absent metadata. ADR 0089 search remains exact-name, offline
  symbol search, not field search; it must respect manifest versions and never
  claim hidden fields are public. Search results can direct consumers to the
  versioned manifest's construction/visibility information.

## Migration inventory and plan (proposal)

The following source inventory identifies affected cross-module uses if their
fields remain unmarked; it is not a claim about uninspected downstream code:

| Defining type | Cross-module uses |
| --- | --- |
| `geometry::Point` | `docs/ai/examples/modules/main.cave:8` and `:10` construct literals; declaration in `docs/ai/examples/modules/geometry.cave:3`. |
| `fetch::Options` | `packages/tui/app/src/main.cave:200` and `:208` write `timeout_ms` and `ca`; declaration `packages/fetch/src/fetch.cave:43`. |
| `maillog::Counts` | `packages/maillog/app/src/main.cave:141`–`:153`, `:250`–`:254` read and write counts; `packages/dashboard/app/src/main.cave:709` reads them; declaration `packages/maillog/src/maillog.cave:47`. |
| `dashboard::Counts` | `packages/dashboard/app/src/main.cave:120`–`:124`, `:173`–`:181`, `:598`–`:653` read counts; declaration `packages/dashboard/src/dashboard.cave:32`. |

The `std` modules and `examples/` were inspected for cross-module struct field
uses; the SQLite examples use `Db`/`Stmt` via functions, and the Granite examples
use APIs rather than constructing its structs. Local struct operations are not
cross-module uses. Inventory must be rechecked with compiler-assisted analysis
before adoption, including tests, generated clients and downstream packages.

Before enabling enforcement, audit every public struct and each consumer. Mark
intentionally public data fields `pub`; replace invariant-sensitive access with
validated constructors, readers or mutators in the defining module. In particular,
review Granite's `Request` and related construction paths without assuming
privacy alone proves provenance. Update the module example, package consumers,
API manifests and compatibility tests in the same migration. Stage the breaking
change with a documented transition and diagnostics; do not silently reinterpret
old manifest artifacts. This ADR does not implement or authorize that migration.

## Owner ratification required before implementation

1. Adopt the recommended default, syntax and module boundary, including literal,
   nested projection, reference and generic rules.
2. Approve the breaking migration and intended public fields or replacement APIs.
3. Approve diagnostic allocation, manifest/schema and search compatibility policy.
4. Ratify backend parity, unchanged layout/FFI boundaries, and verification gates.
