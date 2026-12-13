# ADR 0107 — A2: a note when an unseen module is loaded elsewhere

**Status:** Adopted (2026-12-07).

## Context

The A2 multi-module evaluation (`docs/ai/evaluations.md`, 2026-12) gave a
fresh agent on a different model (Sonnet) an app that depends on `billing`.
Billing's API takes and returns `money::Amount`, and `money` is billing's
own sibling module. The agent found the type with
`--from billing --inspect money`. But writing `money::Amount` in the app
gave E0600 or E0601, with nothing saying why. The agent guessed the fix,
`--dep money=lib`. It also found that `cave analyze --help` was rejected as
an unknown option.

## Decision

**A note on E0600 and E0601.** After loading and linking, the frontend adds
a note to each of these diagnostics when exactly one non-built-in file of
that module name was loaded through some other module, and that file is not
the entry. The note names that
file and its workspace id, then says how this package can bind it:
- **with `--dep`:** "also pass `--dep <name>=<dir>`". The argument is quoted
  if it contains anything but plain path characters, and is escaped like
  other untrusted text.
- **with `--dep-edge`, as Quarry forwards:** "declare it as a dependency of
  this package".

**It is a note, not a fix.**
- A `--dep` binding is global: it reaches every module that has no scoped
  binding.
- With exactly one loaded file of that name, every module that resolved the
  name to a file resolved it to that file. Binding it globally gives those
  modules the same file. It can also give the name to a module that failed
  to resolve it, which was an error before.
- Nothing is applied automatically, and the JSON `fix` stays null.

**When there is no note:**
- the name was loaded from two or more different files, so the right one is
  ambiguous;
- the name was never loaded.

**Per-command help.** `cave <command> --help` or `-h`, as the first argument
after the command, prints the same help as `cave --help` (on stderr, exit 0; ADR 0158 moved requested help to stdout)
for `check`, `build`, `ir`, `analyze` and `capabilities`. Other commands
are dispatched earlier and are unchanged.

**API.** `Diagnostics` gains `len` and `get_mut`, so a note can be added
once loading is complete.

## Alternatives

- **Make referenced modules visible to the importer automatically.**
  Rejected: it would change which programs are valid, and ADR 0034 makes
  undeclared dependencies an error on purpose.
- **A machine-applicable fix.** Rejected: the edit is to the build command,
  not the source, and its global reach needs a person's judgement.
- **Follow referenced types into `--context` bundles.** Deferred. The
  evaluation showed the agent reached the type with `--from`. What it lacked
  was the binding.

## Verification

Test `unseen_module_loaded_elsewhere_gets_a_note`:
- the note for a direct reference (E0601) and for a `use` (E0600), in JSON
  and in human output, with a library path containing a space (so the
  argument is quoted);
- following the note makes the program check;
- no note when two different `money` files are loaded.

Test `command_help_flag_prints_help` covers `--help` and `-h` for five
commands.

## Amendment: review of bbbe7bb

The review asked for changes. Fixed:

- **F1: the entry was offered.** If the entry is `money.cave` and a library
  it reaches uses `money`, the note named the entry and suggested
  `--dep money=<entry dir>`. That always makes an import cycle (E0604).
  The first fix (a1eb179) simply excluded the entry. Its re-review (G1)
  showed that was wrong: with the entry and one other `money` file loaded,
  the note then pointed at the other file, and following it rebound the
  entry's own `money::f()`. The program checked but exited 100 instead of 1.
  Now there is **no note when any loaded file of that name is the entry**.
  The test covers both cases.
- **F2: the `--dep-edge` wording was untested.** A mutant that removed it
  survived. The test now checks the scoped wording.
- **F3: a path needing escaping got a wrong command.** A path with a control
  character or invalid UTF-8 produced a `--dep` that names a different
  directory. In that case the note now says to bind the module to that
  file's directory, without printing a command.
- **F6: checking could crash.** Found by the review, and older than this
  change: a non-UTF-8 argument to `check`, `build`, `analyze` or `ir`
  panicked in `std::env::args()`, which breaks the ruling that checking
  never crashes. It is now a usage error, exit 2, naming the argument
  (counted from the command) with a lossy, escaped rendering. Test:
  `non_utf8_argument_is_a_usage_error`.

Recorded, not changed:
- **F4: two notes can disagree.** If a dependency directory has
  `Option.cave` and the app writes `Option::Some(1)`, E0601 gets both this
  note and the std-import note. The case is contrived.
- **F5: `run` and `search` lack `--help`.** They keep their own early
  argument handling. (Resolved by ADR 0158: every command now accepts
  `--help` and `-h` as its first argument.)

The reviews confirmed the note's main claim. When exactly one non-entry
file of that name is loaded, following the note never rebinds a module that
already resolved, and never binds a different file. It checked scoped edges mixed with global deps, symlinked
directories, a bare-filename entry, an importer that is itself a
dependency, and enum precedence.

