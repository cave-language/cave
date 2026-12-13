# ADR 0204: Quartz decodes escaped top-level names (for owner review)

Status: Adopted (2026-12-11), for owner review. Supersedes ADR 0059's
escaped-name policy; its depth limit stands. A Quarry behaviour change:
revert the commit to restore the old policy.

## Context

ADR 0059 rejected any top-level member name containing `\`, as
`EscapedKey`. Quartz could not decode names then, so an escaped spelling
(`"\u0073ent"`) could have slipped past duplicate detection as a
different key. Since then:
- Quartz has a strict decoder (`decode_json_string`);
- the reasoning behind the rejection no longer applies;
- in beta journey 12, both models wrote their own JSON validator rather
  than use `quartz::parse` (559 and 832 lines). Escaped names were one of
  the RFC 8259 inputs `parse` refused, and the task required them.

They also hit E0503 getting the bytes out of a `JsonString`, so had to copy
them.

## Decision

- **Escaped names are decoded.** A top-level name containing `\` is
  decoded strictly, and the decoded bytes are the key: for `get_u63`,
  `lookup_u63`, `lookup_f64`, `lookup_str`, `get_literal`, and for
  duplicate detection. So `{"sent":1,"\u0073ent":2}` is `Duplicate` at the
  second name.
- **A name that contains `\` but is not a strict RFC 8259 string** is still
  `EscapedKey`, at the name's offset. That covers a bad escape, an unpaired
  surrogate, and a raw control byte or invalid UTF-8 anywhere in the name.
  A name without `\` is taken as its raw bytes, as before. A decoded name
  is always valid UTF-8, so it can never equal a raw name that is not
  (review AA).
- **`decode_json_string_into(src, start, limit, out)`** is now public. It
  appends the decoded text to a caller's buffer and returns the end offset.
  `parse` already used it internally.

## Unchanged

- **Integers:** a nonnegative integer of more than 18 digits is still
  `Overflow` here. That was decided separately: ADR 0205 (for owner review)
  now parses such integers.
- **Depth:** the limit stays at 64, which RFC 8259 §9 permits.
- **Nested names** are still skipped without decoding. (Since ADR 0206
  they are checked strictly, though still not decoded.)

## Compatibility

Only documents that were `EscapedKey` errors change: they now parse, or
become `Duplicate`. A 7,054-document corpus run through this commit and
its parent differs only in the 21 documents the parent rejected as
`EscapedKey`. Tests that pinned the old rejection now pin the new
behaviour (`tui_quartz_reader_structural_cases` and the Quartz literal
cases), and a name that does not decode is still `EscapedKey`.

## Evidence

`json_escaped_keys_are_decoded` covers:
- an escaped `host` and `sent` read back by name;
- an escaped duplicate in either order, reported as `Duplicate` at the
  second name;
- `\x` and an unpaired `\ud800` reported as `EscapedKey` at offset 1;
- a surrogate-pair name;
- an escaped quote, which makes the name a different key.

Its backslashes are built at runtime, so no tool can decode the escapes in
the test source.
