# Cave AI-usability evaluation corpus

This directory contains generation and repair tasks over the implemented Cave
subset (`../language-reference.md`). The goal is to measure correct, safe Cave,
not merely compilation. No model evaluations have been run; model-measured
results remain pending. Future evaluations must record model identifiers, supplied
documentation, tool access, token budgets and sampling settings, keeping tasks
separate from answers.

## Offline single-answer scoring

```sh
python3 docs/ai/eval/grade.py gen-sum answer.cave ./target/debug/cave
```

The positional arguments are task ID, answer file and Cave executable. Paths are
resolved from the caller's working directory. The answer must be a single-file
program: sibling-module imports are not copied. The grader copies it to a temporary
workspace, runs `cave check`, `cave build` with an explicit output, and then runs
the executable directly. All specified oracles must match: stdout is compared as
raw bytes against the UTF-8 encoded corpus value, without newline conversion or
trimming; exit is the native process exit code. Compiler failure can never satisfy
an exit oracle. Passing means only that the oracle matched, not that a repair
preserved intent: `return 1` alone satisfies `repair-assign-let`.

The script uses Python as a bootstrap exception to the Cave-first preference. It
makes no provider or network calls. It executes **locally trusted code with the
caller's privileges**, including compiler and program subprocesses. Temporary
files, a separate working directory and timeouts are resource controls, **not a
security sandbox**; do not use it on untrusted answers or compilers. The grader
itself leaves the input and checkout untouched, but executed code can access them.

Each process has a default 10-second timeout and a 1,048,576-byte limit on each of
stdout and stderr. Override these with `--timeout SECONDS` and `--output-limit
BYTES` (positive values). On timeout or overflow the process group is killed and
the temporary workspace is removed. These limits do not constrain all resource
use or processes that escape the group.

## Result contract

One JSON object and a newline are written to stdout. Exit 0 means passed, exit 1
means a graded failure; invalid command-line arguments produce an argparse usage
error on stderr and exit 2. The object has `schema_version: 1`, `task_id`, boolean
`passed`, string `reason`, and `check`, `build`, `run`, `assertions`. Each stage
is null when not reached, otherwise `{ "status": ..., "exit": ... }`; status is
`completed`, `launch_failure`, `timeout`, or `output_limit`. Exit is an integer
for a completed process (negative for a signal), otherwise null. Assertions are
null until a normal program exit, then `{ "stdout": true|false|null, "exit":
true|false|null }`, where null means the corpus does not specify that oracle.
Output is captured as bytes and is not included in the JSON.

Stable reasons are `passed`, `unknown_task`, `unsupported_kind`,
`invalid_corpus`, `answer_unreadable`, `launch_failure`, `timeout`, `output_limit`,
`check_failure`, `build_failure`, `missing_executable`, `program_signal`,
`stdout_mismatch`, `exit_mismatch`, and `internal_error`. Stage fields identify
where a process failure occurred; stdout mismatch takes precedence if both
assertions fail. Reject and concept tasks are unsupported and run nothing. A
malformed corpus or an accept object without a stdout or exit oracle fails closed.

This scorer does not obtain model completions or record model metrics. A future
provider-neutral evaluation harness can build on it to compare documentation
conditions and record attempts and resource use.

## Rejection fixture revision

The three rejection prompts now contain one backtick-delimited source block with
actual line breaks. The CLI regression extracts that exact participant-visible
source and checks it with `cave check --json`: the fixed-array length mismatch
expects E0321, the out-of-range u8 literal E0302, and the owning fixed-array
element E0506. It requires structured error diagnostics and rejects parse error
E0001; it does not build or execute these fixtures.

The historical task `reject-seq-in-struct` had E0506 as its oracle. It was
withdrawn because owning sequence fields in structs are now supported (ADR 0038).
Its program is retained as a successful-check control in the CLI tests. The new
`reject-owning-array-element` ID identifies the distinct E0506 fixture, so old
results remain attributable to the historical task. A successful check is not a
proof of broader program safety. Concept tasks remain manually graded; generation
and repair scoring remains separate and unchanged.

## Repair fixture verification

The `repair-missing-std-option` task asks for a missing `use std::Option`
import to be repaired while preserving a program that prints `5` and exits 0.
A native CLI regression checks that every repair task's broken source fails
`cave check`. For this task it verifies the compiler's single fix edit, applies
it to a scratch copy, checks and builds the result, and asserts exact output
bytes and exit status.

Four additional repair tasks cover foreign `let mut`, `elif`, method-call and
`for`-loop syntax. A native CLI regression checks each broken corpus source's
exact diagnostic codes and messages and whether a fix is present. It applies
the single compiler edit for `let mut` and `elif` to scratch copies; for method
calls and the loop it uses reference repairs held in the test. Each repair is
checked, built and run, with exact stdout bytes and exit status asserted. The
reference repairs are not included in the participant-facing corpus.

## Retired tasks

- `repair-for-loop` (retired 2026-12-11): its broken program, `for x in xs`
  over a sequence, is valid since ADR 0186. `repair-for-each-mutate`, which
  assigns to the copied element, replaces it. No model evaluation had used it.
