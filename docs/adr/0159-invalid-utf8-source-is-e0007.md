# ADR 0159 — A source file that is not UTF-8 is an error in the code (E0007)

**Status:** Adopted (2026-12-09).

## Context

Cave source is UTF-8 (grammar, "Lexical structure"). A source file that was not
UTF-8 was treated as an unreadable file:
- `cave check`, `build`, `run`, `ir` and `analyze` printed
  `cave: error: cannot read `f.cave`: stream did not contain valid UTF-8`;
- they exited **2**, the status for usage errors and internal compiler errors;
- they gave no position and no code, and `--json` printed nothing on stdout.

The file was there and readable: the problem was its content. Since
d529db1, Quarry says "check reported errors" only for exit status 1, so this
case got Quarry's "the compiler failed" message. The review of d529db1 found
it, and fe3c5a9 documented it as an exception.

## Decision

- **New diagnostic `E0007`.** Its message is "source file is not valid UTF-8:
  byte 0xNN at offset N", and it has a note telling the user to re-save the
  file as UTF-8.
- **Where it points.** The span is empty, at the first byte that does not
  begin or continue a UTF-8 character. The offset is counted within that
  file, as for every span.
- **What is shown.** The source map keeps only the file's valid prefix, so a
  rendered snippet or column never reaches into the invalid bytes.
- **It applies to the entry file and to every loaded module file.** Loading
  stops at the first such file, so its importers do not add errors that only
  follow from it.
- **The command exits 1** like any other error in the code. `--json` reports
  the diagnostic, and Quarry says "check reported errors".
- **Still exit 2:** a file that is truly unreadable (missing, a directory, or
  permission denied) keeps "cannot read".
- **Module-scope queries keep their own handling:**
  - `--inspect`, `--export` and `--context` read module sources themselves and
    report `module-source-unreadable` for such a file, as before;
  - `--workspace` reports `"errors":1`.

- **No fix is certified while `E0007` is present** (review of 981359b). The
  repair re-check checks every loaded file's text in memory, and an `E0007`
  file has only its valid prefix there. A fix could otherwise be certified for
  a program that still fails.
- **`--workspace`** does not list a file that stopped the load, or any module
  after it.

## Alternatives

- **Replace each invalid sequence with U+FFFD and parse on.** Rejected. The
  offsets after the first invalid byte would no longer be the file's bytes,
  which breaks the byte-offset contract of `--json`. It would also add an
  E0001 for an invalid byte outside a comment or string.
- **Keep exit 2 and document it.** That was fe3c5a9. It misreports a
  content error as a tool failure.

## Tests

- **`invalid_utf8_source_is_e0007_at_the_first_bad_byte`:**
  - the entry file under check, build, ir and run: exit 1, with the line,
    column and offset;
  - `--json`: the code, an empty byte range, and `errors: 1`;
  - a raw byte inside a string literal;
  - a sibling module;
  - `cave explain E0007`.
- **`quarry_check_reports_invalid_utf8_as_errors_in_the_code`.**
- **`no_fix_is_certified_while_a_module_is_not_utf8`.** An entry missing its
  `}` and a non-UTF-8 module: E0100 gets no fix.
