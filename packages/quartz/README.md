# quartz

Quartz is Cave's JSON Quarry — a small JSON **reader** written entirely in Cave
(ADR 0058 in Cave's source repository). This first slice is only the
reader the dashboard viewer (in Cave's source repository) needs: it consumes a whole JSON
document, validates it (every string strictly, ADR 0206), and lets a consumer retrieve **top-level object
fields as nonnegative integers, `f64` numbers (ADR 0202), strings (ADR 0203) and
boolean/null literals**, and each top-level member's JSON kind, array and object
included (`kind`, ADR 0207).
Output appenders cover JSON string, integer, `f64`, boolean and null
tokens and HTML text nodes (see
[Output escaping](#output-escaping)). Structured
serialization, a general value tree, and schema support are later slices.

`append_json_f64(out: &mut bytes, value: f64) -> bool` appends the shortest
text that reads back to the same `f64` (`2.5`, `100.0`, `1e+21`, `-0.0`; at
most 25 bytes). JSON has no NaN or infinity, so for those it appends nothing
and returns `false` (ADR 0202).

`append_json_i64(out: &mut bytes, value: i64)` appends a locale-independent
decimal JSON number token for any signed 64-bit integer, including both endpoints.
It preserves existing bytes and appends at most 20 ASCII bytes. The caller must
keep the resulting output length at most `i32::MAX`; ordinary sequence growth
and its allocation failure trap apply.

## Why structural

Reading a field by text scan (find `"name"`, then the number) is wrong in general: a
counter name nested inside another object, or inside a string, can be mistaken for a
top-level field; trailing garbage goes unnoticed; duplicate keys and overflowing
integers slip through. Quartz parses the document with a recursive-descent parser, so
a key is a top-level field only if it structurally is one, and every malformed input
is a typed error with a byte offset.

## API (`src/quartz.cave`)

- `parse(src: &bytes) -> Result<Doc, ParseError>` — parse a whole document whose
  top-level value is an object. Validates the entire input (rejecting trailing
  garbage), records the top-level members, and rejects duplicate top-level keys. An integer
  of any length parses (ADR 0205). Duplicates are found by sorting the names, so
  `parse` is O(n log n) in the number of top-level members (100,000 members
  parse in about 0.25 s); the error is still the first repeated key in document
  order, ahead of any later error. The whole top-level object is read before
  the check, so bound the input size as for any other document. The `Doc` owns copies of the member names and
  does not borrow `src`.
- `get_u63(doc: &Doc, name: &str) -> i64` — a top-level member as a nonnegative
  integer, or `-1` if it is absent at the top level or not a nonnegative integer
  (a string, object, array, bool, null, negative, fractional, or exponent value).
- `lookup_u63(doc: &Doc, name: &str) -> U63Lookup` — the typed form of the same
  lookup, without a sentinel (see [Typed integer lookup](#typed-integer-lookup)).
- `lookup_f64(doc: &Doc, name: &str) -> F64Lookup` — a top-level member as
  any JSON number (ADR 0202): `Value(x)` with the nearest `f64` (`-2.5`,
  `1e-3`, `7`), `Missing`, `Other` (not a number), or `TooLarge` (a number
  too large to be finite, such as `1e400`; a tiny one such as `1e-400` is
  `Value(0.0)`). An integer of any length is a `Value`, rounded to nearest
  (ADR 0205).
- `lookup_str(doc: &Doc, name: &str) -> StrLookup` — a top-level member as a
  string (ADR 0203): `Value(s)` with a copy of its decoded text (escapes and
  surrogate pairs decoded; valid UTF-8), `Missing`, `Other` (not a string), or
  `Invalid(offset)`, which a `Doc` from `parse` never gives: since ADR 0206
  `parse` rejects a document with any invalid string as `Syntax`. `parse`
  decodes every top-level string member, so the `Doc` holds a decoded copy of
  each.
- `kind(doc: &Doc, name: &str) -> Kind` — a top-level member's JSON kind
  (ADR 0207): `Missing`, `Null`, `Bool(b)`, `Number` (including one too large to
  be finite), `String`, `Array` or `Object`. Use it to route a value to the
  right lookup, or to reject an array or object, in one call:

  ```cave
  match kind(&doc, "score") {
      Number => {
          match lookup_f64(&doc, "score") {
              Value(x) => { print(x) }
              TooLarge => { print("too large") }
              Missing => {}
              Other => {}
          }
      }
      Array => { print("an array") }
      Object => { print("an object") }
      Missing => { print("no score") }
      Null => {}
      Bool(b) => {}
      String => {}
  }
  ```
- `get_literal(doc: &Doc, name: &str) -> Literal` — returns `True`, `False`,
  `Null`, `Missing`, or `Other` for a top-level literal name. `Other` covers
  every present value other than the three literals, including integers, strings,
  arrays and objects. Nested names are never looked up.
- `ParseError` — a typed enum, each variant carrying the byte offset: `NotObject`
  (top-level value isn't an object), `Syntax` (malformed JSON), `Overflow` (no longer
  produced: ADR 0205), `Duplicate` (a repeated top-level key),
  `Trailing` (non-whitespace after the top-level value), `TooDeep` (nesting past
  `max_depth()`), `EscapedKey` (a top-level member name contains `\` and is not a strict
  RFC 8259 string: a bad escape, an unpaired surrogate, a raw control byte or
  invalid UTF-8; a strict one is decoded, ADR 0204).
  `error_kind(e) -> i32` (1..7) and `error_offset(e) -> i32` read them.
- `max_depth() -> i32` — the maximum container nesting Quartz parses (**64**),
  counting the top-level object as depth 1. A document nested deeper is rejected with
  `TooDeep` **before** the parser recurses that far, so a small input packed with
  nested arrays or objects cannot exhaust the recursive parser's stack.

```
match parse(&body) {
    Ok(doc) => {
        let k = "sent"
        let v = get_u63(&doc, &k)   // >= 0, or -1 if absent / not a nonneg integer
    }
    Err(e) => { /* error_kind(e), error_offset(e) */ }
}
```

## Typed integer lookup

`lookup_u63` returns one of three `U63Lookup` outcomes:

- `Value(v)` — a top-level member with a stored nonnegative integer, exactly `v`;
- `Missing` — no top-level member has that name (including a name that occurs only
  inside a nested object);
- `Other` — the member is present with a string, boolean, null, array, object, or a
  negative (including `-0`), fractional, or exponent number.

```
match lookup_u63(&doc, &k) {
    Value(v) => { /* v >= 0 */ }
    Missing => { /* no such top-level member */ }
    Other => { /* present, but not a stored nonnegative integer */ }
}
```

**Ownership and cost.** The caller keeps ownership of the `Doc`. The call borrows
`doc` and `name` and returns a scalar result, with no allocation or mutation. It
is a linear scan of the stored top-level names, comparing lengths and then bytes,
so its cost is bounded by the number and lengths of those names.

**Failures.** Parse failures are `ParseError` results from `parse`, before any
lookup. The lookup adds no parse or allocation failure.

**Range.** The values `0` through `999999999999999999` (18 digits) are returned
exactly. A top-level integer of 19 or more digits, even one that would fit in
`i64` such as `9223372036854775807`, is `Other` for `lookup_u63` and `-1` for
`get_u63`; `lookup_f64` reads it, rounded to nearest. Before ADR 0205 (for owner
review) `parse` rejected such a document as `Overflow`.

**Validation.** Since ADR 0206 (for owner review) a successful `parse` means the
whole document is RFC 8259 JSON, every string strict (no bad escape, unpaired
surrogate, raw control byte or invalid UTF-8), within Quartz's limits: nesting
depth 64 and distinct top-level names (see [Scope and limits](#scope-and-limits)).
Duplicate names inside nested objects are not checked. An unpaired surrogate
escape (`"\ud800"`) is rejected, as in I-JSON (RFC 7493), though the RFC 8259
grammar allows it. Errors are reported in document order.

## Output escaping

The text appenders render stored text. Each one takes a **caller-owned**
output buffer through one exclusive borrow. It **appends** after the bytes already
in the buffer, never clears or rewrites them, and processes its input once, in
order. Repeated calls compose. The text is a `&str`, so the existing Cave contract
already guarantees valid UTF-8. An embedded NUL is ordinary data.

- `append_json_string(out: &mut bytes, text: &str)` appends **one complete, quoted
  JSON string token** (RFC 8259):
  - the opening and closing `"`;
  - `"` becomes `\"` and `\` becomes `\\`;
  - every byte U+0000..U+001F is escaped: `\b` `\t` `\n` `\f` `\r` for those five,
    and lowercase `\u00xx` for the rest, including NUL;
  - every other byte is copied unchanged, including `/`, DEL and all multibyte UTF-8.

  Empty text appends `""`. The call appends at most `2 + 6 * len(text)` bytes.
- `append_json_member_name(out: &mut bytes, name: &str)` appends the name using
  the same JSON string encoding, followed by one `:`. The caller supplies object
  delimiters, separators and values. It appends at most `3 + 6 * len(name)` bytes.
- `append_json_string_bounded(out: &mut bytes, text: &str, limit: i32) -> bool`
  and `append_json_member_name_bounded(out: &mut bytes, name: &str, limit: i32) -> bool`
  append the same standalone JSON bytes as their unbounded counterparts. `limit`
  caps the complete byte length including the existing prefix and, for a member,
  the colon. An exact fit returns `true`; a negative or insufficient limit
  returns `false` with the buffer unchanged. The input and existing output lengths
  must fit `i32`: `len` traps on larger lengths. Allocation or capacity failure
  still traps. These functions are for standalone JSON only, not HTML embedding.
- `append_json_bool(out: &mut bytes, value: bool)` appends `true` or `false`.
- `append_json_null(out: &mut bytes)` appends `null`.
  These literal appenders preserve the existing buffer and append 4 or 5 bytes;
  they compose with `append_json_string` in standalone JSON documents.
- `append_json_i64_bounded(out: &mut bytes, value: i64, limit: i32) -> bool`,
  `append_json_bool_bounded(out: &mut bytes, value: bool, limit: i32) -> bool`,
  and `append_json_null_bounded(out: &mut bytes, limit: i32) -> bool` append the
  same standalone JSON tokens as their unbounded counterparts. Exact fit succeeds;
  a negative or insufficient limit returns `false` without changing the buffer.
  Length and allocation failures retain the ordinary sequence traps.

  For all bounded JSON writers, `limit` counts the existing prefix and this call's
  output only; it reserves no space for separators or closing delimiters. A bounded
  member name does not reserve space for its value: if the scalar is refused, the
  name and colon remain in the buffer and the caller must handle that.
- `append_json_array_start(out: &mut bytes)`, `append_json_array_separator(out: &mut bytes)`,
  and `append_json_array_end(out: &mut bytes)` append `[`, `,`, and `]`, respectively.
  Each appends one byte. The caller supplies values and places separators between
  elements; these helpers do not validate array structure.
- `append_json_object_start(out: &mut bytes)`, `append_json_object_separator(out: &mut bytes)`,
  and `append_json_object_end(out: &mut bytes)` append `{`, `,`, and `}`, respectively.
  Each appends one byte. The caller supplies member names and values, places separators
  only between members, and ensures balanced delimiters; these helpers do not validate structure.
- `append_html_text(out: &mut bytes, text: &str)` appends text escaped for an
  **ordinary HTML text node** (element content such as `<p>…</p>`, `<li>…</li>`):
  - `&` becomes `&amp;`, `<` becomes `&lt;`, `>` becomes `&gt;`, `"` becomes
    `&quot;`, and `'` becomes `&#39;`;
  - U+0000 (NUL) becomes U+FFFD;
  - every other byte is copied unchanged, including all multibyte UTF-8.

  Entity-like input such as `&amp;` is treated as text and escaped again. Empty
  text appends nothing. The call appends at most `6 * len(text)` bytes.

- `append_html_text_element(out: &mut bytes, tag: &str, text: &str) -> bool`
  appends a complete element with escaped text for the exact lowercase tags `p`,
  `span`, and `div`. It returns `false` without changing `out` for every other
  tag, including strings containing attributes or markup. It accepts no attributes
  or raw markup; markup in `text` is escaped by `append_html_text`. Empty text
  produces an empty element. The caller must bound both input byte lengths and
  `len(out) + 13 + 6 * len(text)` to `i32::MAX`; allocation failure traps as
  for the other appenders.

- `append_html_text_list(out: &mut bytes, values: &[str], limit: i32) -> bool`
  appends `<ul>` with one `<li>` per value, each encoded by `append_html_text`.
  An empty list produces `<ul></ul>`. The nonnegative limit counts total output
  bytes, including the existing buffer; a negative or insufficient limit returns
  `false` without modifying it. An exact fit succeeds. Sequence and string
  lengths must fit `i32`; allocation failure traps. The helper scans the values
  once to check the bound and again to render them.

- `page_open(out: &mut bytes, heading: &str)` appends `<!DOCTYPE html>\n<html><head><meta charset="utf-8"><title>`, the escaped heading, `</title></head><body>\n<h1>`, the escaped heading again, and `</h1>\n`. The heading uses `append_html_text` in both positions. It appends at most `89 + 12 * len(heading)` bytes.
- `page_close(out: &mut bytes)` appends `</body></html>\n` (15 bytes). Both append to existing contents. The caller must bound the heading byte length and `len(out) + 89 + 12 * len(heading)` to `i32::MAX` before opening, and `len(out) + 15` before closing. Apply smaller application limits as appropriate.

- `page_open_bounded(out: &mut bytes, heading: &str, limit: i32) -> bool` and
  `page_close_bounded(out: &mut bytes, limit: i32) -> bool` are opt-in forms that
  append the same bytes as `page_open` and `page_close` under a caller-chosen cap.
  - `limit` counts **total** output bytes, including the existing buffer. An exact
    fit returns `true`. A negative or insufficient limit (including a buffer
    already over it) returns `false` without changing `out`.
  - The whole append is checked before anything is written. The opening counts
    89 fixed bytes plus the exact escaped heading **twice** (`&` 5, `<` and `>` 4,
    `"` 6, `'` 5, NUL 3 as U+FFFD, every other byte 1, so multibyte UTF-8 counts
    each byte). The closing counts 15. The check only subtracts from the remaining
    capacity, so it cannot overflow.
  - The lengths of `out` and `heading` must be representable by `i32`; `len`
    traps otherwise. The `12 * len(heading)` precondition of `page_open` does not
    apply to the bounded form: an opening that cannot fit is refused.
  - Allocation failure still traps; it is not reported as `false`.
  - The cap covers only that call. Content inserted between opening and closing
    is the caller's to bound, and a successful opening does not reserve room for
    the closing.

These helpers escape only the supplied heading; they do not escape arbitrary markup, attributes, URLs, scripts, or styles. Callers are responsible for the content inserted between the framing calls and its output context.


**Supported contexts.** The JSON appenders are for standalone JSON documents only,
such as an API response body. `append_html_text` is only for ordinary text nodes.
Neither one escapes for HTML **attribute values**, **URLs**, **`<script>`** or
**`<style>`** content, **comments**, other raw-text/RCDATA elements, or **inline
JSON embedded in HTML**. Do not use them there; those contexts need their own
encoders, which are not provided yet. JSON and HTML escaping are deliberately
separate: neither output is safe in the other's context.

**Sizes and failure.** The unbounded appenders do not enforce a size limit of their own. The
caller owns both limits below and must check them **before** calling them:

- **Input precondition:** the byte length of `text` must be at most
  **2,147,483,647** (`i32::MAX`). `len`, which both appenders use to bound their
  scan, returns `i32` (ADR 0013). A larger string is outside this contract; `len` traps instead of narrowing it.
- **Response precondition:** the final output length must also stay at most
  `i32::MAX`, so `len` and indexing can still address the whole response. The
  worst case is `len(out) + 2 + 6 * len(text)` for JSON and
  `len(out) + 6 * len(text)` for HTML. Applications should set much smaller
  request and response limits.
  For a member name, use `len(out) + 3 + 6 * len(name)`.
  For boolean and null literals, allow 5 and 4 bytes respectively; for
  `append_json_i64`, 20 bytes; for `append_json_f64`, 25 bytes. There is
  no bounded form of `append_json_f64` yet.
  Allow one byte for each array or object delimiter.

Within those bounds, the output grows through ordinary `push`, which uses sequence
growth (ADR 0013). If allocation or capacity overflow fails, the program traps with
the existing defined abort (exit 134). It does not return a recoverable error.

Trusted markup or JSON syntax is written as literals. Only the dynamic text passes
through an appender:

```
// `put(out, s)` appends trusted literal bytes unchanged.
var body: bytes = seq_new()
let open = "{\"name\":"
put(&mut body, &open)
append_json_string(&mut body, &user_name)   // e.g. O'Brien "ops" -> "O'Brien \"ops\""
let close = "}"
put(&mut body, &close)

var page: bytes = seq_new()
let li = "<li>"
put(&mut page, &li)
append_html_text(&mut page, &user_name)     // -> O&#39;Brien &quot;ops&quot;
let end = "</li>"
put(&mut page, &end)
```

## Runnable JSON object example

[`examples/quartz_json_object.cave`](../../examples/quartz_json_object.cave) composes
member names, a string, an integer, a boolean and null into one standalone object.
From the repository root, build and run it with:

```sh
cargo run -p cave-cli -- build --dep quartz=packages/quartz/src examples/quartz_json_object.cave -o /tmp/quartz-json-object
/tmp/quartz-json-object
```

The fixed inputs are small: their combined string byte length is under 64 bytes.
Allowing six output bytes per input byte, three per member name, two for the
string token, 20 for the integer, five for the boolean, four for null, and five
for punctuation bounds this example's output below 432 bytes. For variable input,
check each input and the cumulative worst-case output against `i32::MAX` before
appending, and use smaller application limits. Allocation failure still traps.
The output is standalone JSON; it is not encoded for embedding in HTML.

For example, the caller controls separators and may append empty or populated arrays:

```cave
var body: bytes = seq_new()
append_json_array_start(&mut body)
append_json_array_end(&mut body) // []
// In a separate buffer:
var values: bytes = seq_new()
append_json_array_start(&mut values)
append_json_bool(&mut values, true)
append_json_array_separator(&mut values) // only between elements
append_json_null(&mut values)
append_json_array_end(&mut values) // [true,null]
```

## Scope and limits

The reader walks the whole document structurally and retains top-level nonnegative
integers, every top-level number as an `f64`, every top-level string strictly
decoded, and the three boolean/null literals for lookup. Other values are skipped,
while their keys are retained for duplicate detection and `Other`. `parse` checks
every string strictly, nested ones included, and rejects a bad one as `Syntax` at
the offending byte (ADR 0206); nested strings are checked but never decoded. There is no
general value tree, nested-value access, or schema support. Nesting is
bounded by `max_depth()` (64, which RFC 8259 permits a parser to set). A top-level
member name with escapes is decoded strictly, and the decoded name is the key, for
lookups and for duplicate detection; one that does not decode is `EscapedKey` (ADR
0204). Nested keys and string values are checked but not decoded.

## Verification

Exercised through its first consumer, the tui counts viewer in Cave's source repository, in
`crates/cave-cli/tests/e2e.rs` (the `parse` diagnostic verb and a PTY test): reordered
fields map correctly; a counter name only inside a nested object is not a top-level
field; a duplicate key is `Duplicate`; a counter of 19 or more digits is rejected as not a
nonnegative integer (ADR 0205); trailing
garbage is `Trailing`; a non-object top level is `NotObject`; a missing value is
`Syntax`; and an invalid response leaves the viewer's previous values intact.

The output appenders are covered by `crates/cave-cli/tests/quartz_output.rs`. Those
tests build Cave consumers through `cave build --dep quartz=...` and compare the
emitted bytes exactly against independently written expectations. The cases cover:

- empty, ordinary, and multibyte text;
- quotes and backslashes;
- all 32 JSON control bytes, including embedded NUL;
- HTML metacharacters and entity-like input;
- a composed JSON object and HTML fragment;
- boolean and null tokens after a prefix and in a JSON document parsed independently
  when Python 3 is available (the exact-byte checks still run without it);
- 400 repeated appends after a prefix, which force buffer growth;
- the same growth fixture under ASan and UBSan with both `heap` and
  `data-stack-all` placement;
- rejection of `&bytes` as the text argument.
- signed integer tokens including zero, both signs, and both i64 endpoints, composed
  after existing bytes.

## Proposed confined templates

The proposed, unimplemented text-only template subset and its executable reference
fixtures are described in the A3 template contract (`docs/ai/TEMPLATE_SUBSET.md` in Cave's source repository).
Attribute interpolation is rejected; the existing HTML text escaper does not provide
an attribute-context guarantee.

## Strict string token decoder

`decode_json_string_into(src: &bytes, start: i32, limit: i32, out: &mut bytes) -> Result<i32, JsonStringError>`
does the same, appending the decoded text to `out` and returning the end offset, so
the bytes need no copy out of a `JsonString` (a field cannot be moved out of a
struct, E0503). `limit` counts `len(out)` too; pass an empty buffer for the same
limit. On an error `out` may hold a partial prefix.

`decode_json_string(src: &bytes, start: i32, limit: i32) -> Result<JsonString, JsonStringError>`
independently decodes one quoted JSON string token at the byte offset `start`.
On success, `JsonString.value` owns the decoded UTF-8 bytes and `JsonString.end`
is the offset after the closing quote; subsequent input is not examined. All JSON
escapes and paired UTF-16 surrogate escapes are supported. Raw UTF-8 must be
well-formed and encode Unicode scalar values. Raw control bytes are rejected.
`limit` bounds the decoded byte length; an exact fit succeeds. The source length
must fit i32 (`len` otherwise traps); allocation failure traps. No partial output
is returned on error. `parse` uses the same checks for every string (ADR 0206).

Each `JsonStringError` carries a byte offset: `Start` is the supplied invalid
start, `Limit` is the beginning of the character that would exceed the limit
(or start for a negative limit), `Unterminated` is the end of input, `Escape`
is the unknown escape letter, `Hex` is the invalid or missing hex digit,
`Surrogate` is the backslash beginning the unpaired code unit, `Control` is the
raw control byte, and `Utf8` is the invalid leading or continuation byte. For an
invalid UTF-8 scalar encoding or truncated sequence, `Utf8` identifies its lead
byte. Errors are reported as encountered during decoding; the limit may therefore
be reported before a later malformed token.
