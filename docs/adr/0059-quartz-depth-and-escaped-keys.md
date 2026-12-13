# ADR 0059 — Quartz: bounded parse depth and escaped-key policy

Status: adopted; the escaped-name policy is superseded by ADR 0204
(escaped top-level names are decoded strictly). The depth limit stands. Hardens the Quartz reader (ADR 0058) before it is reused by another
app. Two decisions: a bounded nesting depth, and an explicit policy for escaped
top-level member names. Serialization and the general value tree stay deferred.

## Context

Quartz is a recursive-descent parser: `skip_value` ↔ `skip_object`/`skip_array`
recurse for nested containers. A **small** input can still contain enough nested
arrays or objects (`[[[[…]]]]`) to drive that recursion arbitrarily deep and exhaust
the stack — a denial-of-service shape that input-size limits do not catch.

Separately, Quartz extracts a top-level member name as the **raw** bytes between the
quotes. So a literal `"sent"` and an escaped `"sent"` (the same name under JSON's
rules) are different byte strings. Left unaddressed, an escaped spelling would be a
distinct key — slipping past duplicate detection and never matching a lookup — a
silent correctness hole.

## Decision

### Bounded depth

`max_depth()` is a documented limit (**64**), counting the top-level object as depth
1. A `depth` is threaded through `skip_value`/`skip_object`/`skip_array` (and the
top-level object parses its member values at depth 1). On encountering an object or
array that would open depth `max_depth()+1`, the parser returns **`TooDeep`** (with
the byte offset of that container) **before recursing** — so recursion never exceeds
`max_depth` frames and the stack cannot be exhausted. A document nested exactly to
the limit parses; one level deeper fails cleanly.

### Escaped top-level keys rejected explicitly

Quartz does not decode escapes in member names, so it cannot know whether `"sent"`
denotes `sent`. Rather than silently treat an escaped spelling as a distinct key
(which would bypass duplicate detection), a top-level key whose raw bytes contain a
`\` escape is rejected with **`EscapedKey`** (with the key's byte offset). The
documented contract: *top-level member names must be literal (unescaped); an escaped
spelling is an explicit error, not a different key.* (Escapes inside nested object
keys and inside string values are still skipped correctly — only top-level member
identity is constrained, because that is what duplicate detection and lookup rely
on.) `ParseError` gains `TooDeep` (kind 6) and `EscapedKey` (kind 7).

## Verification

Through Quarry (e2e, via the viewer's `parse` verb and a PTY):

- `tui_quartz_reader_structural_cases` (added cases): a document nested **exactly at
  the limit** (63 arrays inside a top-level member → depth 64) parses; **one level
  deeper** (depth 65) is `TooDeep` (kind 6); a **top-level escaped key**
  (`"sent"`, backslash built at runtime so the test source needs no literal
  backslash) is `EscapedKey` (kind 7); and a literal `"sent"` followed by an escaped
  `"sent"` is rejected as `EscapedKey` rather than silently coexisting.
- `tui_deep_body_keeps_previous_counts` (PTY): a refresh returning a body nested past
  the limit fails cleanly (TooDeep, no stack exhaustion) and the viewer keeps its
  previous counts with a FAILED status.
- The earlier Quartz/TUI tests pass unchanged. 468 workspace tests.

## Consequences

Quartz is safe to point at adversarial input: a small deeply-nested document is
rejected before it can exhaust the stack, and escaped member names cannot silently
corrupt duplicate detection or lookup. Both failures are typed errors with offsets,
so a consumer (the viewer) keeps its last good state.

## Deferred

Decoding escapes in keys and string values (so `"sent"` could be *accepted* as
`sent`) — the current policy rejects it instead, which is sufficient and
unambiguous; serialization; the general value tree. These remain for when a consumer
needs them.
