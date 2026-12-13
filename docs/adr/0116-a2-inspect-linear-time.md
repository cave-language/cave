# ADR 0116 — A2: module listings in linear time

**Status:** Adopted (2026-12-08).

## Context

While reviewing ADR 0115, a reviewer measured `--inspect <module>` as
quadratic in a module's size: doubling 1500 declarations to 3000 took four
times as long. Two per-declaration lookups each scanned the whole file:
- **`offset_line_col`**, called for every public declaration in
  `collect_public_api`, counted newlines from the start of the file.
- **`doc_above`** (ADR 0108) split the whole file into lines on every call.
  The JSON module listing calls it for every declaration.

Release-build timings before the change, for a generated module:

| declarations | human | `--json` |
|---|---|---|
| 3000 | 0.10 s | 0.29 s |
| 6000 | 0.34 s | 1.16 s |

`--context` and `--workspace` share `collect_public_api`.

## Decision

A `LineIndex` holds the byte offset of each line start. It is built once
per module listing.
- **`line_col`** uses a binary search, and gives exactly the
  `offset_line_col` result.
- **`line(i)`** returns a line without its `\n`, the same split
  `doc_above` used.
- **`doc_above`** is now a wrapper over `doc_above_in(&LineIndex, …)`.
  Single-symbol paths keep calling the wrappers, which cost one scan each.
- **`collect_public_api`** and the JSON module listing build one index and
  use it for every declaration.

After the change:

| declarations | human | `--json` |
|---|---|---|
| 3000 | 0.022 s | 0.027 s |
| 6000 | 0.046 s | 0.048 s |
| 12000 | 0.086 s | 0.091 s |

## Verification

- **Unit test `line_index_matches_whole_file_scans`.** It uses the original
  implementations as oracles. It checks `line_col` at every char-boundary
  offset (and past the end), and `doc_above_in` at every line and at every
  column up to the text's length plus 2.
  The inputs are an empty text, bare newlines, CRLF, `////`, non-ASCII doc
  text, and indented `pub`.
- **Byte-identical output.** The previous binary (the gated d2d6f19) and the
  new one were compared on:
  - `--inspect` of all 12 built-in modules;
  - a 300-declaration documented module, in human and JSON form;
  - four single symbols;
  - a `--context` bundle.

  All outputs were identical.
