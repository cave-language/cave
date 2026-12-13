# ADR 0206: Quartz `parse` checks every string strictly (for owner review)

Status: Adopted (2026-12-11), for owner review. A Quarry behaviour change:
revert the commit to restore the old, lenient scan.

## Context

`parse` checked the structure of a whole document, but it skipped string
contents. The only strings it checked were top-level names containing `\`
(ADR 0204), and `lookup_str` checked a top-level value when asked (ADR
0203). As a result:
- `{"a":["\x"]}`, a raw control byte, invalid UTF-8 or an unpaired
  surrogate inside a nested value all parsed;
- a successful `parse` did not mean the input was JSON.

In beta journey 12, both models wrote their own validators instead of
using `parse` (559 and 832 lines, per their reports). Per its report,
Haiku found that `parse` accepted invalid nested strings and raw control
characters, so it was not a validator.

## Decision

- **`parse` checks every string strictly.** That covers names and values,
  at every depth, against the same rules as `decode_json_string`:
  - only the escapes `\" \\ \/ \b \f \n \r \t \uXXXX`, with surrogates
    paired;
  - no raw byte below 0x20;
  - well-formed UTF-8 that encodes Unicode scalar values.

  That is stricter than the RFC 8259 grammar in one respect: the grammar
  allows any `\uXXXX`, including an unpaired surrogate such as
  `"\ud800"`, and only warns about it (§8.2). Python's `json` and
  JavaScript's `JSON.parse` accept one (review AD). Quartz rejects it, as
  I-JSON (RFC 7493) does and as `decode_json_string` already did, because
  the text cannot be valid UTF-8.
- **A failure is `Syntax`**, at the offending byte: the escape letter, the
  surrogate escape's backslash, the control byte, or the bad UTF-8 byte.
  - An unterminated string whose contents are otherwise valid is still
    `Syntax` at its opening quote. If its contents have an error first
    (`"\u12` at end of input), that error is reported instead.
  - Errors are reported in document order. A bad string before a
    duplicate name is reported instead of `Duplicate`: `{"a":"\x","a":1}`
    is `Syntax` at 7, where the parent reported `Duplicate`. A duplicate
    found first still wins.
  - A top-level name containing `\` that does not decode is still
    `EscapedKey` (ADR 0204).
- **Implementation:** one scanner, `json_string_core`, serves both
  decoding and checking. When checking, it appends nothing.
- **`StrLookup::Invalid` stays** so that existing matches compile, but a
  `Doc` from `parse` never produces it.

## Compatibility

Only documents with an invalid string change, from parsed to `Syntax`.
- **Corpus:** in a 7,054-document corpus compared with the parent commit,
  one document differs: `{"a":"␁"}`, where `␁` stands for a raw 0x01 byte.
- **Targeted fuzz:** 4,500 documents with nested strings, bad escapes,
  control bytes, invalid UTF-8 and lone surrogates. Among the documents
  the parent parsed, the new verdict matched a strict Python model
  (`json.loads` keeping every pair, plus UTF-8 encoding of every string)
  with 0 mismatches.
- **Cost:** about 40 ms on a 23 MB string-heavy document (0.20 s before,
  0.24 s after), and no measurable change on a 1.5 MB, 100,000-member
  document.

## Limits

Duplicate names inside nested objects are still not checked, and nesting
is still limited to 64 levels.

## Evidence

`json_parse_checks_every_string` pins the error offsets for:
- a bad escape in an array and in a nested name;
- an unpaired surrogate;
- raw control bytes in a value and in a top-level name;
- invalid and surrogate-encoding UTF-8 (`ED A0 80`);
- an unterminated string;
- an undecodable escaped top-level name (`EscapedKey`).

It also includes valid nested escapes, surrogate pairs and raw UTF-8.

`json_lookup_str_matches_python` now expects its invalid document to be a
parse error.
