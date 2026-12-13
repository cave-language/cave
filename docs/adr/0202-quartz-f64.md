# ADR 0202: Quartz reads and writes JSON numbers as `f64`

Status: Adopted (2026-12-11). A Quarry API addition, on ADR 0195 (`f64`)
and ADR 0196 (`std::parse_f64`, `std::append_f64`).

## Context

Quartz (ADR 0058) reads a top-level member only as a nonnegative integer
(`get_u63`, `lookup_u63`) or a literal. A member such as `"ratio": 0.25`,
`"delta": -3` or `"big": 1e9` reads as "Other". Quartz writes integers but
no fractional number. JSON's numbers are doubles in practice, and a data
application or an AI-provider response needs them.

## Decision

- **`lookup_f64(doc: &Doc, name: &str) -> F64Lookup`**, with four outcomes:
  - `Value(x)`: any top-level JSON number, as its nearest `f64`;
  - `Missing`: no top-level member has the name;
  - `Other`: the member is not a number;
  - `TooLarge`: a number too large to be finite (`1e400`, `-1e400`).
  A tiny number (`1e-400`) is `Value(0.0)`. `-0` keeps its sign.
- **`parse`** stores each top-level number's `f64` beside its integer value.
  The JSON number grammar, already validated by `scan_number`, is a subset
  of `std::parse_f64`'s grammar, so its `None` means only "too large", and
  `parse` stores `inf` for that case. `parse`'s errors are unchanged. A
  nonnegative integer of more than 18 digits is still `Overflow`, so a
  document that failed before still fails. Lifting that limit would change
  `lookup_u63` and is left for later.
- **`append_json_f64(out: &mut bytes, value: f64) -> bool`** appends
  `std::append_f64`'s text, the shortest that reads back. For every finite
  `f64` that text is a valid JSON number: an optional `-`, digits, an
  optional fraction and an optional `e+`/`e-` exponent. NaN and the
  infinities have no JSON form, so it appends nothing and returns `false`.

## Alternatives

- **Write `null` for NaN:** this silently changes data. Returning `false`
  lets the caller decide.
- **A `ParseError` for a too-large number:** a document such as
  `{"x": 1e400}` parses today. Under the owner rule that valid programs keep
  their meaning, it must keep parsing. `TooLarge` reports the case at lookup
  instead.

## Compatibility

`Doc` gains a private field, which no caller can name. `parse`, `get_u63`,
`lookup_u63` and `get_literal` behave as before: review X ran 4,054
documents through this commit and its parent and saw identical results.
Nothing is renamed. A consumer that imports both `U63Lookup` and
`F64Lookup` can still match `Value`/`Missing`/`Other` unqualified (review X
compiled one).

## Not in this slice

- A bounded `append_json_f64_bounded`, like the integer, boolean, null and
  string writers have. The unbounded form appends at most 25 bytes.
- Nested numbers and arrays of numbers: Quartz still reads only top-level
  members.

## Evidence

- **`json_f64_round_trips_through_quartz_and_python`**
  (`crates/cave-cli/tests/quartz_output.rs`):
  - 300 doubles are written as one object: edge values (`±0`, the smallest
    subnormal, `f64::MAX`, `MIN_POSITIVE`) plus finite doubles from raw
    pseudo-random bits.
  - Quartz parses them back with `lookup_f64`, and all compare exactly,
    including the sign of zero.
  - Python's `json.loads` reads the same text to identical bits.
  - NaN, `inf` and `-inf` are refused, with nothing appended.
- **`json_lookup_f64_kinds`:**
  - `7`, `-2.5`, `1e-3`, `-0` and `0.1` give `Value`, and
    `123456789012345678` is the nearest `f64`;
  - `1E400` and `-1e400` give `TooLarge`;
  - `1e-400` is `0.0`;
  - a string, `null` and an array give `Other`, and an absent name gives
    `Missing`;
  - `lookup_u63` is unchanged.
