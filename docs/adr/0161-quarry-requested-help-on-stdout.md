# ADR 0161 — Quarry's requested help goes to stdout

**Status:** Adopted (2026-12-09). Applies ADR 0158's rule for `cave` to Quarry.

## Context

The Quarry package-extraction evaluation (2026-12-09) reported that Quarry's
help "shows usage lines only" and doesn't point to the documentation.
Checking it showed the same problem ADR 0158 fixed for `cave`:
- `quarry --help` printed the usage on **stderr** and exited **2**;
- so `quarry --help | grep` and `| head` found nothing, and a script could not
  tell asking for help apart from a mistake.

## Decision

- **Requested help goes to stdout with exit 0, and nothing goes to stderr.**
  This covers `quarry --help`, `-h` and `help`, and `quarry <command> --help`
  or `-h` where `<command>` is one of `build`, `graph`, `capabilities`,
  `search`, `check` and `analyze`, and the help flag comes straight after it.
- **Anything after the help word is ignored:** `quarry help build` and
  `quarry --help extra` print the help and exit 0, as `cave help build` does.
- **Usage errors are unchanged:** stderr, exit 2. That includes a bare
  `quarry`, an unknown command (even with `--help`), and `--help` anywhere
  later on the line.
- **The usage text gains one line:** `docs: docs/quarry-workflow.md in the
  Cave repository`, on both streams.

## Alternatives

- **Per-command help text:** possible later, as for `cave`.
- **Treat `--help` anywhere on the line as help:** a manifest or file argument
  could then never be named `--help`. Rejected, as in ADR 0158.

## Tests

- **`quarry_requested_help_is_on_stdout`** (`crates/cave-cli/tests/e2e.rs`):
  nine forms give exit 0, empty stderr, and the usage plus the docs line on
  stdout. A bare `quarry` gives exit 2 and empty stdout.
- **`quarry_usage_on_missing_or_bad_args`** gains `mystery --help` and a
  `--help` after other flags, both still usage errors.
