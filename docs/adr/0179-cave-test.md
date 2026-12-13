# ADR 0179 — `cave test`

**Status:** Adopted (2026-12-10), for owner review. Part of the owner's
request on the night of 2026-12-10 to bridge the gap to the beta. Tooling,
not a language change: the language is unchanged. One commit.

## Context

There was no way to run tests written in Cave. Agents and users wrote a
`main` that printed values and compared the output by hand or with a
script. CLAUDE.md §4.2 lists `cave test` as a target interface, and a
founder's application needs a test loop an agent can drive. Quarry is the
eventual home of project-level testing; this is the file-level primitive
it can build on.

## Decision

`cave test <file.cave> [--filter TEXT] [--timeout SECS] [build options]`:

- **A test** is a top-level `fn test_NAME()` of the file, with no
  parameters and no type parameters, returning `bool` (passes on `true`)
  or nothing (passes unless the program stops). A `test_` function with any
  other signature is an error before anything runs, so a test is never
  skipped silently.
- **Isolation:** the file is compiled once. Its `main`, if any, is renamed
  in the compiled copy (the file on disk is not changed), and a generated
  `main` runs test `k` when the program receives `k` arguments. Each test
  runs in its own process, with stdin closed and output captured, so a
  runtime error, an exit or a hang (killed after `--timeout`, default 60
  seconds) fails only that test.
- **Report:** one line per test, `test NAME ... ok` or `... FAILED (reason)`
  (returned false, stopped: runtime error, exit N, killed by a signal, no
  result after N s), with the failed test's stdout and stderr, then `test
  result: P passed; F failed[; N filtered out]`.
- **Exit status:** 0 when every selected test passes; 1 when one fails, the
  file does not check, or no test is selected (a filter matching nothing,
  or a file with no tests).

The generated entry point goes through the ordinary frontend (with the
same source-override mechanism fix validation uses), so tests are checked,
borrow-checked and compiled exactly like `cave build`.

## Alternatives

- **An attribute (`#[test]`):** Cave has no attributes; a naming
  convention needs none and is easy for models to follow.
- **One process for all tests:** a trap would end the run; per-process runs
  cost one `fork`/`exec` per test, small next to the C compile.
- **A runner written in Cave (Quarry):** preferred long-term; it needs the
  compiler to expose the test list and to compile a generated entry point,
  which this command already does. A `quarry test` can wrap it.

## Limitations

Tests in one file only; no parallelism, fixtures, setup or per-test
timeouts; the test order is the file order.

## Tests

`cave_test_runs_each_test_in_its_own_process`: pass, `false`, trap and
hang (with `--timeout 2`) in one file; output shown only for failures;
`--filter`; the file's own `main` unchanged under `cave run`, including a
helper it calls; no tests, two bad signatures and a type error each exit 1.

## Amendment (review, 2026-12-11)

A test that forked left a child holding the output pipes, and `cave test`
waited on them forever, past `--timeout`. Each test now carries a unique
`CAVE_TEST_RUN` token in its environment, which its descendants inherit.
When the test returns or times out, every process carrying the token is
killed (found through `/proc/*/environ`, the user's own processes only),
and the pipes are drained for at most two more seconds. A first version
put each test in its own process group instead. Review showed that Ctrl-C
then left a hanging test running, so tests stay in `cave test`'s group.
A process that clears its environment, or a platform without `/proc`, is
not found, and the bounded drain still keeps `cave test` from hanging.
Tests: `cave_test_is_not_held_open_by_a_forked_child`,
`interrupting_cave_test_stops_the_running_test`.

Known, not fixed here (review info):
- Diagnostics are reported against the source with `main` renamed, so a
  column on `main`'s line can be off.
- A test that calls `main()` fails to build; that is the existing
  `main()` call gap.
- `test_` functions in sibling modules are not run.

## Amendment (2026-12-11): bounded output

Review E found that a failing test's output was echoed in full; one test
wrote 1.8 GB. `cave test` now keeps the last 64 KiB of each of a test's
stdout and stderr, starting at a line, and prints `... (N earlier bytes not
shown)` before it. The rest is read and discarded, so a loud test neither
blocks on a full pipe nor fills memory. Test:
`cave_test_shows_only_the_tail_of_a_loud_failure`.
