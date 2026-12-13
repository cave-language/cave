# ADR 0158 — Requested help goes to stdout

**Status:** Adopted (2026-12-08). Amends the help-stream detail of ADR 0107.

## Context

The counter-service evaluation (2026-12-08) reported that
`cave analyze --help` "prints the top-level usage". That much is by design:
ADR 0107 makes every `cave <command> --help` print the full help, which lists
each command's options.

The real problem was the stream:
- requested help went to **stderr** with exit 0;
- so `cave analyze --help | grep inspect` and `| head` found nothing;
- an agent or script capturing stdout saw an empty result from a successful
  command.

## Decision

- **Requested help goes to stdout with exit 0, and nothing goes to stderr.**
  This covers `cave --help`, `-h`, `help`, and `cave <check|build|ir|analyze|capabilities> --help` or `-h`.
- **A bare `cave` with no command is a usage error.** It prints the same help
  to **stderr** and exits **2**, as before.
- **The help text is unchanged.**
- **Commands dispatched earlier** (`run`, `search`, `explain`, `verify`,
  `api-diff`, `repair-preview`) also print the help on stdout with exit 0 when
  `--help` or `-h` is the first argument after the command. These were usage
  errors before (review of e2d484c). Their other argument handling is
  unchanged: for example, `--help` later on a `run` line still goes to the
  program after `--`. A file operand literally named `-h` or `--help` in
  first position now needs a path prefix, such as `./-h`.

## Alternatives

- **Keep stderr:** that breaks the ordinary `--help | grep` convention.
  Rejected.
- **Per-command help text:** possible later. The full help is still the one
  place that lists everything.

## Tests

- **`requested_help_is_on_stdout_and_a_bare_cave_is_a_usage_error`:** five
  forms of requested help give exit 0, empty stderr and the complete text on
  stdout. A bare `cave` gives exit 2, empty stdout and the usage text on
  stderr.
- **Existing tests** that read requested help now read stdout.
