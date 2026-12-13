# ADR 0164 — `cave build` writes its C file in its build directory

**Status:** Adopted (2026-12-09). Amends the native build's file handling
(M1, ccebf85). The private build directory comes from the reserved-temp-
directory hardening (9a01c69), which followed the atomic-publish change
(c58d37a).

## Context

Documenting where `cave build` writes temporary files (review of 7c922ef)
found that it wrote the generated C to the output path with its extension
replaced by `.c`, **beside the output**, and deleted it after compiling unless
`--keep-c` was given. So `cave build m.cave -o app` overwrote and then deleted
an existing `app.c`, as did `-o app.bin`. That file can be the user's own C
source: an FFI helper (ADR 0024) named after the program is a natural
layout. The reviewer reproduced it with a sentinel file.

The build already had a private directory for linking, reserved with
`create_dir` beside the output, so the C file had a safe place to go.

## Decision

- **Without `--keep-c`,** the C file is written as `prog.c` inside the
  private build directory and removed with it. Nothing beside the output is
  created or changed except the output itself.
- **With `--keep-c`,** the behaviour is unchanged: the C file is written
  beside the output with the extension replaced (`app.bin` gives `app.c`),
  overwriting a file of that name, and kept. The user asked for that file.
- **A failure to write the C file** now also removes the build directory.
- **The C compiler's failure message** no longer says "re-run with
  --keep-c": `cave run` ignores that flag, and without it the named file is
  already gone. With `cave build --keep-c` it says the file is "kept for
  inspection"; otherwise, and for `cave run`, it says the file is removed
  after a failed build and that `cave build --keep-c` keeps it beside the
  output. `cc_compile` now takes the build `Options` and whether the file is
  kept.

## Alternatives

- **Refuse to build when `<output>.c` exists:** it would break every rebuild
  that used `--keep-c` before, and still needs the safe location for the
  normal case.
- **Name the kept file `<output>.c` by appending:** a change to `--keep-c`'s
  output name for no safety gain, since the user asked for it.

## Tests

- **`build_leaves_an_existing_c_file_beside_the_output_alone`**
  (`crates/cave-cli/tests/e2e.rs`):
  - a user's `app.c` survives `-o app` and `-o app.bin`, byte for byte, and
    only the outputs appear beside it;
  - the built program runs (exit 7);
  - `--keep-c` with `-o app.bin` writes `app.c` containing the generated
    `main`.
  - Without the fix, the test fails.
- **`c_compiler_failure_says_whether_the_c_file_is_kept`**: with a C compiler
  that always fails, `cave build` without `--keep-c` names a removed file and
  leaves the output directory empty, `--keep-c` says "kept for inspection"
  and keeps `app.c`, and `cave run` gives the removed form.
