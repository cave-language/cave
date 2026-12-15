# ADR 0246: `--inspect` describes constants and named array lengths by checked values

- **Status:** Proposed 2026-12-14 (autonomous session; the owner's brief
  asked for this slice: "making public constants discoverable through
  --inspect, using the compiler's checked type and value"). Implemented on
  the local branches `dev/inspect-constants` and
  `dev/inspect-named-lengths`; not merged. Amends the tooling limits
  recorded in ADR 0234 (constants) and ADR 0241 (named array lengths)
  for `--inspect` only; on adoption, ADR 0241's Tools bullet would say
  so.
- **Date:** 2026-12-14

## Context

ADR 0234 added typed top-level scalar constants. Its tooling limit kept
them out of every API tool: `--inspect m::MAX` answered `unsupported-item`,
the module listing showed each as `unsupported`, and an agent reading the
API had to open the source and evaluate `4 * 1024` itself. The workspace
graph now names them (`public.constants`, ADR 0234 amendment), so an agent
can see that `MAX` exists but not what it is.

A constant's meaning is its type and the value the checker computes. The
source text is not enough: `MAX * 2`, `other::K + 1`, `-9223372036854775807
- 1` and wrapping arithmetic all need the compiler's semantics, so
`--inspect` reports the checker's result, never a re-evaluation or the
initializer text.

## Decision

- `cave analyze <entry> --inspect m::NAME` for a public constant answers
  `resolved: true`, `kind: "const"`, with `type` (the checked type, as Cave
  writes it), `value`, `doc`, `defined_at` and `source_fingerprint`.
- `value` is a JSON string written as `print` writes the value: an integer
  in decimal (so an `i64` keeps every digit through a JSON reader), `true`
  or `false`, an `f64` in its shortest round-trip form (ADR 0195), such as
  `0.1`, `-1e+21` or `-0.0`.
- `--inspect m` lists `constants: [{name, type, value, doc, defined_at}]`,
  sorted by name, private constants omitted. The field and the `const`
  kind are additive; the inspect `schema_version` stays 2.
- The module is checked as a build would load it: the module file is the
  entry, with the caller's `--dep` and `--dep-edge` bindings, so its own
  imports resolve from its directory and a constant that uses another
  module's constant gets that value. Errors elsewhere in the module (a
  broken function) do not hide a constant whose own check succeeded.
- A public constant with no value to report answers `resolved: false`,
  reason `not-checked` (single symbol), or appears in the listing's
  `unsupported` with the reason `a public constant whose value did not
  check`. This covers a value that failed (division by zero, a cycle, a
  type error) and a name declared more than once (E0201), where neither
  declaration is described.
- The value is the one the checker computed for that constant. When the
  program cannot be built for another reason (an import cycle, a module
  that does not parse), constants that checked are still shown; such a
  program has no run-time value to compare against.
- A symlinked module file is loaded as a build loads it: from the
  directory and under the name it was selected by, not its target's, so
  its imports resolve as in a build.
- **Named array lengths (ADR 0241).** A public function, extern, struct
  or enum whose type uses a constant as an array length is described,
  in a symbol query and a module listing, with each length replaced by
  the checked value: `[u8; LEN]` with `LEN = 2 * 2048` is `[u8; 4096]`,
  the type ADR 0241 says it is. Such a type is rendered from its syntax
  (`&[u8; 4096]`, `Option<[i32; 8]>`), not spliced into the source text,
  so the constant's name (which may be private) and any comment inside
  the type are not shown. The value comes from the linker's resolution
  of that name (by span) and the checker's value. It must be a valid
  length (an integer from 1 to 4294967295) of a constant declared once,
  in the module itself or `pub` (a private import is E0602). Otherwise
  the item is not described: `unsupported-item` with "whose value did
  not check", or that reason in the listing's `unsupported`.
- The module is read once for the query: if the file changes before the
  front end loads it again, nothing checked is reported.
- Unchanged: `--export` (the manifest) still lists public constants and
  named-length items as not described, so `api-diff` refuses rather than
  missing a change; the context bundle still lists them under
  `undescribed` and shows types as written.

## Alternatives

- **Report the initializer as written** (`4 * 1024`). Rejected: the reader
  must then evaluate Cave arithmetic, which is what the tool is for.
- **Named lengths as written** (`[u8; LEN]`, with the constant
  described separately). Rejected: the name may be a private constant,
  and the reader must then look it up to know the type.
- **A JSON number for `value`.** Rejected: an `i64` above 2^53 loses digits
  in common JSON readers, and `nan`/`inf` are not JSON numbers.
- **Check the inspecting program instead of the module.** Rejected: a
  module the entry does not import yet (the usual case before writing
  code) would not be loaded.

## Consequences and follow-ups (proposals, not part of this ADR)

- The API manifest (`--export`) could carry constants the same way; that
  changes the manifest schema and `api-diff` (a changed value is an API
  change), so it needs its own decision.
- The context bundle could describe constants instead of listing them as
  undescribed, after the manifest does.
- Cost: inspecting a constant runs the front end on its module (parse,
  link, check); a listing does so once, and only when the module has a
  public constant.
