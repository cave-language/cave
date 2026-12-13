# ADR 0203: Quartz reads top-level string members (`lookup_str`)

Status: Adopted (2026-12-11). A Quarry API addition, on ADR 0058 (the
reader) and Quartz's strict string decoder (`decode_json_string`).

## Context

Quartz's `parse` gives no access to a top-level string member by name. A
consumer could only find one by scanning the text, which ADR 0058 exists to
prevent. `decode_json_string` decodes a token, but only at a byte offset
the `Doc` doesn't expose. Reading `{"name": "...", "status": "..."}` is the
most common thing a JSON API client or a configuration reader does.

## Decision

- **`parse`** decodes each top-level string member with
  `decode_json_string`, with the input's length as the limit, and stores
  the decoded bytes in the `Doc`. A strict decoding failure (a bad escape,
  an unpaired surrogate, a raw control byte or invalid UTF-8) is stored as
  its offset. `parse`'s own result does not change: it accepted such
  documents before and still does.
- **`lookup_str(doc: &Doc, name: &str) -> StrLookup`** has four outcomes:
  - `Value(s)`: a copy of the decoded text, as `str`, so it is valid
    UTF-8;
  - `Missing`: no top-level member has the name;
  - `Other`: the member is not a string;
  - `Invalid(offset)`: the string is not strict, with
    `decode_json_string`'s offset (for example the escape letter, or the
    backslash of an unpaired surrogate).

## Costs

- `parse` decodes every top-level string member, whether or not it is ever
  looked up. The `Doc` keeps the decoded text, which is at most as long as
  the input's string bytes. That is a second copy alongside the caller's
  input buffer. `parse` decodes straight into the `Doc`'s buffer, so no
  third copy is made.
- **Measured** on the base probe, one run each, old to new (review Z, then
  the in-place decoding fix):

  | Input | Time | Peak RSS |
  |---|---|---|
  | one 50 MB string | 0.42 s to 0.96 s | 48 MB to 96 MB |
  | 48 MB of `\u00e9` escapes | 0.38 s to 0.98 s | 46 MB to 61 MB |
  | 1,000,000 small string members | 3.27 s to 3.15 s | 107 MB to 164 MB |

  Every member carries an empty buffer and an offset.
- `lookup_str` copies the value. A reference into the `Doc` cannot be
  returned (ADR 0007), and returning `str` keeps the call simple.
- An application that receives large strings should bound the request size,
  as for any document. A bounded or into-buffer variant can be added later.

## Alternatives

- **Store each value's offset, and decode at lookup from the source:**
  `lookup_str` would then need `src` again, and a mismatched buffer would
  decode the wrong bytes without any error.
- **Make `parse` reject an invalid string:** a document `parse` accepts
  today would start failing, which the owner rule forbids for valid
  programs. The error is reported where it matters, at lookup.

## Evidence

- **`json_lookup_str_matches_python`** (`crates/cave-cli/tests/quartz_output.rs`):
  - 400 pseudo-random strings, written by Python's `json.dumps` with and
    without `ensure_ascii`, decode to exactly Python's text, byte for byte.
    They mix ASCII, NUL and other controls, quotes, backslashes, `/`,
    U+2028 and two-, three- and four-byte characters, including surrogate
    pairs.
  - Fixed cases: an empty string, `Other` for a number, `Invalid(24)` for
    `\x`, and `Invalid(32)` for an unpaired `\ud800`.
- **Parse behaviour:** review X's and review Y's 7,054-document corpus gives
  identical `parse`, `lookup_u63` and `get_literal` results before and
  after the change.
