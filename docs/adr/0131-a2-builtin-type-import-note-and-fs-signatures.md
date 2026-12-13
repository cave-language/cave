# ADR 0131 — A2: note for importing a built-in type; `File`/`read_file`/prefix docs

**Status:** Adopted (2026-12-08).

## Context

An A2 evaluation (`docs/ai/evaluations.md`, 2026-12, log scan on Haiku)
wrote `use fs::File`. It got E0602, "module `fs` has no public item
`File`", with no note, and read that as "`File` is private". `File` is a
built-in type, like `str`. The same message appears for `use std::str` or
`use fs::bytes`.

The agent also inferred `read_file`'s `i64` return from a recipe, and
compared byte codes by hand for a prefix test. `std::bytes_starts_with_str`
exists but was not in the reference.

## Decision

1. **E0602 note.** When the item named in a `use` is not found and is a
   built-in type name (`i32`, `i64`, `u8`, `bool`, `bytes`, `str`, `File`),
   E0602 adds: "`X` is a built-in type: it is in scope everywhere without a
   `use`; remove this `use`".
   - It is a note, not a fix: the edit would delete a line, and the
     existing E0602 fixes are not extended here.
   - A qualified path to one in a type (`fs::File`) gets the note "write
     `File` alone" (review).
2. **Reference, `File` section:**
   - `File` is a built-in type name, written without a `use`;
   - `read_file(f: &File, buf: &mut bytes) -> i64`: the count, `0` at EOF,
     `-1` on error. An empty buffer also returns `0` at any position, so
     the buffer must be sized first (review AH1);
   - `--inspect fs` lists every signature.
3. **Reference:** a `std::bytes_starts_with_str` section. It says the check
   is at the buffer start only, and how to test a line inside a larger
   buffer.

**Not changed.** Many public `net`/`sqlite`/`http`/`tls`/`proc` functions are
not in the prose. The reference sends agents to `--inspect <module>` for
those, by design.

## Verification

Test `use_of_builtin_type_gets_a_note`:
- `use fs::File` gets the note;
- a program writing `File` without a `use` checks clean;
- `std::bytes_starts_with_str` behaves as documented.
