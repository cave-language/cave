# ADR 0058 — Quartz, a Cave-native JSON reader

Status: adopted; the `Overflow` rule is superseded by ADR 0205 (long
integers parse, and `lookup_u63` reports them as `Other`). Scope: a small JSON **reader** Quarry, `quartz`, and the counts
viewer as its first consumer. Serialization, a general value tree, schema support,
and non-integer value access are deferred — only the reader this dashboard needs.

## Context

The viewer read the five `/counts` fields by text scan (find `"name"`, then the
number). Reading by name fixed field *reordering*, but a text scan is still wrong in
general: a counter name inside a nested object or inside a string value can be
mistaken for a top-level field, trailing garbage goes unnoticed, and duplicate keys
and overflowing integers slip through. Parsing the response **structurally** is the
real fix, and it is a natural first JSON Quarry.

## Decision

### `quartz` reader

`parse(src: &bytes) -> Result<Doc, ParseError>` consumes the **entire** document with
a recursive-descent parser:

- The top-level value must be an object (`NotObject` otherwise). Strings (with `\`
  escapes), numbers (full JSON grammar), objects, arrays, `true`/`false`/`null` are
  all recognised and validated; nested structures are walked so their keys are never
  confused with top-level ones.
- Each top-level member's key and value are recorded: the value as a nonnegative
  integer, or `-1` when it is not one (string, object, array, bool, null, negative,
  or fractional). A **duplicate** top-level key is `Duplicate`. A top-level integer
  with more digits than fit safely in `i64` is `Overflow`.
- After the top-level value, any non-whitespace is `Trailing` garbage.
- `ParseError` is a typed enum whose every variant carries the **byte offset** where
  the problem was found: `NotObject`, `Syntax`, `Overflow`, `Duplicate`, `Trailing`.
  `error_kind`/`error_offset` expose them (the variants carry only an `i32`, so the
  error is copyable).

`get_u63(doc, name) -> i64` returns a top-level member as a nonnegative integer, or
`-1` if it is absent or not a nonnegative integer. (`Doc` stores the member keys and
their values as parallel sequences — the first package to hold sequences in a
struct.)

The reader is written in ordinary Cave; no new `std` primitive was needed.

### Viewer on Quartz

`parse_body` now calls `quartz::parse` and reads the five counters with `get_u63`;
any parse error, or any counter missing or non-integer at the top level, returns
false, so the viewer keeps its last good counts. The `parse` diagnostic verb prints
the five values on success, or the typed error's kind code and byte offset on a parse
error (exit 1).

## Verification

Through Quarry (e2e, via the viewer's `parse` verb and a PTY):

- `tui_quartz_reader_structural_cases`: natural and **reordered** fields map to the
  right labels; a counter name **only inside a nested object** is not a top-level
  field (parse succeeds, counter missing → exit 1); a **duplicate** key is
  `Duplicate` (kind 4) at the second key's offset; **integer overflow** is `Overflow`
  (kind 3); **trailing garbage** is `Trailing` (kind 5); a non-object top level is
  `NotObject` (kind 1); a missing value is `Syntax` (kind 2).
- `tui_invalid_body_keeps_previous_counts` (PTY): a refresh that returns a 200 whose
  counter names are only inside a nested object — a body a text scan would wrongly
  read — leaves the table's previous values on screen with a FAILED status.
- The earlier TUI tests (render/resize/refresh/timeout/Ctrl-C/table) pass unchanged
  with the Quartz-backed parse. 467 workspace tests.

## Consequences

The viewer parses responses structurally: nested keys, duplicate keys, overflow, and
trailing garbage can no longer corrupt or silently mislead it, and every rejection is
a typed error with an offset. Cave has its first JSON Quarry, built as an ordinary
package.

## Deferred

JSON **serialization**; a general value tree and access to strings/arrays/nested
values; floats and full `\uXXXX`/unicode handling in string *values* (string
*structure* is handled so skipping is correct); schema validation; and streaming.
These arrive when a consumer needs them — Quartz is a reader for this dashboard,
nothing more yet.
