# ADR 0207: `quartz::kind` names a top-level member's JSON kind

Status: Adopted (2026-12-11). An additive Quarry API.

## Context

In beta journey 13, per its report, Haiku found that telling an array or
object apart from other values takes three lookups: `get_literal`,
`lookup_f64` and `lookup_str`. Each one answers only "is it my kind?". The
task needed to reject a column holding an array or an object. Both models
built that check out of the three lookups.

## Decision

`kind(doc: &Doc, name: &str) -> Kind` returns one of:
- `Missing`;
- `Null`;
- `Bool(b)`;
- `Number`, including a number too large to be finite (`lookup_f64` reads
  it, or reports `TooLarge`);
- `String`;
- `Array`;
- `Object`.

`parse` already scanned the first byte of every top-level value. It now
records `[` and `{` as literal codes 5 and 6, next to the existing codes 1
to 4. `get_literal` and `lookup_str` compare against specific codes, so
their results do not change. Like the other lookups, `kind` borrows its
inputs, allocates nothing and scans the names once.

## Alternatives

- **Carry the value in each variant** (`Number(f64)`, `String(str)`).
  `String` would then copy the text on every call, and `Number` would
  have to say what happens for a number too large to be finite. The
  existing lookups already answer both, so `kind` only routes to them.

## Evidence

`json_kind_matches_python` compares `kind` with Python's types for keys
a, b, c and an absent one. It covers 300 random documents built from 16
values, including `-0`, `1e400`, a 20-digit integer, strings that look
like arrays or objects, and nested containers.
