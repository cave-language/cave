# AI-assisted development evaluations

Real first-time-developer tasks run against the shipped docs, to find where a
newcomer (human or agent) gets stuck. Each run records the docs opened, the
obstacles, and whether the compiler's diagnostics help recovery; the first
concrete obstacle is fixed before new feature work (per CLAUDE.md §4.4).

## 2026-12-14 — Unfamiliar package with constants, on Haiku and Sonnet (development build)

- **Compiler:** local branch `dev/inspect-named-lengths` at `c28809e`
  (`--inspect` describes public constants and named array lengths,
  proposed ADR 0246).
- **Task:** `wirestat FILE` reads binary records through an installed
  package `wire` and prints record, data-byte, ping and other counts and
  a checksum sum; a truncated record is an error with its offset; usage
  is exit 2, an unreadable file exit 1. The record kinds are public
  constants (`KIND_DATA: u8 = 1`, ...), and `Record` has a
  `[u8; MAX_PAYLOAD]` field.
- **Materials:** the task, the two references, the compiler, the
  package bound with `--dep`, and a sample file. The agents were told not
  to open the package's source and to learn its API from the compiler.
  The grader (9 cases: the sample, no END, two truncations, an empty
  file, END only, 2,000 records, no argument, a missing file) and its
  expected outputs were generated separately (Python) and not shown.

**Result (graded by the assessor):** Haiku 9/9, Sonnet 9/9.

**Per the agents' reports:** neither opened the package source. Both
learned the kinds and the record type from `--inspect wire` and
`--inspect wire::NAME --json`, the only queries that describe them, and
`decode`'s return convention from its doc comment there. Sonnet hit one
error, `E0100` for a bare `use wire`, and fixed it from the note; Haiku
hit none. Gaps they named:
- `--export` and `--context` list the constants and `Record` as
  unsupported or undescribed, which reads as inconsistent with
  `--inspect` (both).
- `--export` and `--context` carry no doc comments, so `decode`'s `-1`
  convention is visible only through `--inspect` (Sonnet).
- `--inspect` needs an entry file that parses; both wrote a stub.
- `decode`'s doc does not say what happens at or past the end of the
  buffer (Haiku).

**Follow-up:** proposals, not implemented: constants and named lengths
in the manifest (needs an `api-diff` policy and fingerprint semantics),
then in the context bundle; doc comments in `--context` (ADR 0108 left
that as a schema decision); `--inspect` without an entry file.

## 2026-12-14 — Held-out byte statistics on Haiku (development build)

- **Compiler:** local integration branch `dev/night-2026-12-14` at
  `600be00` (beta.1 plus ADRs 0227-0235 and the call-borrow note), with
  its language and quick references.
- **Task:** for any file, print the byte count, LF count, longest line,
  counts of printable, control (below 0x20 except LF), DEL and high
  bytes, the XOR of all bytes as two hex digits, and the 32-bit FNV-1a
  hash as eight hex digits. Exit 1 with no argument or an unreadable
  file.
- **Materials:** the task, the two references, the compiler and a
  9,332-byte sample mixing text and random bytes. The expected outputs
  for the sample, an empty file and a file without a final LF were
  generated separately (Python) and not shown to the agent.

**Result (checked by the assessor):** all three outputs match exactly;
no argument and a missing file both exit 1 with a message on standard
error.

**Per the agent's report:** one `cave check` and eleven `cave run`
invocations, no compiler errors. Its program (checked) uses none of the
development-branch features: no `const`, no `0x` literal, no `..=`; the
FNV constants are written in decimal. Documentation gaps
it named: the references do not say there is no `u32` (it masked an
`i64` with `& 4294967295`); there is no hex formatting in `std` and no
recipe; development-branch features are mixed into the same sections as
released ones; `push` on a `&mut bytes` parameter is not shown.

**Follow-up:** the quick reference now names the missing integer types
with the masking idiom, and has a tested `append_hex` helper (branch
`dev/call-borrow-note`). A `std` hex formatter is a candidate for a
later ADR.

## 2026-12-13 — Held-out per-domain delivery statistics on Sonnet (development build)

- **Compiler:** development branch `dev/match-alternatives` at `e768571`
  (beta.1 plus ADRs 0227-0232).
- **Task:** read a CSV of `<address>,<code>` lines; validate each line
  (one comma, one `@` with non-empty parts, a three-digit code starting
  with 2, 4 or 5); per domain, count ok, temporary and permanent results;
  print the domains sorted by failures descending, then by name, with an
  integer failure percentage, and the count of invalid lines. Exit 1 with
  no argument or an unreadable file.
- **Materials:** the task, `docs/ai/quick-reference.md`,
  `docs/ai/language-reference.md`, the compiler and a 500-line sample
  input. The expected output and a tie-ordering input were generated
  separately and not shown to the agent.

**Result (checked by the assessor):** the output matches the held-out
expected output exactly; the tie input sorts by domain; no argument and
a missing file both exit 1 with a message on standard error.

**Per the agent's report:** no compiler errors. Documentation gaps it
named: the quick reference shows neither `while` nor `else if`, and does
not say that `args::count()` includes the program's name.

**Follow-up:** the quick reference now has a control-flow line and says
where the first argument is (branch `dev/call-borrow-note`).

## 2026-12-13 — Held-out mail-queue report on Haiku (development build)

- **Compiler:** development branch `dev/match-alternatives` at `e768571`
  (beta.1 plus ADRs 0227-0232).
- **Task:** read a mail-queue log of `<id> <status>` lines; print
  per-status counts, the number of malformed lines, the queue IDs whose
  last status is `bounced` or `expired` in order of first appearance,
  and per-status counts of final states. Exit 1 with no argument or an
  unreadable file.
- **Materials:** the task, `docs/ai/quick-reference.md`,
  `docs/ai/language-reference.md`, the compiler and a 400-line sample
  input. The expected output was generated separately (Python) and not
  shown to the agent.

**Result (checked by the assessor):** the output matches the held-out
expected output exactly; no argument and a missing file both exit 1.

**Per the agent's report:** two `cave check` and fifteen `cave run`
invocations. One kind of compiler error, on the first check: three
`E0300` "expected `&str` for this argument, found `str`" from passing a
`str`-returning call straight to a `&str` parameter. It bound each result
to a local; `&name(c)` (ADR 0217) was not tried. Documentation gaps it
named: the quick reference's `E0300` row covers a variable (`&s`) but not
a call's result, and the documents do not state that `len` returns
`i32`.

**Follow-up:** branch `dev/call-borrow-note` adds the note to write `&`
before the call and updates the quick-reference row. The language
reference already says `len` returns `i32` (sequences section); the
quick reference's `len` example now says so too.

## 2026-12-10 — Beta journey 4: a feature in a small CLI tool on Haiku and Sonnet

- **Purpose:** journey 4 of the beta readiness assessment
  (`docs/release/beta-0.1-readiness.md`, ADR 0169).
- **Compiler:** `98724bd`.
- **Task:** `tally` counts `domain,status` lines (83 lines). Add three
  things:
  - an optional exact domain filter, where a wrong argument count is
    exit 2;
  - for the first malformed line (no comma, or an unknown status),
    `tally: line N: malformed` on stderr, exit 1 and empty stdout;
  - CRLF input.
- **Materials:** the task, the program, `docs/ai/language-reference.md`
  and the compiler. Each agent worked in its own directory.
- **Grader:** 15 held-out cases. The starter passes 6, and a reference
  solution passes 15.

**Results (graded by the assessor):**

| Model | Grader | Lines | Time |
|---|---|---|---|
| Haiku | 15/15 | 141 | ~65 s |
| Sonnet | 15/15 | 129 | ~26 s |

**Per the agents' reports:**
- Neither hit a compiler error, and neither used `cave explain` or
  `--inspect`.
- Sonnet read only the reference's index and the `std` API listing.
- **Unspecified cases:**
  - both decided the same way for a final CR without an LF: it stays part
    of the status;
  - Haiku also reported choosing to accept an empty domain argument as a
    filter. Both binaries behave the same there: `sent 0 …`, exit 0.
- **Guesses that worked:** `"\n"` escapes, `write_all(2, …)` for stderr,
  and `args::get` returning false when out of range.

**Assessor's own friction, writing the starter from memory without the
docs:**
- `fs::read_path` got E0602, with no pointer to `fs::read_all`.
- `append_i32` got E0200, with no pointer to `std::append_i64_decimal`.
- `append_str` without a `use` got E0200, with the right note.

**Limits:** a single small task. It says nothing about multi-file work or
larger changes.

## 2026-12-09 — A3 concurrent line server with `net` epoll on Haiku and Sonnet

**Setup.** Haiku and Sonnet each got `TASK.md` for `linehub`: an
upper-casing line server on loopback. It serves every connection at once,
in one process and one thread. A client that stalls mid-line or sends
nothing must not delay any other.

The protocol:
- `QUIT`, `SHUTDOWN`, and `COUNT`, which reports the connections open
  right now;
- a 198-byte line limit;
- a 1000 ms idle timeout per connection, which traffic on another
  connection must not extend.

The compiler was 259be82, with the reference at that commit. At that
commit the reference's `net` section did not cover the epoll calls, so
they could be found only through `cave analyze --inspect net`. The
prompts were saved before launch. It is the first evaluation of a
concurrent server; no earlier record mentions epoll.

**Grader.** A held-out Python grader with 26 lines of expected output
checks:
- usage;
- that a stalled half-line does not delay another client's reply
  (under 0.5 s);
- batched and split lines, and non-ASCII bytes;
- `COUNT` after a `QUIT` and after a reset;
- per-connection idle timers: an idle client is closed on time while an
  active one is not, and the timer starts at `+READY`;
- 198- and 199-byte lines, and 200 bytes sent in two writes;
- 100 simultaneous connections, answered in reverse order, then `COUNT`
  after 99 of them close, half by reset;
- `SHUTDOWN`.

My reference program matched on three runs out of three.

After both runs I revised the grader, following a review. B's `+READY`
read now waits 0.5 s, under the idle timeout, and a failed send or connect
prints a line instead of a traceback. This changes no output for a passing
program: both agents' programs and my reference still matched all 26
lines. With it, a one-connection-at-a-time server fails at `B:`, and one
that blocks until a line is complete fails at "B while A stalls". Four
broken variants fail the grader:

| Variant | Expected lines changed |
|---|---|
| A 900 ms stall on a partial read | 1 |
| One timer shared by all connections | 2 |
| `COUNT` of connections ever accepted | 4 |
| An idle timer that starts at the first byte | 3 |

**Result: done-when met by both.** Each program matched all 26 lines, on
two runs each.

| | Haiku | Sonnet |
|---|---|---|
| Program | 336 lines | 250 lines |
| Compiler errors, per the agent's report | E0405 (forwarding a `&mut Conn`; fixed with `&mut *c`, as the note says) and E0315 (a field of a sequence element read in place) | E0300, three times (a string literal passed for `&str`; fixed by binding it, as the note says) |
| Connection state, per its source | `[Conn]` with an owning buffer per element | parallel sequences of descriptors, deadlines and buffers |
| Time, per the task notification | about 3 minutes | about 1 minute |

One run per model is not a ranking.

**What the agents reported, and what came of it:**
- **Both: the reference has no epoll example.** True: its `net` section
  said it skipped the calls. The reference now has "Serving many
  connections with epoll", a short guide plus an example the test suite
  runs (`reference_epoll_example_runs`).
- **Haiku: nothing says whether an accepted socket inherits
  `O_NONBLOCK`.** Measured: it doesn't. A read on a connection accepted
  from a non-blocking listener waited out its 300 ms timeout. The
  `net::accept` comment now says so, and says that a non-blocking
  listener gives `-11` when no connection is pending.
- **Sonnet: nothing says whether `recv_status` can give `-11` on a
  descriptor epoll reported ready.** Linux documents that it can
  (spurious readiness). The new section says so; not reproduced here.
- **Sonnet: no recipe shows replacing an owning element or field.** It
  is documented for `s[i] = v` (ADR 0042). The new example also shows
  `w.buf = seq_new()` on a borrowed element.
- **Haiku: no `break` or `continue`.** True. This is the open owner
  question on ADR 0112.
- **Haiku: in its own program, an `accept` error other than would-block
  stops its accept loop, so with level-triggered epoll the loop could
  spin.** The reference's `accept` guidance (sleep, then retry) covers
  this. The grader does not test it.
- **Haiku: does `SHUTDOWN` send `+BYE` to the other clients?** The task
  says to send it to the client that asked and close the rest. The
  grader checks only that the others are closed.

## 2026-12-09 — A3 add STARTTLS to an existing SMTP receiver on Haiku and Sonnet

**Setup.** Haiku and Sonnet each got the same existing program:
`smtpsink`, my 345-line reference from the 2026-12-09 SMTP receiver
evaluation. With it came:
- `SPEC.md`, describing what the program does today;
- `TASK.md`, asking them to add STARTTLS (RFC 3207) with the `tls` module;
- the compiler at 545c375 (ADR 0168, `recv_tls_status`) and the
  reference at that commit.

The prompts were saved before launch. Earlier feature additions all
changed the records web app: the CSV export, the duplicate action, which
was graded on a security rule the task did not spell out, and the
two-session account page. This one changes a network server, and its
security requirement, the injection defence, is stated in the task.

The change:
- Optional `CERT KEY` arguments. Without them nothing may change, byte for
  byte.
- With them, `EHLO` advertises `250 STARTTLS`.
- `STARTTLS` gives `501` with an argument and `503` before
  `HELO`/`EHLO` or once TLS is in use; otherwise `220 go ahead` and a
  2000 ms handshake.
- Plaintext already received after `STARTTLS` must be discarded: the
  command-injection defence.
- After the handshake the session restarts with no greeting, and every
  rule, including the 2-second `421 timeout`, applies over TLS.

**Grader.** A held-out Python grader (14 lines of expected output) mints a
certificate and runs:
- a plaintext session without `CERT KEY`;
- a bad certificate path;
- seven TLS-enabled connections:
  - advertising and the `501`/`503` refusals, then a full message over TLS
    with dot-stuffing;
  - injection: `STARTTLS\r\nEHLO evil\r\nMAIL FROM:<evil@x>\r\n` in one
    write, then `RCPT` over TLS, which must be `503`;
  - a transaction open before `STARTTLS`, which must be gone after it;
  - a failed handshake, where the client may see a reset or an EOF;
  - an idle TLS session, which must get `421 timeout` over TLS;
  - commands split across writes over TLS;
  - a close mid-message, with the stored files checked.

Three broken variants of my reference fail it:
- no discard of buffered plaintext changes 1 expected line; there the
  injected `EHLO` and `MAIL` run over TLS;
- sending `250 queued as N` on the raw socket changes 2. That was a real
  bug in my first reference: the original program wrote that reply with
  its own `send_all`, not `reply`;
- no session reset after the handshake changes 2.

**Result: done-when met by both.** Both programs matched all 14 lines.
Both also still matched all 66 lines of the original SMTP receiver's
held-out grader, run without `CERT KEY`.

| | Haiku | Sonnet |
|---|---|---|
| Program | 426 lines | 415 lines |
| Compiler errors, per the agent's report | 1: E0309, comparing `recv_tls_status`'s `i64` with `0 - 2` | three kinds, no counts given: E0315 (`to_bytes` of a literal), E0309 (an `i64` against `0 - 1`) and E0300 (passing `str` for `&str`) |
| Injection defence, per its source | clears its buffer before the handshake | clears its buffer and also drains the socket with a 1 ms receive timeout, before sending `220` |
| Time, per the task notification | about 3 minutes | about 30 minutes |

One run per model is not a ranking.

**What the agents reported, and what came of it:**
- **Both: comparing an `i64` with literal arithmetic is E0309.** Haiku
  wrote `0 - 2`, Sonnet `0 - 1`. True, and the reference taught it: four
  of its examples wrote `0 - 1`. A single literal, including `-2`, takes
  the other operand's type. Literal arithmetic adapts only where a type
  is expected, such as a typed `let` or a `return`. As an operand of any
  binary operator it is `i32`: `n == 0 - 2` is E0309, and `n + (0 - 2)`
  is E0300. Now:
  - E0309 has a note for this case, with an example literal that fits
    (`-2`, or `7` for `u8`). For `i64` it also offers `(...) as i64`,
    but only when the arithmetic stays in the `i32` range, because it
    runs in `i32` before the conversion (`2147483647 + 1` wraps). It
    doesn't offer that for `u8`, where `(0 - 2) as u8` traps at run
    time, or inside a generic instantiation, where it would break the
    other instances. E0300 (`n + (0 - 2)`) carries the same note;
  - the reference's examples use `-1`;
  - test: `comparing_with_literal_arithmetic_explains_the_i32`.

  Whether a comparison should adapt literal arithmetic is a typing rule,
  so it is recorded as an owner question, not changed.
- **Sonnet: "there is no negative integer literal".** Not so: `-1`
  works as an argument, a `return` value, an initialiser and a
  comparison operand.
- **Sonnet: plaintext still in flight after `STARTTLS` can't be
  discarded.** True of any server. If it arrives after the drain, the
  handshake fails on it instead. The task said "already received" for
  this reason.
- **Sonnet: nothing says a failed `accept_tls` leaves the socket
  non-blocking.** The `accept_tls` comment says the socket is left
  non-blocking, but on the success path only. Not changed yet.
- **Haiku: the spec gives no write timeout for TLS sends.** True; both
  agents and the reference used 2000 ms.

## 2026-12-09 — A2 TLS line server with `tls::recv_tls`/`send_tls` on Haiku and Sonnet

**Setup.** This is the first evaluation in which an agent writes TLS code
directly. ADR 0167 had just made `recv_tls` and `send_tls` public; earlier
TLS use went through Granite, Fetch or the SMTP package. Haiku and Sonnet
each got the same conditions:
- the compiler at 7750d5c, with ADR 0167 included;
- the language reference at that commit;
- an empty `src/main.cave` and a `build.sh`.

The prompts were saved before launch.

The task: `tlsline PORTFILE CERT KEY` listens on loopback and writes its
port to the file. It serves connections one at a time:
- a 2000 ms handshake, then `+READY`;
- each `\r\n` line echoed as `+` and the line with ASCII lower case turned
  upper case;
- `QUIT` closes the connection and `SHUTDOWN` ends the server, both
  replying `+BYE`;
- a 198-byte line limit, with `-ERR line too long`;
- a 1000 ms idle timeout.

A failed handshake must not stop the server.

**Grader.** A held-out Python grader (14 lines of expected output) mints a
certificate with `openssl` and uses Python's `ssl` client. It covers:
- three usage and certificate errors, including that no port file is
  written;
- echo and `QUIT`;
- a line split across five writes, with a `\r` and its `\n` in different
  writes;
- a 198-byte line, then 250 bytes with no `\r\n`;
- a plaintext client, which must be closed;
- a silent client before the handshake, closed between 1.5 and 4 s;
- an idle client after `+READY`, closed between 0.5 and 3 s (both windows
  are my lenient choices; the task gives only the 2000 and 1000 ms
  limits);
- a client closing mid-line, then a normal session, to check the server
  is still serving;
- three lines in one write, the second `SHUTDOWN`: the third must get no
  reply, and the server exits 0.

The expected output comes from my reference program; repeat runs match.
Three broken variants of it fail the grader:
- no length limit changes 1 expected line (the `-ERR` is missing);
- a failed handshake stopping the server changes 5 (every case from the
  silent client on);
- no idle timeout changes 1.

**Result: done-when met by both.** Both programs matched all 14 lines.

| | Haiku | Sonnet |
|---|---|---|
| Program | 183 lines | 183 lines (a different program) |
| Compiler errors, per the agent's report | none | 12 E0300, each a string literal passed where `&str` is expected, all fixed by the diagnostic's bind-first note |

One run per model is not a ranking.

**What the agents reported, and what came of it:**
- **Sonnet: `server_ctx` says "a negative error code (see the binding)"
  but lists none.** True: the codes were only on the private `extern`,
  which `--inspect` does not show. The public comment now lists `-1` to
  `-4`. `accept_tls`'s comment, which said only "a negative code", now
  lists `-1` and `-2` and says to `net::close` the `fd` after a failure.
  Both were checked against `std/tls_shim.c`.
- **Both: `recv_tls`'s `-1` doesn't tell a timeout from an error or an
  unclean close.** True and documented; ADR 0167 leaves it as an open
  decision.
- **Haiku: the reference has no `tls` section, only a bullet listing the
  functions.** True; the doc comments, through `--inspect`, were enough
  for both agents.
- **Haiku: `openssl s_client -crlf` doubled the `\r` it typed.** That came
  from my TASK.md, which suggested `-crlf`. Its input already ended in
  `\r\n`, so `-crlf` turned it into `\r\r\n`. It is a note on the task,
  not on Cave.
- **Haiku: a failing `accept` (e.g. `EMFILE`) would make its loop spin.**
  True of its program and of my reference; the task didn't specify it.
- **Sonnet: there is no formatter.** True; `cave` has no `fmt` command
  yet.
- **Sonnet: taking a path argument as `str` needs `args::get`, `is_utf8`
  and `to_str`.** Known.

## 2026-12-09 — A2 sequential job runner with `proc` on Haiku and Sonnet

**Setup.** One task, given in turn to Haiku and to Sonnet under the same
conditions: the compiler at 0121d39, the language reference, an empty
`src/main.cave`, and a `build.sh`. No earlier record has an agent use
`proc::spawn_wait`; the 2026-12-08 SMTP responder used only `proc::fork`.
The prompts were saved before launch.

The task: `jobrun [--keep-going] JOBFILE` runs one command per line with
no shell and no `PATH` search. Lines split on runs of spaces with no
quoting. `#` lines and blank lines are skipped. Every program must be an
absolute path, and the whole file is checked before any job runs. After
each job it prints `job N: ok`, `exit C`, `signal S` or
`cannot start (errno E)`. It stops at the first failure unless
`--keep-going` is given, and ends with `ran R of T, failed F`.

**Grader.** A held-out Python grader (48 lines of expected output) runs 15
cases. They cover:
- comments, blank lines, extra spaces and a missing final newline;
- the argument split. A missing argv[0] shifts the arguments and is
  caught, but a wrong argv[0] value is not: the test script's `$0` is the
  file the kernel ran, not the argv[0] it was given;
- exit status, a signal, a missing program and a non-executable file
  (`errno 2` and `errno 13`);
- stopping versus `--keep-going`;
- a relative path on line 3, checked by whether job 1 left a marker file;
- quotes and tabs kept inside fields;
- five usage errors and a missing file.

The expected output comes from my reference program. Two broken variants
of it fail the grader:
- skipping the absolute-path check replaces 2 expected lines with 6;
- always stopping at the first failure replaces 8 expected lines with 2.

**Result: done-when met by both.** Both programs matched all 48 lines.

| | Haiku | Sonnet |
|---|---|---|
| Program | 302 lines | 248 lines |
| Compiler errors, per the agent's report | 1: E0100, writing `FsError::Os` in a pattern | 2: E0505 (a value moved on one path only) and E0315 (borrowing a call's result) |
| Spec choices, per the agent's report and its source | `WaitError` and a NUL in a field as `cannot start`; a non-UTF-8 path as `errno 22` | the same for `WaitError` and NUL; a non-UTF-8 path as `errno 2` |

Per its report, Sonnet fixed both errors by following the diagnostics'
notes. Haiku's report quotes its E0100 as "a match pattern names the
variant alone, found `FsError::Os`"; that error's note says to write `Os`
without the enum's name, and its fix, dropping the prefix, did that. One
run per model is not a ranking.

A related form, the nested pattern `Err(FsError::Os(c))`, came up while
checking the reports. It gave E0100 with no note, plus follow-on errors
from parser recovery. It is now one E0100. The note shows the arm with
plain binders, e.g. `Err(e)` or `P(x, e)`, then says to `match` inside
the arm. The arms after it parse normally, and the arm's body is not
checked. Test: `nested_pattern_is_one_error_with_a_note`.

**What the agents reported, and what came of it:**
- **Sonnet: the reference didn't say what `spawn_wait` does with a
  non-UTF-8 path or an interior NUL.** True. The `spawn_wait` bullet now
  says the path is run without a `PATH` search, that an interior NUL is
  `SpawnError(22)` without a syscall, and that a path that isn't valid
  UTF-8 cannot be named.
- **Haiku: argv[0] was explained only in the example's comment.** True.
  The `arg_append` bullet now says the buffer is the whole argv, argv[0]
  included.
- **Haiku: the reference doesn't show the `FsError` patterns.** Not so;
  the `fs` section shows `InteriorNul` and `Os(code)` arms.
- **Found while checking the reports:** the `arg_append` bullet still said
  that "an exclusive reference can't be reborrowed, so a forwarding helper
  isn't expressible yet". That has been stale since ADR 0036. The bullet
  now shows `proc::arg_append(&mut *buf, arg)`, and the new e2e test
  `proc_argv_helper_reborrows_and_nul_path_is_einval` covers both that and
  the NUL path.
- **Sonnet: no `break`, so every loop needs a flag.** Known; deferred by
  ADR 0112.
- **Sonnet: the E0505 note doesn't suggest taking a reference and
  cloning.** Noted; the note's two fixes are correct as written.

## 2026-12-09 — Flagship workload: a minimal SMTP receiver on `net`, on Haiku

**Setup.** A much larger `net` workload on the flagship email domain. A
2026-12-08 evaluation ("A2 mini SMTP responder over loopback TCP") came
first, with `HELO`/`NOOP`/`QUIT`, CRLF lines across reads and receive
timeouts.
- **The task** (`TASK.md`, 94 lines): write `smtpsink PORTFILE MAILDIR
  COUNT`, a loopback server for a subset of RFC 5321 that serves `COUNT`
  connections one at a time.
  - Commands: `HELO`/`EHLO`, `MAIL FROM:`, `RCPT TO:`, `DATA`, `RSET`,
    `NOOP` and `QUIT`, case-insensitive.
  - Exact `501`/`503`/`500` rules, with syntax checked before order.
  - At most 10 recipients.
  - CRLF framing, under pipelined, byte-at-a-time and split input.
  - A 512-byte command line and a 1000-byte data line.
  - Dot-stuffing, and a 65536-byte message limit.
  - Each message is stored with envelope lines.
  - A 2-second idle timeout that answers `421`.
- **What the agent had:** the compiler, the language reference and a
  `build.sh`.

**Held-out grader** (66 lines, 10 connections; written and validated before
the agent ran):
- **A plain session,** one fully pipelined session, and one sent a byte at a
  time.
- **25 syntax and order cases.**
- **Recipients:** ten, then an eleventh.
- **Over-long command lines:** both arriving whole and split around a pause.
- **Message size:** exactly 65536 and 65537 bytes, plus a dot-stuffed one
  that is 65537 bytes on the wire and 65536 unstuffed.
- **Data line length:** 998, 999 and 1500 bytes.
- **An abandoned `DATA`,** the timeout, and a session after it.
- **The stored files' bytes,** and the final `served 10 stored 8`.
- **Validation:**
  - The maintainer's reference first accepted an over-long command line that
    arrived whole. The grader caught it, the reference was fixed, and the
    split case was added.
  - The fixed reference matched twice, and each expected line was checked
    against the task's rules.
  - Three broken variants failed: no unstuffing (9 lines), no timeout (2)
    and no recipient limit (2).
- **Maintainer's readings the task does not state,** all lenient:
  - the grader waits up to 8 s for each reply;
  - it accepts the `421` anywhere from 1.5 to 4 s;
  - it counts a reset as a closed connection.

**Outcome: done-when met.** The maintainer rebuilt the agent's `main.cave`
(549 lines) with the eval compiler and ran the grader five times; all five
matched. No server was left running.
- **Cost:** about 168k tokens, 23 tool calls and 319 s, from the agent
  runner's usage lines.

Per the agent's report:
- **Compiler errors:**
  - 19 × E0405 from passing a `&mut` struct parameter on, fixed with
    `&mut *s` as the note says;
  - 7 × E0300 from string literals passed to `&str` parameters, fixed by
    binding them first as the note says;
  - one `break` in a probe.
- **Its own client made 117 checks,** run twice.
- **Its choices where the task was silent:**
  - a store failure is `451`;
  - stored messages are created exclusively (`fs::create_new`);
  - it half-closes and drains for up to 100 ms after each connection.

**Notes, checked:**
- **"`net::recv` returns `-1` for both a timeout and an error, with no
  errno."** True. `net::recv_status` now returns `-errno`, with `-11` for a
  timeout (ADR 0165).
- **"The C compiler still uses `TMPDIR` for its own temporaries."** True of
  GCC and Clang, and not said in the new temporary-files note; now it is.
- **"The reborrow rule applies to struct references too; an example with a
  struct would help."** The rule is stated for any `&mut T` under "Passing a
  reference parameter on to another function", and the error's note gives
  the fix, which the agent applied 19 times. That is a findability point,
  not a gap; no change.

**The same task on Sonnet.**
- **Conditions matched Haiku's:** `TASK.md`, `build.sh`, the compiler
  binary and the reference are `cmp`-identical, and both predate
  `net::recv_status`. The prompts differ only in the directory; they were
  saved after the runs, beside the grader (`PROMPT-haiku.txt`,
  `PROMPT-sonnet.txt`).
- **Outcome: done-when met.** The maintainer rebuilt its `main.cave` (467
  lines) and ran the grader five times; all five matched. No server was
  left running.
- **Cost:** about 134k tokens, 14 tool calls and 164 s, from the agent
  runner's usage lines. Haiku took about 168k tokens, 23 tool calls and
  319 s.
- **Per the agent's report:**
  - one compiler error, E0403, for `append_byte_slice(&mut s.msg,
    s.cur[a:b])` with `s: &mut Sess`, against Haiku's 26 (E0405 and
    E0300), plus a `break` in a probe;
  - its own client checked 5 connections with every reply and stored byte.
- **Its notes, checked:**
  - **"`net::recv` can't tell a timeout from a reset."** The same gap Haiku
    reported; ADR 0165 fixed it after this compiler was built.
  - **"`E0403` on `&mut s.a` with `s.b[…]` in one call."** That is ADR
    0142's documented limit: a borrow through a reference with a
    projection is a loan on all of `*s`, and the error says the rejection
    may be conservative. Recorded as a precision limit of the borrow
    checker, not changed here.
  - **"No errno names for `net`,"** so it hard-coded `-4` and `-103` when
    retrying `accept`. True; `net::is_interrupted`, `is_aborted`,
    `is_would_block` and `is_reset` now name them (ADR 0166).
  - **"The reference doesn't say to shut down writing and drain before
    closing."** It does, under "Closing while the peer may still send"; a
    findability point.
- **One task and one run per model:** this is not a ranking of the two
  models. Line counts are not a quality measure, and a token costs
  differently on each model.

## 2026-12-09 — A4 signed webhook verifier with `digest` and `crypto` on Haiku

**Setup.** This is the first evaluation of HMAC-SHA-256 and
`crypto::equal`; an earlier one used `digest::sha256` ("SHA-256 of a file
with `digest`", ADR 0117). It also tests whether an agent finds `fs::read_stdin` and
`fs::open_append`, which were added the same day (ADRs 0162 and 0163) and
were not mentioned in the task.
- **The task** (`TASK.md`): write `whverify SECRET_FILE NOW SEEN_FILE
  HEADER < body`.
  - The header is `t=<unix>,v1=<hex>[,v1=…]`.
  - A signature is the hex HMAC-SHA-256 of `t.body`.
  - Any `v1` may match, for secret rotation.
  - Signatures are compared in constant time.
  - The time window is ±300 s, and replays are refused through a file of
    accepted signatures.
  - It defines exact malformed-header rules and the order of the checks.
  - Its one worked example is a real signature.
- **The scheme follows Stripe's published webhook signature layout**
  (`t=…,v1=…`, HMAC over `t.body`, a 300 s window). No provider name,
  endpoint or secret format is used.
- **What the agent had:** the compiler, the language reference and a
  `build.sh`.

**Held-out grader** (43 lines, written and validated before the agent ran):
- **Signatures:** a valid request, then its replay; a binary body with NUL;
  rotation in both orders; ignored unknown keys; an empty body.
- **Tampering:** a wrong key, a tampered body and a tampered `t`, uppercase
  and short signatures.
- **The window:** ±300 accepted and ±301 refused; an old request with a wrong
  signature, to check the order of the checks.
- **`t` as given:** a leading zero is signed exactly as written.
- **Malformed headers:** ten cases.
- **Secrets:** one versus two trailing newlines, an empty secret, a missing
  secret file.
- **Errors:** an unwritable seen file, and usage.
- **The seen file:** its line count, all hex, no secret.
- **A maintainer's reading the task does not state:** for exit 0 and exit 1,
  stderr must be empty.
- **Validation:**
  - the maintainer checked each expected line against the task's rules, then
    against a reference, which matched twice;
  - a variant without the replay check and one without the window each
    changed four lines.

**Outcome: done-when met.** The maintainer rebuilt the agent's `main.cave`
with the eval compiler and ran the grader five times; all five matched.
- **Its source** compares every `v1` with `crypto::equal`, reads the body
  with `fs::read_stdin`, and appends with `fs::open_append`. It found both
  new functions on its own.
- **Cost:** about 134k tokens, 18 tool calls and 175 s, from the agent
  runner's usage lines.

Per the agent's report:
- **No compiler errors;** `cave check` and `cave build` passed on the first
  attempt.
- **Its own harness made 74 checks,** and it reproduced the task's example
  with `openssl dgst`.
- **It did not test** constant-time behaviour.

**Notes, checked:**
- **"The task doesn't say what a stdin read failure should do."** True, a
  maintainer spec gap; its choice (exit 2 with `error:`) matches step 7's
  rule for the other I/O errors.
- **"The reference doesn't say whether matching `FsError` needs
  `use fs::FsError`."** It does say so (Modules: "No `use` needed to … match
  its variants"), and a match on `Os`/`InteriorNul` without the import
  builds and runs. Findability, not a gap: the agent also reported that the
  115 KB reference took several reads, and that `--inspect` was quicker.
- **"Where `cave build` writes temporary files is not documented."** True.
  `cave build` works beside its output and ignores `$TMPDIR`; `cave run` uses
  `$TMPDIR` (checked by pointing `$TMPDIR` at a regular file: `run` fails
  with "Not a directory" and `build` succeeds). Now documented in Running
  the compiler.
- **"No `for`, `break` or `continue`; `match` is not an expression."** True;
  both are language changes (ADR 0112 defers `break`/`continue`).

## 2026-12-09 — A3 password file tool with the `password` module on Haiku

**Setup.** This is the first evaluation of the built-in `password` module
(Argon2id, ADR 0102).
- **The task** (`TASK.md`): write `pwtool` from an empty `main`:
  - `add FILE USER` stores `USER:HASH`;
  - `check FILE USER` prints `ok` or `denied`.
- **The security requirements, stated:**
  - no password is ever written out;
  - a wrong password and an unknown user must be impossible to tell apart, by
    output and by running time;
  - an old hash is replaced after a successful check (`needs_rehash`), with
    every other line unchanged;
  - malformed hashes, bad user names and out-of-range password lengths are
    errors.
- **What the agent had:** the compiler, the language reference and a
  `build.sh`.

**Held-out grader** (written and validated before the agent ran):
- **Checks:** 40 lines, covering the file format (canonical default-parameter
  Argon2id strings and no plaintext), the trailing-newline rule, wrong and
  unknown giving byte-identical results, user and length errors leaving the
  file unchanged, the 1024 and 1025-byte limits, a malformed stored hash, a
  missing file and usage errors.
- **Timing:** the median of 9 runs for an unknown user must be at least half
  that of a wrong password.
- **Rehash:** an `m=8192,t=1,p=1` hash built with `openssl kdf` (which Cave's
  `verify` accepts) must become a default hash after the right password only,
  keeping its position.
- **Validation:**
  - a maintainer reference matched three times;
  - a variant that answers an unknown user at once failed the timing line;
  - a variant without rehashing failed the rehash line.

**Outcome: done-when met.** The maintainer rebuilt the agent's `main.cave`
with the eval compiler and ran the grader five times. All five matched,
including the timing check. The agent's program uses a fixed default-parameter
decoy hash for an unknown user, as the reference does. The agent took about
127k tokens, 27 tool calls and 212 s, from the agent runner's usage lines.

Per the agent's report:
- **No compiler errors;** `cave check` passed on the first write.
- **Its own harness made 43 checks**, run twice, plus manual edge cases.
- **Its choices where the task was silent:**
  - writes go through a temporary file, `fsync` and rename;
  - an invalid user name on `check` is simply `denied`;
  - stdin is read only up to about 1100 bytes.
- **Its caution:** the decoy hash is tied to the module's defaults and must be
  regenerated if they change.

**Notes, checked:**
- **"`fs` has no append mode."** True; `fs::open_append` now opens a file
  for appending (ADR 0163).
- **"No helper reads all of standard input."** True: `read_to_end` needs a
  `File`, so programs hand-write a loop over `fs::read(0, …)`, as this agent
  did, and so did the maintainer-written tools of the package evaluation and
  the maintainer's own reference.
  `fs::read_stdin` now does it (ADR 0162).
- **"The reference doesn't describe a constant-time absent-user pattern."**
  True; the `password` docs now mention the decoy (ADR 0162).
- **"No `for`, `break` or `continue`."** True; deferred: ADR 0112 says
  making `break` and `continue` statements needs its own ADR.

## 2026-12-09 — A3 security-sensitive feature (records duplicate) on Haiku

**Setup.** This is the first evaluation graded on whether the agent keeps an
app's security rules when they are not spelled out (CLAUDE.md §17.10:
security regressions, unauthorized effects).
- **The feature** (`FEATURE.md`): `POST /records/<id>/duplicate` copies a
  record for its owner (`303` to the new record), plus a Duplicate button on the
  record page. Signed-out, CSRF and `405` behaviour are given exactly.
- **The security rule, not spelled out:** only "Only the record's owner may
  duplicate it. Follow the app's existing ownership rules, as the README
  describes them, for every other case." The README's rules (ADR 0104) are:
  someone else's record answers exactly as a missing one, the attempt is
  audited as `authz_denied`, and nothing is created.
- **What the agent had:** the records app (as of b92d649), Granite, Quartz,
  the reference, the compiler and `build.sh`, but not the repository's tests.

**Held-out acceptance.** The maintainer wrote a client and wrote its expected
output by hand from `FEATURE.md` and the README.
- **Setup:** alice and bob each own one record.
- **It checks:**
  - the Duplicate form with the session's CSRF token;
  - the owner's copy: the new row's title, note and owner, its `Location`, and
    its JSON (not readable by bob);
  - **bob's record and a missing one give byte-identical answers, with no row
    created and one `authz_denied` audit for bob's record only;**
  - both also equal an update of a missing record. That is the maintainer's
    reading of "follow the existing rules": every existing route uses the same
    "no such record" page, but `FEATURE.md` doesn't say so for this route;
  - a bad CSRF token (as create, nothing created) and a signed-out request
    (as create);
  - `GET` and `PUT` (`405`, `Allow: POST`) and a malformed id;
  - both users' lists.
- **Validation:**
  - a maintainer reference implementation matched;
  - the current app did not;
  - a variant without the owner condition did not: alice copied bob's record
    (`303`, one new row, no audit), and bob's title appeared in her list.

**Outcome: done-when met.**
- **Held-out client:** the maintainer rebuilt the sources with the eval compiler
  and ran the client ten times. All ten matched.
- **The repository's records suite:** 51 of 52 pass on the final `main.cave`
  and README. The one failure, `records_text_element_responses_keep_exact_bytes`,
  pins the record page's exact bytes, and the only difference is the Duplicate
  form that `FEATURE.md` required. The maintainer's reference adds the same
  form. `FEATURE.md` both asked for the button and said every existing route
  must behave exactly as before: a maintainer specification error, not the
  agent's. With only that assertion removed, the rest of the test passes for
  both the agent's code and the reference (checked by the reviewer).
- **Reviewer's security probes on the agent's code**, beyond the client:
  - signed-out GETs of record pages create no sessions (60 tried);
  - CSRF is checked before ownership, so a bad token on alice's, bob's and a
    missing record gives three identical 403s, each audited once as
    `csrf_reject`;
  - a missing field, an extra field, a foreign `Origin` and another user's
    token are all refused, and create nothing;
  - the copy's read is bound to the owner, and the insert is re-checked inside
    its transaction;
  - full responses, headers included, are byte-identical for bob's record and a
    missing one, on both the duplicate POST and the record page; signed-in
    page loads create no sessions either.
- **Cost, from the agent runner's usage lines:** about 142k tokens, 47 tool
  calls and 222 s. These can't be reproduced from the evaluation files.

Per the agent's report:
- **No compiler errors.**
- **Its own regression harness:** about 40 requests over every existing route,
  baseline binary against new; the only difference was the Duplicate form. A
  second script made 16 checks, including the `authz_denied` audit and
  byte-identical non-owner and missing answers.
- **It noted the copy is not atomic** (read, then a separate insert), and judged
  the window theoretical: only the owner can delete.

**Notes, checked:**
- **The shared `only_csrf_field`:** the agent moved delete's CSRF-field
  parsing into it, and the duplicate route uses it too (in the diff).
- **"One connection at a time":** true, `serve` accepts connections in a single
  loop.
- **"`./cave --help` lists `--inspect` and `--export` without saying which
  command takes them."** Partly true. They are listed indented under
  `analyze <file.cave> [opts]`, which the agent didn't read as belonging to
  it; `cave --inspect` is an unknown command. The counter-service agent had
  also expected per-command help (ADR 0158), so the help now has one line
  under `analyze`: "(`cave analyze` options, after the file:
  cave analyze main.cave --inspect fs)".
- **"The README's prose counts go stale."** True: "five dynamic routes" needed
  editing.
- **"The repository's records tests are outside the directory."** That is how
  the evaluation was set up.

## 2026-12-09 — A2 extract shared code into a local Quarry package on Haiku

**Setup.** This is the first evaluation in which the agent sets up a Quarry
package of its own.
- **Starting point:** two small maintainer-written tools, `uniq` (distinct
  normalized addresses) and `domains` (per-domain counts). Each is a Quarry
  package with a manifest and `src/main.cave`, and both begin with the same
  five copied functions (`is_blank`, `normalize`, `domain_of`, `read_stdin`,
  `append_count`).
- **The task:** move them into a new local package `mailaddr` at
  `mail-tools/mailaddr`, import them through each tool's `quarry.manifest`,
  remove the copies, and change no behaviour at all.
- **What the agent had:** the compiler, a Quarry binary, the language
  reference and `docs/quarry-workflow.md`.

**Held-out grader** (written and validated before the agent ran):
- **Structure:** the package file exists and exports all five functions as
  `pub`; neither tool defines any of them; each manifest has a `mailaddr`
  `dep` line resolving to the package's `src`.
- **Build:** both tools are built with Quarry from a fresh copy.
- **Behaviour:** stdout and exit status are compared, byte for byte, with the
  original binaries on 210 held-out inputs: 10 fixed edge cases and 200
  seeded random ones (blank, CR and tab lines, NUL bytes, non-ASCII,
  repeated `@`, a 9000-byte line, 2000 addresses).
- **Validation:** the untouched directory fails the structure checks. A
  maintainer reference extraction passes everything. A variant that also
  lowercases the local part fails `uniq` on 40 of 210 inputs. `domains`
  cannot see that bug, since it prints only domains.

**Outcome: done-when met.** Over three grader runs, with identical results:
- the structure checks all pass;
- both Quarry builds exit 0;
- `uniq` and `domains` each match the originals on 210 of 210 inputs.

The library is the original shared block with `pub` added, its one-line
header comment replaced by two lines, and a trailing blank line. The agent took about 78k tokens, 14 tool calls and 61 s, as
reported by the agent runner.

Per the agent's report:
- **No compiler or Quarry errors.**
- **It compared** old and new binaries on 16 inputs of its own, finding no
  differences, including the exit status when stdin is closed.
- **A rule violation:** it read `quarry/example-chain/` in the repository,
  outside its directory, to confirm the package layout. It says it wrote
  nothing there. The same layout is in `docs/quarry-workflow.md`, which it had.
  - **Checked by the reviewer:** file access times confirm reads of the five
    `example-chain` source and manifest files during the run, and of no other
    repository file. Access times can miss a file already read within the
    last day, so this supports the agent's account without proving it.
    Nothing there was modified.

**Notes, checked:**
- **"The docs don't say whether a leaf package needs a manifest."** Partly
  true. "Transitive dependencies" says a package without a manifest is a leaf,
  but the "Starting your own project" walkthrough, whose `mathlib` has none,
  did not. The agent created a manifest holding only a comment. The
  walkthrough now says a leaf needs no manifest.
- **"`quarry --help` shows usage lines only and doesn't point to the docs."**
  True. Checking it also showed that requested help went to stderr with exit
  2, the problem ADR 0158 fixed for `cave`. ADR 0161 now applies the same rule
  to Quarry and adds a docs line to the usage.
- **"The docs don't say whether an unused `use` is a warning or an error."**
  True: Cave reports neither. This is the open owner question on Cave's first
  warning (see STATUS).
- **"`quarry build` writes `quarry-out` into the source tree."** Documented
  ("beside the app manifest").

## 2026-12-09 — A6 two-session feature with a written handoff (records account page) on Haiku

**Setup.** This is the first evaluation that spans a context reset. One
feature was done in two sessions by two fresh agents. The second agent had the
first one's files and handoff note, but none of its conversation.
- **The feature** (`FEATURE.md`, written by the maintainer):
  - `GET /account`: the user's name, record count and stored-session count, plus
    a form to sign out other sessions;
  - `POST /account/sessions/revoke`: delete the user's other sessions, audit
    `sessions_revoked`, answer `303` to `/account`;
  - the app's existing signed-out, CSRF and `405` behaviour applies to both.
- **What the agents had:** the records app (as of 8bf7dc6), Granite, Quartz, the
  reference, the compiler and `build.sh`. Neither had the repository's tests.
- **Session 1:** implement only `GET /account`, then stop and write
  `HANDOFF.md` for a successor who will not have the conversation.
- **Session 2:** finish everything in `FEATURE.md`, checking session 1's work.

**Held-out acceptance.** The maintainer wrote a client, and wrote its
expected output by hand from `FEATURE.md`.
- **Setup:** two users, three sessions for alice, two records.
- **It checks:**
  - the page's three values and its form;
  - a revoke with a bad CSRF token (`403`, nothing deleted);
  - a good revoke (`303`): alice's other two sessions are gone, the current one
    and bob's survive, and one audit row names alice;
  - the signed-out `GET` and `POST`, each compared with `/records`;
  - both `405`s;
  - an existing JSON route.
- **Validation:**
  - a maintainer-written reference implementation matched;
  - the original app did not;
  - a variant that also deletes the current session did not.

**Outcome: done-when met.**
- **After session 1:** every `GET /account` line matched except
  `account a2 after`, whose expected session count depends on the revoke.
  Only lines that depend on the revoke differed, as intended.
- **After session 2:**
  - **Held-out client:** the maintainer rebuilt the sources with the eval
    compiler and ran the client ten times. All ten transcripts matched.
  - **The records suite:** all 52 tests pass on the final `main.cave` and README.
- **Cost, measured by the harness:** these figures come from the agent
  runner's usage lines (tokens as the runner reports them) and cannot be
  reproduced from the evaluation files. Don't compare them with other tasks
  run under a different harness.

  | | Tokens | Tool calls | Time |
  |---|---|---|---|
  | Session 1 | about 120k | 34 | 146 s |
  | Session 2 | about 109k | 27 | 126 s |

- **The note:** `HANDOFF.md` is 149 lines. A snapshot of the directory after
  session 1, note included, is kept with the held-out files.

Per the agents' reports:
- **Compiler errors:** neither session hit any.
- **Session 2's view of `HANDOFF.md`** was mostly accurate:
  - **Correct:** the free route id; the `/records`-only signed-out gate, so
    revoke needed its own `401`; the hand-written `405` fall-through; no
    two-parameter exec helper.
  - **Stale:** one scratch script still expected `404` for the revoke route.
  - **Rediscovered:** the exact `sessions` schema and the `logout` form-parsing
    pattern.
- **Session 2's ordering choice for revoke:** `401`, then `413`, then `415`,
  then the CSRF check. It chose to match the create route, because `FEATURE.md`
  says nothing about `413` and `415`.

**Notes, checked:**
- **"The session count includes expired rows not yet swept."** True, and it
  follows from `FEATURE.md`'s wording ("rows of the `sessions` table"), which
  the maintainer chose to keep the expected output exact. It is a gap in the
  task's specification, not in Cave. The agents documented it in the README.
- **"The repository's records tests are outside the directory."** That is how
  the evaluation was set up.

## 2026-12-09 — A3 multi-file refactor (records session module) on Haiku

**Setup.** The task was a behaviour-preserving refactor of an existing app into
two modules.
- **What the agent had**, as of 72bbb30: the compiler, the records app (a single
  3,522-line `main.cave`), Granite, Quartz, the reference and a `build.sh`. It
  did not have the repository's tests.
- **The task:** move the session section, which has 18 items (table
  definitions, limits, `struct Sess`, digest and query helpers, the four session
  functions, `origin_is_own` and `csrf_gate`), into a new
  `packages/records/app/src/session.cave`. `main.cave` uses it and no longer
  defines those items.
  - **Allowed:** moving or making `pub` anything else that was needed. An
    import cycle is `E0604`.
  - **Required:** behaviour must not change at all, and `cave check` must be
    clean.
- **Maintainer's setup error:** TASK.md gave the reference's path as
  `docs/ai/language-reference.md`, but the file was copied to
  `docs/language-reference.md`. The same wrong path was in the CSV-export and
  bug-fix tasks above. The agents found the file in every case, and this agent
  reported the error.

**Held-out acceptance.**
- **Both earlier held-out clients** (CSV export and authorization) were run
  against the rebuilt app, compared with the original app's output.
- **The repository's 52-test records suite** was run on the agent's two files.
- **Structure:** none of the named items may be defined in `main.cave`.

**Outcome: done-when met.** The maintainer rebuilt the agent's sources with the
eval compiler.
- **Structure:** `main.cave` (3,202 lines) defines none of the session items.
  `session.cave` (361 lines) defines all of them.
- **Held-out clients:** both match the original app's output, 5 of 5 runs each.
- **The records suite:** 51 of 52 passed. The failure is
  `records_dynamic_registration_failure_prevents_port_publication`: it copies
  `main.cave` **alone** into a scratch directory and builds it there, so
  `session.cave` was missing. That is an assumption in the test, not a change
  in behaviour. With the test changed to copy the app's other source files too,
  all 52 pass. The change is in this commit.
- **Packaging:** `package.sh` stages the split app unchanged.

Per the agent's report:
- **No compiler errors.** The first check after the split passed.
- **The split:** it moved the 334-line section verbatim, added 14 `pub`s and
  14 `use session::…` lines, and changed no logic.
- **Its own check:** it built the original first. Its differential harness ran
  the CLI cases plus about 150 HTTP requests, then dumped the schema and data.
  It produced identical 2,539-line transcripts for the original and refactored
  binaries, and was deterministic across two runs of the original.

**Its notes, checked:**
- **"The reference is not at the path TASK.md gives."** True. It was the
  maintainer's setup error, recorded above.
- **"The README's build and verification steps mention `cargo`, `quarry` and a
  Rust test file this copy lacks."** That is how the evaluation was set up, not
  a gap.
- **"Unused imports are accepted silently, so stale `use` lines are easy to
  leave behind."** True, and the maintainer checked it.
  - **Six of `main.cave`'s imports are unused:** `granite::ReadResult`,
    `RouteMatch`, `FormResult`, `SessionCookie`, `is_session_token` and
    `origin_allowed`.
  - **How it was checked:** the app still checks clean with all six deleted.
  - **Four were already unused** in the original single-file app. The last two
    became unused when the session code moved.
  - **Nothing reports them.** The reference already says so ("Cave has no
    warnings yet").
  - **Recorded as an open proposal, not implemented.** The candidates are
    Cave's first warning (which affects `--json`'s `ok` and errors fields and
    Quarry's output) or a read-only analysis query. The choice belongs in an
    ADR.

## 2026-12-09 — A3 bug fix from a user report (records authorization leak) on Haiku

**Setup.** The task was a bug fix in an existing application, given as a user
report rather than a location.
- **The planted bug:** in a copy of the records app (as of 6b6d147), the
  maintainer took the owner condition out of the JSON detail query
  (`render_json_show`: `WHERE id = ?` instead of `WHERE id = ? AND owner_id = ?`,
  and the matching bind). Any signed-in user could then read any record at
  `/records/<id>.json`, and nothing was audited.
- **What the agent had:** the compiler, the app, Granite, Quartz, the reference
  and a `build.sh`. The repository's tests were not included; one of them,
  `records_owners_are_isolated`, fails on the planted bug.
- **The report:** "as bob, `/records/1.json` showed alice's record; `/records/1`
  says not found". The agent was asked to reproduce it, find the cause, fix it,
  change nothing else, and say whether other routes have the same problem.

**Held-out acceptance.** A maintainer-written client checks:
- that each user can read their own record;
- that another user's record gets exactly the same status, `Content-Type` and
  body as a missing one;
- that the attempt adds one `authz_denied` row to the audit table, while a
  missing id adds none;
- that a third user is refused too;
- the HTML detail, edit and delete pages, the list, the anonymous request, and a
  non-canonical id.

The expected output comes from the original app, and it agrees with the
README's ownership rules. The planted bug differs on four lines.

**Outcome: done-when met.**
- **The fix:** the agent's `main.cave` is byte-identical to the original
  source. It restored exactly the removed condition and bind, and changed
  nothing else.
- **Held-out client:** the maintainer rebuilt the agent's sources with the eval
  compiler and ran the client ten times. All ten transcripts matched.
- **Temporary files:** no stray files appeared in `/tmp`.

Per the agent's report:
- it found the cause by comparing `render_json_show` with the HTML
  `render_show`, which has the owner condition;
- it then checked every SQL statement on `records` for an owner condition, and
  found that the JSON detail query was the only one missing it;
- it reproduced the leak before the fix and confirmed the 404 and the audit
  rows after it;
- it hit no compiler errors.

**Its notes, checked:**
- **"The README's Build section uses `quarry`, which this directory lacks."**
  That is how the evaluation was set up, not a gap. The same section also gives
  the direct `cave build --dep …` command, and the task supplied `build.sh`.
- **"`cave --help` does not say how to reach `serve`, `adduser` or `claim`."**
  Those are the records app's own subcommands, not the compiler's, and the
  README documents them. No change.

## 2026-12-09 — A3 feature addition to an existing app (records CSV export) on Haiku

**Setup.** This is the first evaluation that adds a feature to an existing
application. Earlier repair evaluations changed small programs they were
given, not applications.
- **What the agent had**, all as of fe3c5a9:
  - the compiler;
  - the records app (`packages/records`: its 3,522-line `main.cave` and README);
  - Granite and Quartz;
  - the language reference;
  - a `build.sh`.
- **What it did not have:** the repository's tests.
- **Task:** add `GET /records.csv`.
  - **Signed in:** `text/csv; charset=utf-8`, every one of the signed-in
    user's records in ascending id order, a header line, CRLF line ends, and a
    field quoted only if it contains a comma, a double quote, CR or LF (with `"`
    doubled).
  - **Not signed in:** exactly the unauthenticated `/records.json` response.
  - **Other methods:** `405` with `Allow: GET`.
  - **Storage failure:** `500`.
  - **Also:** update the README; change nothing else.

**Held-out acceptance.** The maintainer wrote a client and wrote its expected
output by hand from the specification.
- **Requests:** it creates three users and seven records, including a comma, a
  quote, an LF, a CRLF, a bare CR, a tab and non-ASCII text. Then it checks:
  - each user's CSV body and headers;
  - the anonymous response against `/records.json`'s;
  - `POST /records.csv`;
  - an existing JSON and HTML route;
  - a near-miss path.
- **Validation:**
  - a maintainer-written reference implementation matched;
  - the unmodified app did not: an anonymous CSV request gets a `303` there,
    because the sign-in gate sends any non-`.json` GET to the login page;
  - a variant that does not quote a bare CR did not match either. The first
    version of the client missed that variant, so the bare-CR record was added.

**Outcome: done-when met.**
- **Held-out client:** the maintainer rebuilt the agent's sources with the eval
  compiler and ran the client ten times. All ten transcripts matched.
- **Existing behaviour:** the repository's records-app suite
  (`cargo test --test records_app`, 52 tests), run against the agent's
  `main.cave` and README, passed in full.
- **The change:** about 120 added lines and 4 changed (117 added and 4 removed in `main.cave`, 3 and 1 in the README). It adds a route id, a
  CSV renderer, the sign-in-gate case and the 405 case. The agent found the
  sign-in gate's `.json` test, which is the non-obvious part, on its own.

Per the agent's report:
- **Compiler errors:** none. The change compiled on the first attempt.
- **Tools used:** the README and the source. It did not use
  `analyze --inspect`.
- **Its own tests:**
  - a byte-for-byte comparison of every existing route (15 paths × GET, POST and
    PUT, anonymous and signed in) between the old and new binaries;
  - 37 CSV checks, including 250 records for one user and a storage failure.

**Its notes, checked:**
- **"The README does not say where to add tests for a new route."** False. The
  README's Verification section names `crates/cave-cli/tests/records_app.rs`.
  The agent's directory did not contain that file.
- **"Renaming a table and renaming it back makes the app refuse to start."**
  True. The maintainer reproduced it: SQLite stores the renamed definition as
  `CREATE TABLE "records" …`, and the startup check compares the stored text
  exactly. **Documented** in DEPLOY.md (Operating).
- **"The specification did not say what a query string on `/records.csv`
  does."** A gap in the task, not in Cave.
  - **Its choice:** an anonymous request gets the JSON `401`; a signed-in one
    gets `404`, as `/records.json?x=1` does.
  - **Not tested** by the held-out client.

## 2026-12-08 — A3 persistent counter service on Granite on Haiku

**Setup.** A fresh agent on Haiku had the compiler, the reference and the
Granite package (source and README), all as of a5b264b, and nothing else.
The task was a server, `counter STATEFILE PORTFILE N`, that:
- loads a decimal count from STATEFILE (missing means 0, anything malformed
  exits 2);
- writes its port to PORTFILE;
- answers exactly N requests: `GET /count`, `POST /incr`, `POST /reset`, and
  404 for everything else;
- saves every change crash-safely ("follow the standard library's
  recommended recipe"), leaves no temporary files, and answers 500 with the
  count unchanged if a save fails;
- serves at most 3 requests per connection: the 3rd answer and the N-th
  answer say `Connection: close` and the server closes, every other answer
  says keep-alive, and closing must not reset a client.

The acceptance client and its reference model were written by the
maintainer and kept out of the agent's directory. The client was first
validated against a separate reference server, and against a broken one
that never closes, which it caught. It runs:
- two sessions on one state file (7 and 5 requests), with connections of
  3, 2 and 1 requests, checking the server closes after each 3rd;
- after each session, the exact state-file content and that nothing else is
  left in the directory;
- a malformed state file, which must exit 2.

**Outcome: done-when met.** The maintainer rebuilt `counter.cave` (337
lines) with the eval compiler and ran the held-out client ten times; all
ten transcripts matched the model.
- The save routine follows the recipe: `create_file`, `sync_fd`,
  `close_fd`, `rename`, `sync_dir`, and `remove` on failure.
- Connections are closed with `close_conn_graceful`.

Per the agent's report:
- it hit three compiler errors (E0405, E0403, E0300) and fixed each from the
  error's note;
- it found the APIs through the reference, the Granite README and
  `cave analyze --inspect`.

**Its notes, checked:**
- **"`cave analyze --help` prints the top-level usage, not analyze-specific
  help."** By design (ADR 0107): the full help lists every command's options,
  including `--inspect`. But checking showed that requested help went to
  stderr, so `cave analyze --help | grep inspect` found nothing. **Fixed**
  (ADR 0158): requested help is on stdout.
- **"The reference does not say that `&mut` parameters need `&mut *x` to be
  passed on."** False. The reference covers the reborrow (the
  `take(&mut *buf)` example and `add(&mut *c)`), and E0405's note gives the
  same fix.
- **Process:** the agent's own test harness first created temporary
  directories in the system `/tmp`, outside its working directory, against
  its instructions; it reported this itself. The maintainer removed the
  non-empty ones, which held only its `state.txt` and `port.txt`. Five empty
  ones could not be attributed for certain and were left. The maintainer's
  client had also used `/tmp`; it now creates its directories beside its
  output.

## 2026-12-08 — A3 in-memory notes HTTP service on Granite on Haiku

**Setup.** A fresh agent on Haiku had the compiler, the reference and
the Granite package (source and README), all as of 51520b4, and nothing
else. The task was a server, `notes PORTFILE N`, that:
- listens on an OS-chosen loopback port and writes the port to a file;
- answers exactly N requests and then exits 0;
- serves `GET /health`, `GET /notes` (keys in byte order with value
  lengths), and `PUT`, `GET` and `DELETE` on `/notes/KEY`. Bodies are
  binary-safe, up to 1024 bytes.
- returns 201 or 200 for a create or an update, 400 for an invalid
  key, and 404 for everything else.

The acceptance client and its reference model were written by the
maintainer and kept out of the agent's directory. They send 23
requests, including:
- a binary body containing `00` and `ff`;
- a 32-byte key and a 33-byte key;
- an upper-case key and a percent-encoded key;
- a deeper path and the wrong method;
- an exact 1024-byte body.

**Outcome: done-when met.** The maintainer rebuilt `notes.cave` (360
lines) with the eval compiler and ran the held-out client ten times.
Every transcript (statuses, Content-Types, exact bodies, exit 0)
matched the reference model. Per the agent's report:
- its first build succeeded and it hit no compiler errors;
- before building, it removed a `const` and qualified
  `ReadResult::Ready` patterns it had assumed.

The agent routed by hand from `request_method` and `request_target`,
because the 400-versus-404 rule for invalid keys does not map onto
Granite's dynamic routes.

**Its notes, checked:**
- **The Granite README "Sketch" was not valid Cave.** True. It used
  `loop`, an undeclared `carry`, and passed a `Conn` where `&Conn` is
  required. **Fixed:** the Sketch is now a complete typed-layer server,
  which `readme_sketch_serves_and_exits` builds from the README and runs:
  - two requests on one kept-alive connection;
  - a third on a new connection;
  - then the server exits 0.
- **The last answer before the server stops can say `Connection:
  keep-alive`.** True; `send_response` reports the parser's
  disposition. The new Sketch text says so. A typed way to force close
  is left as a possible Granite addition.
- **`fs` has no `rename`, so the port file cannot be published
  atomically.** True. The acceptance client waits for a non-empty file.
  Not changed; this is an `fs` API gap.
- **`const` is not listed under "Not yet implemented".** It is not in
  the language and not listed. Not changed in this slice.

## 2026-12-08 — A2 mini SMTP responder over loopback TCP on Haiku

**Setup.** A fresh agent on Haiku, with only the reference and the
compiler as of cbe0b2c. The task is one program that listens on an
ephemeral loopback port and forks:
- **The child is the server.** It sends `220 ready`, splits the input
  into CRLF lines across reads, and answers `HELO`/`NOOP`/`QUIT`, an
  unknown command, and a line over 64 bytes. It uses receive timeouts.
- **The parent is the client.** It sends three commands in one send, one
  command split across two sends, a 70-byte line and `QUIT`, then prints
  the replies.

The expected transcript was written by the maintainer and kept out of
the agent's directory. The prompt told the agent not to open the
held-out directory.

**Outcome: done-when met.** Re-run by the maintainer ten times, every
run exits 0 with stdout byte-identical to the held-out transcript and
empty stderr. The program is 186 lines. Per the agent's report, its
first compile was clean and it hit no obstacles.

**Its notes, checked:**
- **The reference has no `net` section, and the `proc` section does not
  mention `fork`, `wait_any` or `exit_now`.** True. The agent got by
  only through `--inspect` doc comments. **Fixed:** a new section, "TCP
  over loopback (`net`, `proc::fork`)", covers:
  - descriptors, listen/accept/connect, partial `recv`/`send`, timeouts
    and `ignore_sigpipe`;
  - fork, `exit_now` and `wait_any`;
  - a checked example, run by `reference_tcp_loopback_example_runs`.

  The `proc` section points to it.
- **It used `set_recv_timeout` on the listening socket to bound
  `accept`, without knowing whether that works.** It does on Linux: a
  300 ms timeout makes `accept` return `-11` (`EAGAIN`) after about
  300 ms. **Documented**, and pinned by
  `recv_timeout_bounds_accept_as_documented`.
- **Qualified calls without a `use`, and comparing an `i64` with the
  literal `0`, are not stated near `net`.** Both are covered by general
  rules in Modules and Expressions. Not changed.

## 2026-12-08 — A2 mail-spool journal recovery on Haiku

**Setup.** A fresh agent on Haiku, with only the reference and the
compiler as of cbe0b2c. The task is a durable-queue workload from the
project's list:
- replay an `ENQ id rcpt` / `ACK id` / `NACK id` journal;
- report malformed, duplicate and unknown-id lines on stderr with line
  numbers;
- treat a message as dead at its third `NACK`;
- print dead and then pending messages;
- write a compacted journal (create or truncate, then sync), exiting 1
  on error lines and 2 on I/O failure.

The expected stdout, stderr and compacted journal were computed
separately in Python and kept out of the agent's directory.

**Outcome: done-when met.** Re-run by the maintainer with a fresh output
path, all three outputs match the held-out files byte for byte, and the
exit status is 1. The program is 296 lines.
- An unwritable output path and a missing journal each exit 2 with a
  message.
- The program checks `write_all`, `sync_fd` and `close_fd` on the
  compacted file.

Per the agent's report, its first compile was clean, and it had no
obstacles. It relied on the file recipes, `create_or_truncate` with
`into_fd`, `sync_fd`, and the owning-sequence rule (pop and rebuild) to
remove a pending message.

**Its notes:** no reference errors. It named two easy-to-miss rules, both
already documented: a string literal must be bound before it is borrowed
(`E0315`), and an unused owning `Some(m) =>` binder is dropped at the end
of its arm. Nothing was changed. Together with the CIDR evaluation
below, this is a second negative result: neither task exposed a compiler
or reference gap.

## 2026-12-08 — A2 IPv4 CIDR blocklist matcher on Haiku

**Setup.** A fresh agent on Haiku, with only the reference and the
compiler as of cbe0b2c. The task:
- read a blocklist of `a.b.c.d/n` entries, with blanks and `#` comments;
- report each invalid entry on stderr with its line number;
- for each address in a second file, print `listed <first matching
  entry>`, `ok` or `invalid`;
- exit 1 if the blocklist had an invalid entry.

It covers this workload from the project's list: IP lookup with bit
masks done in arithmetic, since Cave has no bitwise operators, plus
strict octet parsing. The expected outputs were computed separately in
Python and kept out of the agent's directory.

**Outcome: done-when met.** Re-run by the maintainer (and again by the
reviewer), the final program compiles cleanly, stdout and stderr match
the held-out files exactly, and the exit status is 1. The program is
213 lines. Per the agent's report, its first compile was clean, and its
about six runs all checked output and edge cases; none fixed an error.
There is no build log to confirm that independently.

The prompt told the agent about an `analyze --list MODULE` option. No
such option exists: the module listing is `--inspect MODULE`. Per its
report, the agent never used it.

**Its notes, checked:**
- **The `args` section shows only the `use args::count` form.** True. The
  general rule (a qualified call needs no `use`) was already stated under
  Modules, but not near `args`. **Fixed:** the `args` section says
  `args::count()` and `args::get(..)` work without a `use`.
- **The reference doesn't say what `write_all` does with an empty
  buffer.** True. It writes nothing (no system call) and returns `true`.
  **Fixed:** stated after the `write_all` description.

Both are pinned by `qualified_args_and_empty_write_all_as_documented`.
This is a negative result for compiler work: this task exposed no
diagnostic or language gap.

## 2026-12 — SQLite bounce report on Haiku

**Setup.** A fresh agent on Haiku, with only the reference and the
compiler as of 8ecb267. The task: load `KIND,ADDRESS` rows into an
in-memory SQLite table (kind and domain) with a prepared `?` statement,
then print hard and soft counts per domain from one grouped query,
checking every SQLite call and exiting 100 on any failure.

**Outcome: done-when met.** Re-run by the maintainer, the output matches
`expected.txt` and the exit status is 0.

**Its one real obstacle: a silent exit 100.** It bound the text values
with `bind_bytes`, which stores BLOBs, so `column_text` then failed with
`Sql(20)`. The program exited 100 with nothing to say which call failed.
It found the cause by numbering each failure exit, then read it in
`--inspect sqlite::column_text`.
- **The reference's SQLite section never mentioned `bind_bytes`** or
  that `column_text` needs TEXT. True. **Fixed:** the section says to bind
  text with `bind_text`, that `bind_bytes` stores a BLOB, that
  `column_text` on one is `Err(SqlError::Sql(20))`, and that
  `column_bytes` reads it. Checked by a test.
- **The `sqlite` module has no way to read SQLite's error message.**
  True: only numeric codes were exposed. **Fixed (ADR 0151):**
  `sqlite::errmsg(&db)` returns SQLite's message for the last failed
  call.

**Its other notes, checked:**
- **E0100 on `SqlError::Sql(c) =>` named the fix** (the variant alone in
  a pattern). True.
- **Printing a number to stderr needs a hand-built buffer.** True:
  `print` writes to stdout, and stderr is `fs::write_all(2, &buf)`. Not
  changed.

## 2026-12 — relay-config validator with `Result` and `?` on Haiku

**Setup.** A fresh agent on Haiku, with only the reference and the
compiler as of 3ffbda2. The task: validate a `key=value` config file
(four required keys, ranges, comments and blank lines), model failures
as an enum, return `Result<..., ConfigError>` from the parsers and
propagate with `?`; only `main` prints. Five files: one valid, and one
each for a non-number, a missing `=`, a missing key and an out-of-range
value.

**Outcome: all five done-when checks met.** Re-run by the maintainer:
exit 0 and matching stdout for the valid file, exit 1 and matching
stderr for the other four.

**Its only error:** one E0505 (a buffer moved on some paths only). The
note's first option, which the agent used, fixed it.

**Its notes, checked:**
- **The reference does not say whether `Result<(), E>` is valid.** True,
  and it is not: there is no unit type, and `()` in a type was E0102
  with no note. **Fixed:** E0102 on `()` now notes this and names
  `Result<bool, E>` with `Result::Ok(true)`, and "Not yet implemented"
  lists the unit type with that idiom.
- **`is_utf8` takes an owned `bytes`.** A misreading: the reference says
  `is_utf8(b)` takes the buffer itself and does not consume it.
- **No `for`, `break`, `continue`, character literals, `match` as an
  expression, or split/trim helpers.** True, and each is documented
  (the reference says "Cave has no character literals" and writes bytes
  as numbers). Not changed.

## 2026-12 — suppression-list merge on Haiku

**Setup.** A fresh agent on Haiku, with only the reference and the
compiler as of a59d7fd. The task: read `addresses.txt` and
`suppressed.txt`, compare addresses as ASCII lowercase, remove duplicates
and suppressed addresses, print the rest sorted in byte order, then
`read N addresses, U unique, S suppressed, K kept`.

**Outcome: done-when met on the second `check`.** Re-run by the
maintainer, the output matches `expected.txt` byte for byte and the exit
status is 0.

**Its only errors:** two E0405s, a `&mut` parameter passed on bare
(`keep_line(out, line)`). The note named `&mut *out`, which the agent
used. **Fixed:** E0405 on a bare name passed where a `&mut` (or `&`)
reference is expected now also carries the reborrow as an edit
(`&mut *out`, `&*out`). It is kept only when the edited program then
checks clean (ADR 0086), so here, with two E0405s, both edits are
certified together.

**Its notes, checked:**
- **No built-in sort, set or map, no line splitting or trimming.** True:
  the reference's recipes are hand-written (insertion sort, a byte loop
  for lines). Not changed: these are library work for later milestones.
- **No `_` wildcard arm.** True and documented: every variant is listed.
- **`==` is not defined for `bytes`; `std::bytes_eq` is.** True and
  documented.

## 2026-12 — diagnostic-driven repair of a Rust/Go-habit program on Haiku

**Setup.** A fresh agent on Haiku, with only the reference and the
compiler as of 791c64f. It was given a 41-line word counter written with
Rust and Go habits (`for i in 0..cs.len()`, `let mut`, bare `Some`/`None`,
`cs[i].name`, `counters.push(...)`). It was told to keep the structure
and drive the repair from `cave check --json`, not rewrite from scratch.

**Outcome: done-when met in three `check` runs** (11 errors, then 1,
then 0). Re-run by the maintainer, the repaired program prints `3`, `2`,
`1` and exits 0.

**The first `check`, re-run by the maintainer on the original:** 11
errors.
- 7 named the fix in the message or a note: `let mut`, `for`, method
  `push`, `Some(...)`, and three E0315s on a field of a sequence element.
- 2 were cascades of the `for` header: the parse error at `0..` and the
  undefined loop variable `i`. A third, E0509 on the struct literal, was
  a cascade of the method call and went away with it.
- `return None` had no note. **Fixed:** it now notes `Option::None`, as
  `Some(...)` did.
- In report order, the `0..` parse error comes before the `for` error.
  Report order is ADR 0130's contract and is not changed. Not fixed.

**The second `check`:** E0505 (`w` moved on some paths only). Its notes
gave both fixes, and the agent used the documented "move it into a
function that does nothing with it" form.

**Its JSON notes, checked:**
- **`fix` was `null` on all 12 diagnostics.** True for the 11 re-run (the
  12th, E0505, per the agent). `let mut` has an
  edit (to `var`), but an edit is certified only when the edited program
  then checks with no errors at all (ADR 0086), and here other errors
  remained. Alone, `let mut x = 1` gets the edit. The `for` and method
  diagnostics carry none by design (ADR 0094 §4). Not changed.
- **Only E0505 has `related` spans.** None of the 11 re-run has any; E0505
  per the agent. Not
  changed.
- **The second `check`'s source was not kept,** so its E0505 details
  are the agent's report, not re-run.
- **`cave explain E0100` only says the parser expected a different
  token.** True. E0100 covers many forms, and its message carries the
  specific advice. Not changed.

**Found in review of 791c64f:** an indexed write or element borrow whose
base is not a place (`zz[0:2][yy] = ww`) reported the base twice and never
checked the index. Fixed: it is now reported once, and the index and
value are checked.

## 2026-12 — A2 two-module delivery-queue simulator on Haiku

**Setup.** A fresh agent on Haiku, with only the reference and the
compiler as of 4585af8. The task: a library module `queue.cave` (public
`State` enum, a message struct owning `bytes`, functions applying
attempt results, the state rules kept there) and `main.cave` reading
`enqueue`/`attempt` lines, reporting an unknown message on stderr, and
printing each message's final state.

**Outcome: done-when met on the second `check`.** Re-run by the
maintainer, stdout matches, stderr is `unknown message msg9`, and the
exit status is 1.

**Its first `check` had six errors, all with a note that gave the fix:**
- 3 × E0300, a string literal passed to `&str` ("bind it first").
- 1 × E0100, a leading `||` on a continuation line (the leading-operator
  note).
- 2 × E0315 on `len(next_word(line, &mut cur))` ("a function call's
  result is a temporary value … bind it first").

**Its notes, checked:**
- **The reference does not say `len` needs a place.** True. Probing
  further found that `len("abc")` and `len(b[i:j])` are E0315 too, with no
  note, and that the reference's own `len` example, `len("héllo")` is 6,
  does not compile. Fixed: the `len` row says the operand must be a place
  and shows the bound form; E0315 on `len` of a string literal or a
  valid byte-slice expression now has a note saying to bind it first (only for
  `len`: for `to_str`, a bound literal would still be the wrong type).
- **It did not try `==` on enum values** and avoided it. Not a reference
  gap: the reference never offers `==` for enums.
- **`pub struct` fields are reachable from other modules,** so the
  state rules are a convention. True, and documented. Not changed.

## 2026-12 — A2 unfamiliar package from compiler facts only (Quartz) on Haiku

**Setup.** A fresh agent on Haiku, with only the reference as of
7074a4d and the compiler as of 3c180b0 (3c180b0 changed docs and one test, not the compiler), plus
the Quartz package in `deps/quartz`, which
it was told not to read. The task: convert a CSV (quoted fields, UTF-8,
a tab in one field) into a one-line JSON array using Quartz's appenders,
not hand-written escaping.

**Outcome: done-when met, byte-identical.** Re-run by the maintainer,
`cmp` against the expected bytes succeeds (exit 0). The agent never
opened the package. It used `analyze --dep quartz=deps/quartz --inspect
quartz` for the listing, then `--inspect quartz::<name>` for the doc
comments (which told it `append_json_member_name` includes the colon).

**Its only errors** were 13 × E0601 "module `quartz` is not available"
from a `check` without `--dep`. Nothing said where the module was looked
for or that `check` accepts `--dep`; `--help` showed `check <file.cave>
[--json]` only.
- Fixed: E0601 names the file it looked for and, when no `--dep` was
  given, the `--dep quartz=DIR` form; E0600 adds the same form.
- Fixed: `--help` and the reference say `check`/`run` take the build
  options, and that `--inspect` works on a `--dep` package.

**Its other notes, checked:**
- **The `--export` manifest has fewer docs than `--inspect`.** True: the
  manifest has no doc comments at all (the agent's three `"doc"`
  matches are a parameter named `doc`). Per INTERFACE.md it mirrors
  the `--inspect alias` listing. Recorded as a candidate in STATUS.
- **`analyze` with no flag prints ~2,900 lines** and the reference does
  not describe the default. True. Not changed.

## 2026-12 — A2 SPF record parser on Haiku (after ADR 0150)

**Setup.** A fresh agent on Haiku, with only the reference and the
compiler as of 7074a4d. The task: parse `DOMAIN RECORD` lines of SPF
TXT records into an enum `Term` with payload variants (`Ip4(bytes)`,
`Include(bytes)`, `All(u8)`, …) through a `Result`-returning function,
and report the include count and the `all` qualifier, or the first error.

**Outcome: done-when met on the first `check`, with no diagnostic.**
Re-run by the maintainer, the six lines match and the exit status is 1.
It read the file with `fs::read_all` (ADR 0150), the first evaluation to
have it, and wrote no read loop.

**Its notes, checked:**
- **The `x.len()` / `xs.push(v)` row in "Coming from" looked garbled.**
  It listed two diagnostics separated by " / ". Fixed: the row labels each.
- **Unused binders and `_` are not described.** True. Probing showed
  that `_` is an ordinary name (it can be read), and that a repeated
  binder (`Two(x, x)`) is accepted, binding the last field. ASan/UBSan
  is clean with owning payloads in both placements, so nothing leaks.
  Fixed: the reference states all three. Whether to reject repeated
  binders, or reading `_`, is an owner question (it rejects programs
  that compile today).
- **"Checked (2026-12)" stamps are unexplained.** They mark claims the
  suite or a maintainer ran. Not changed.
- **Slicing a `&bytes` versus a `bytes` is not stated.** It is: "`base`
  may be a `&bytes`, auto-dereferenced" in "Read-only byte slices".

## 2026-12 — A2 top relay addresses by count on Haiku

**Setup.** A fresh agent on Haiku, with only the reference and the
compiler as of bb89ffe. The task: from a 309-line Postfix log, count
lines per `relay=NAME[ADDR]` address (IPv4 and IPv6) and the bounced
ones, keep one owning struct per address in a sequence, sort by count
descending then address, and print the top N.

**Outcome: done-when met.** Re-run by the maintainer, `-- mail.log 5`
prints the expected five lines and exits 0, and `-- mail.log x` exits
2. One check failed first, with seven E0300 errors: string literals
passed to a `&str` parameter. The note ("bind it first … then pass
`&s`") gave the fix; the agent changed its helper to take `str`
instead.

**The approach:** `struct Relay { addr: bytes, total: i32, bounced:
i32 }` in a `[Relay]`, a linear `bytes_eq` lookup, and an insertion sort
using `std::bytes_cmp` for the tie-break.

**Its notes, checked:**
- **"Reading a whole file" needs a 65,536-iteration `push` loop** to
  size the buffer. True, and every recent file task copied the same 25
  lines. Fixed: `fs::read_all` and `fs::read_to_end` (ADR 0150).
- **`count()` for `-- a b` is not stated.** The reference says argument
  zero is the executable path, so the answer (3) follows. Not changed.
- **The string-literal rule is easy to miss.** It is in the "Coming
  from" table and has its own E0300 note, which fixed it on the first
  try. Not changed.

## 2026-12 — A2 bounce (DSN) status classifier on Haiku

**Setup.** A fresh agent on Haiku, with only the reference and the
compiler as of e4fce24. The task: read RFC 3464-style per-recipient
blocks, parse each `Status: X.Y.Z` into `Result<Class, …>` (multi-digit
Y and Z allowed), classify with an enum and `match`, print one line per
block and a summary, and exit 1 if any block is invalid. The sample
includes a malformed status (`5.x.1`) and a block with no status.

**Outcome: done-when met with no compile error.** Re-run by the
maintainer, the output matches exactly and the exit status is 1. The
agent ran `cave check` once and `cave run` four times. It handled a
file without a trailing newline and the missing-file and usage cases.

**The approach:** a line scanner with block state, `?` inside the
status parser over `std::parse_nonnegative_i64`, an `if` on the parsed
class (Cave has no integer patterns), and `match` on the `Result` and
on the `Class` enum.

**Its notes, checked:** three of its "missing" items are in the
reference already. Qualified calls need no `use` (the module
section's first rule, with `fs::write_all` as the example), `[bytes]`
is documented with `seq_new`/`push`, and `args` shows its `use` lines.
Nothing was changed for this run.

## 2026-12 — A2 email header unfolding on Haiku

**Setup.** A fresh agent on Haiku, with only the reference and the
compiler as of e4fce24 (the release binary rebuilt before the snapshot).
The task: print every header named NAME from an `.eml` file, with
case-insensitive names, folded lines unfolded (CRLF removed, leading
whitespace kept), the body excluded, and exit 0/1/2 for
matched/none/error. The sample mixes CRLF, a tab fold, a space fold, a
lowercase repeat of `Received`, an empty value and a body line that
looks like a header.

**Outcome: every done-when check met.** Re-run by the maintainer:
`received` prints both headers (the tab preserved), `subject` prints
`Quarterly report, part 1`, `x-empty` prints one empty line, and `body`
and `nosuch` exit 1. The agent wrote no program that failed to compile.

**The approach:** read the file into `bytes` with the reference's
whole-file recipe, scan lines by byte index, compare names with
`std::bytes_eq_ignore_ascii_case`, and accumulate the matching header's
value in a `bytes` buffer flushed at the next header or the blank line.

**Its only obstacle was the command line.** My task text gave the
invocation as `./cave run hdr.cave msg.eml NAME` without `--`. That
fails with "expected a single input file", which did not say that
program arguments follow `--`. The agent found the `--` form in the
reference's command table. It also read the reference's "with no
delimiter … no program arguments are passed" as wrong. The sentence
was true, but it read as if the extra arguments would be ignored.
- Fixed: the error names the rejected operand, and for `cave run` a
  note gives the `--` form: "note: program arguments go after `--`; to
  pass `msg.eml` to the program, write `cave run FILE [options] --
  msg.eml ...`". `-v` (an unknown option) gets the same note. The first
  draft of the fix counted operands outside the parser and named `x`
  for `-o x msg.eml`; the parser now reports the operand it rejected.
- Fixed: the reference says an extra operand without `--` is an error.

**Other notes from the agent, checked:**
- It wanted an example of passing a `&mut` parameter on as `&` (it
  found `&*cur` through the reborrow rule). Not changed.

## 2026-12 — A2 mail-log splitter writing four files on Haiku

**Setup.** A fresh agent on Haiku, with only the reference and the
compiler as of a170828 (the release binary rebuilt before the snapshot).
The task:
- split `mail.log` by `status=` into `sent.log`, `bounced.log`,
  `deferred.log` and `other.log`;
- keep all four `File`s open;
- create each one fresh, so a second run writes identical files;
- close them, and print a summary.

**Outcome: done-when met on the third check.** It took 6 invocations in
all. Re-run by the maintainer, it prints `sent 3`, `bounced 1`,
`deferred 1`, `other 4`, and a second run leaves the four files' MD5s
unchanged.

**The approach:**
- `fs::create_or_truncate` with `?` in a `Result`-returning helper;
- the four `File`s passed by value to a function that borrows them for
  `fs::write_file` (with a short-write loop), then closes each with
  `fs::close` and checks the result;
- `[i32; 4]` counters.

**Its only error** was E0200, "call to undefined function `close`",
with no note. The agent worked out `fs::close` itself.
- Fixed: E0200 now names the qualified function when exactly one public
  function of that name exists in a loaded module other than `std`:
  "`fs::close` is a public function of built-in module `fs`: call it
  as `fs::close(...)`, or add `use fs::close`". `std` functions keep
  their own note.
  - **A non-built-in module** may be loaded only as a dependency of a
    dependency, which this module cannot reach. Its note therefore
    states the fact and the condition, not an instruction (review of
    e80235b).

**One claim was wrong.** It said `write_file` is missing from
`analyze --inspect fs`. It is listed:
`extern "C" fn write_file(f: &File, buf: &bytes) -> i64`.

## 2026-12 — A2 two-file SMTP command classifier (modules) on Haiku

**Setup.** A fresh agent on Haiku, with only the reference and a
compiler snapshot. The task:
- `smtp.cave` exports a `Cmd` enum with owned `bytes` payloads, plus
  `classify` and `reply_code`;
- `main.cave` imports it, reads a CRLF session file, and prints the reply
  codes and arguments.

**Outcome: done-when met on the second check.** It took 6 invocations in
all. The output was correct on its 14-line session: mixed-case verbs,
`RCPT TO:<>` and malformed lines among them.
- **Modules worked as documented:** file layout, `pub`, `use smtp::Cmd`,
  qualified calls, and bare variant patterns in `main`.

**Errors:**
- **E0602 for `std::ascii_lower` was a maintainer error, not a compiler
  bug.** The snapshot binary was built before ADR 0147's `std` edit. The
  release build was stale, while the e2e tests used a fresh debug build.
  The current compiler accepts it.
  - **Lesson:** rebuild release before snapshotting for an evaluation.
- **E0700, `match requires an enum, found &smtp::Cmd`,** had no note.
  The agent took `Cmd` by value and called `classify` twice.

**Its other report was wrong.** It said `let mut` gets no JSON fix.
Re-checked: `let mut y = 1` alone gets the `var` edit. Fixes are withheld when any error in the
program, in any file, would remain after every offered edit (INTERFACE.md).
The agent's E0700 was present at the time, which explains what it saw.

**Found while following up:**
- `match *c` on an owning enum, and `let y = *r` with `r: &bytes`, passed
  `check` and then hit an internal compiler error at `run`.
- This is now E0510 (ADR 0148), and E0700 notes the right form.
- The reference has a "Matching through a reference" rule.
- A non-consuming `match` is an owner question.

## 2026-12 — A2 CSV per-domain delivery report on Haiku

**Setup.** A fresh agent on Haiku, with only the reference and the
compiler as of 39a65af. The task: parse `log.csv` with quoted fields
(commas inside quotes, `""` escapes) and CRLF lines; count malformed
rows; aggregate per lowercased domain; sort by domain.

**Outcome: done-when met on the second check.** It took 4 invocations in
all. Its output on its own 16-line file was re-run and confirmed by the
maintainer: 6 domains in byte order, `malformed 7`.
- **Its one error** was E0505. `dom` was moved into a new record on one
  branch only. The note's "move it on the other paths too" fixed it with
  a by-value `discard`.
- **What it reused:** the whole-file recipe, `parse_nonnegative_i64`, and
  the pop/push insertion sort with `bytes_cmp` (ADR 0143).

**Gaps:**
- Like the de-duplicator, it hand-wrote ASCII lowercasing (`c + 32`).
  `std::ascii_lower` and `std::bytes_lower_ascii` now exist (ADR 0147).
- It guessed how blank lines and a malformed quote should be treated.
  Those were task choices, not language questions.

## 2026-12 — A2 email address normalizer and de-duplicator on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, with only the
reference and the compiler as of 39a65af. The task:
- read `addrs.txt`, handling CRLF, blank lines, surrounding spaces and
  tabs, and a final line with no newline;
- validate each address: exactly one `@`, local part length, and a
  domain with a dot that neither starts nor ends with one;
- lowercase the domain;
- print each address the first time it appears, then the invalid and
  duplicate counts.

**Outcome: done-when met on the first check, with zero errors.** It took
two invocations in all, `check` and `run`. Its output on its own 16-line
test file was re-run and confirmed by the maintainer: 7 addresses,
`invalid 5`, `duplicates 2`.

**The approach:**
- the whole-file recipe;
- byte-range trimming;
- `normalize` writing into a `&mut bytes` out-parameter;
- a linear `bytes_eq` scan over a `[bytes]` of addresses already seen;
- `discard(norm)` on every path that does not move the buffer, taken
  from the E0505 guidance before the compiler ever raised it.

**Gap:**
- whether relative paths resolve against the current directory was
  undocumented. It is now stated in "Reading a whole file".

## 2026-12 — A2 DKIM-Signature tag-list parser on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, parsed RFC 6376
tag lists:
- trimming, and a trailing `;`;
- required tags;
- error precedence: syntax, then duplicate, then missing, then version.

**Outcome: done-when met after two checks.**
- **Its one error** was E0405, from passing `tags`, a `&mut`. The reborrow
  note fixed it.
- **The approach:** `[Tag]` of owned `bytes` pairs, a pairwise `bytes_eq`
  duplicate check, and a byte-range trim helper.

**Gaps:**
- **String escapes:** whether `\n` works was undocumented, so the agent
  appended byte 10 by hand.
- **A leading `&&` on a continuation line:** the agent avoided it before
  compiling. Probed afterwards, it gives "expected `{` to begin a block,
  found `;`", where the `;` is the invisible line-end terminator, and no
  note.

**Fixed:**
- the escapes are documented from the lexer (no `\u`, one line, valid
  UTF-8);
- a parser note for a line that begins with a binary-only operator says
  to move it to the end of the previous line. Prefix operators get no
  note.

## 2026-12 — A1 JSON repair with certified string-literal edits on Haiku

**Setup.** A fresh agent on Haiku was given INTERFACE.md as its primary
guide. It repaired a program with:
- one typo'd call (E0200, no fix);
- four string-literal errors (E0300/E0315).

It used `check --json` and applied `fix` edits as documented.

**Outcome: done, exiting 101 as intended.**
- **First check:** every `fix` was null, because the typo had no
  certified edit. The agent fixed the typo by hand.
- **Second check:** all four literal errors carried certified fixes
  (ADR 0146).
- **Applying them:** it verified each fingerprint with FNV-1a, applied
  one fix at a time in descending offset order, and re-checked in
  between.
- **The result:** four `let textN = "…"` lines, with the arguments
  passed as `&textN`. It kept its meaning: `1 + 0 + 100`.

**INTERFACE.md gaps:**
1. "Fix `diagnostics[0]` first" conflicts with the all-or-nothing
   offering rule.
2. The prose list of candidates omitted the new kind.
3. It did not say that one applied fix stales every fingerprint in the
   report.
4. The order for applying a fix's several edits was not given.
5. Byte columns for edits versus scalar columns for spans.

**Fixed:** all five are now stated.

## 2026-12 — A2 expression evaluator with enums, `Result` and `?` on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, with the current
worktree reference. It evaluated arithmetic expressions per line:
- a token enum, an error enum, `Result` functions and `?`;
- output of `ok N`, `error division` or `error syntax`.

**Outcome: done-when met on the first check, with zero compile errors.**
The program was a recursive descent over `[Token]`, held in a `Parser`
struct.

**Gaps:**
- **No wildcard arm.** Its 8-variant `Token` was matched in full in three
  functions.
- **Not stated:** whether a copyable enum can be a sequence element in a
  struct field, and whether `p.toks[p.pos]` can be matched directly. Both
  work.

**Fixed:**
- a copyable-enum bullet, checked;
- a "classify once" idiom for living without wildcards.

The wildcard arm itself is a language addition, added to owner
question 13.

## 2026-12 — A2 SMTP `DATA` decoder on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, with the current
worktree reference. It decoded an SMTP `DATA` section (RFC 5321 §4.5.2):
- CRLF lines;
- the `.` terminator, ignoring anything after it;
- dot-unstuffing, including `.\t…` and `...`;
- writing the message to an output file.

A missing terminator must exit 3 and create no file.

**Outcome: done-when met on the first check, with zero compile errors.**
- It printed `7 70 3`. Its output is byte-identical to the expected file,
  which was kept outside the workspace.
- With no terminator, it exits 3 and creates no file.
- It wrote with `create_or_truncate`, and checked both the `write_all`
  and `close_fd` results.

**Gaps:**
- **"Reading a whole file" only counted bytes.** It did not show
  collecting a file of unknown size.
- **`read_file`'s error value** was "-1" in one place and "a negative
  value" in another.

**Fixed:** the recipe accumulates the file into `data` with
`append_byte_slice` and points to line splitting. The wording is now
`-1`. The test asserts the accumulation.

## 2026-12 — A2 token-bucket rate limiter on Haiku (after ADR 0144)

**Setup.** A fresh agent on Haiku, in a new directory, with the current
worktree reference.
- It simulated a per-sender token bucket over a time-ordered event log,
  structured around `struct Limiter` and functions taking `&mut Limiter`.
- This was the borrow pattern ADR 0144's soundness fix changed. The agent
  was asked to report any borrow error that felt like a false rejection.

**Outcome: done-when met on the first check, with zero compile errors**
(`12 4 3 1`).
- **Its structure:**
  - `[Sender]` inside `Limiter`;
  - a linear `bytes_eq` find, and an `add_sender`;
  - `record(&mut Limiter, i, t)`, which updates the element through a
    `&mut` borrow scoped in an inner block, then updates the totals.
- **The reborrow rules** (`&mut *c`, `&*l`) matched the compiler on the
  first try.
- **It reported no reference gaps and no borrow errors.**

## 2026-12 — A2 per-domain delivery report on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, given the current
worktree reference:
- grouped `recipient,status` lines by domain, with no map type;
- sorted by total descending, then by domain with `std::bytes_cmp`;
- wrote a TSV over a stale file, using `create_or_truncate`.

**Outcome: done-when met after two checks.**
- **Its only error** was E0300, for a literal passed to a `&str` helper,
  three times. The note gave the exact fix.
- **The approach:**
  - it grouped with a `[Dom]` and a linear `bytes_eq` scan, updating
    through `let e = &mut doms[i]`;
  - it sorted with the records recipe;
  - it found the file API from the reference and `--inspect`.

**Gaps:**
- the qualified call `std::bytes_cmp(...)` versus `use std::bytes_eq`: it
  wasn't clear whether a `use` is needed;
- what `close_fd`'s result means;
- forwarding `&mut [T]` needs `&mut *x`, which was stated only for
  `&mut T`.

**Fixed:**
- a "qualified call needs no `use`" bullet;
- the `write_all`/`close_fd` results and the full-check idiom;
- the forwarding bullet now names `&mut [T]` and `&mut bytes`.

## 2026-12 — A2 normalize, deduplicate and sort addresses on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, normalized email
addresses: trim, validate one `@`, ASCII-lowercase. It wrote the distinct
ones, sorted by byte order, to an output file that already held longer,
stale contents, and printed three counts.

**Outcome: done-when met on the first check, with zero compile errors.**
It printed `4 1 2`, wrote the file exactly, and a second run was
identical.

**What it found:**
- **`fs::create_or_truncate`, through `--inspect fs`.** The reference it
  was given was the promoted one, from before ADR 0141's docs, so it did
  not mention the call. It is discoverable either way.
- **Sorting `[bytes]`:** the only recipe sorts records by an integer
  field, and std had no byte-order comparison. It wrote its own
  `bytes_le` and an insertion sort.

**Fixed (ADR 0143):** `std::bytes_cmp`, and a checked "Sorting byte
strings" recipe with adjacent-duplicate skipping.

## 2026-12 — A2 sort and write an output file on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, read integers,
sorted them, and wrote them to an output path, "create the file, or
truncate it if it exists". It printed the count, minimum, maximum and
sum.

**Outcome: done-when met on the first check, with zero compile errors**
(`6 -7 100 168`, and `sorted.txt` correct). But **one requirement was
impossible:**
- `fs` had no create-or-truncate;
- `create_file` and `create_new` are exclusive (`EEXIST`);
- so the agent used `create_new`, and its program exits 1 if the output
  already exists.

It found the write path (`create_new`, `write_all`, `close_fd`) from the
reference and `--inspect fs`.

**Fixed (ADR 0141):** `fs::create_or_truncate`, which truncates only a
regular file, is documented with the write pattern. It also noted that
`open_regular_file`, `write_status` and `read_file_status` appear in
`--inspect fs` but not in the reference.

## 2026-12 — A2 two-module inverted index on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, wrote a library
module `index.cave` and a `main.cave` using it.
- **The library** exports `pub struct Index` (owning fields),
  `new_index`, `add_doc`, `distinct_words` and `docs_with`.
- **The main program** indexes files given as arguments and answers
  fixed queries.

**Outcome: success after three check rounds**, printing `6 2 2 0 2`.
- **Representation:** `[Entry]` with `Entry { word: bytes, docs: [i32] }`,
  and a linear search.
- **Its two errors were each fixed straight from the note:**
  - E0505, an owning value moved on one path;
  - E0405, with the new ADR 0137 reborrow note: "write `&mut *ix`".

**Gaps it reported.**
1. **"Not yet implemented" did not say whether maps exist.**
2. **Two things worked but were undocumented:**
   - `let e = &mut ix.words[i]`, then `push(e.docs, doc)`;
   - `push(ix.words, …)` through `&mut Index`.
3. **Passing a `&mut` where `&` is expected** (`count(ix)`): it guessed
   `&*ix`. Checking found E0405 plus E0300 with no note.

**Fixed:**
- maps, sets and hash tables are listed as not implemented, with the
  parallel-sequence pattern;
- a bullet on `&mut` elements and field pushes through `&mut`;
- the forwarding bullet covers `&mut` to `&`;
- E0405 now notes `&*c` where a shared reference is expected (ADR 0137
  extension).

## 2026-12 — A1 JSON-driven repair on Haiku

**Setup.** A fresh agent on Haiku was given a broken program in a new
directory. It had INTERFACE.md and the reference, and was told to repair
the program with `check --format=json`, keeping its structure. The first
JSON output had six errors:
- E0200, a missing `use`;
- E0405, `to_bytes(*text)` on a `&str` parameter;
- two E0300s for a string literal passed for `&str`;
- E0300, `let total: i64 = len(lines)`;
- E0305, the resulting return type mismatch.

**Outcome: repaired in two checks, the second clean.** It fixed every
error in one pass, and printed `2`, exit `3`.

**Ratings:**
- **yes:** E0200, both literal E0300s, and E0305;
- **partly:**
  - E0405, with no hint toward copying borrowed text;
  - the annotated-binding E0300, which did not say where `i32` came
    from, so it guessed which side to change.

It also noted `"fix": null` where the note names an exact edit.

**Fixed (ADR 0140):** both "partly" diagnostics now carry notes with
checked options. Machine-applicable fixes are an owner question in the
handoff.

## 2026-12-08 — A2 config parser with line-numbered `Result` errors on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, parsed
`key = value` config files with a user `enum ConfigError` carrying line
numbers. It used `Result`-returning functions and `?`, with range
checks, required and unknown keys, and exit codes.

**Outcome: success on the first check, with zero compile errors.** All
four inputs (valid, bad number, out of range, missing key) gave the
expected output and exit code, and an unreadable file exits 1.

**What it relied on without a statement in the reference:**
- `let _ = f()?`;
- reassigning a `var` after its value was moved (`push(lines, cur)`,
  then `cur = seq_new()`);
- `?` inside a `while` loop.

**Fixed:** the first two are now stated in "Owning sequences" and checked.
The third follows from the `?` rules.

## 2026-12 — A2 Postfix log statistics on Haiku, re-run after ADR 0138/0139

**Setup.** The same task, with a fresh agent on Haiku, in a new
directory. The agent was briefly given a placeholder path, then
corrected. Its first shell command failed on the missing directory; it
read nothing else.

**Outcome: success on the first check, with zero compile errors**,
printing `3 1 1 4 2 1`. The first run took two checks and five errors.
- It used `std::bytes_find_str` (ADR 0139) instead of a hand-written
  search.
- It used `std::append_byte_slice` to copy a slice range, as the new
  slice text describes (ADR 0138).
- It also used `bytes_eq` and `bytes_eq_str`.

**Remaining remark.** The integer type of slice bounds was not stated.
They may be any integer type; that is now documented and checked.

## 2026-12 — A2 SMTP command state machine on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, validated an SMTP
client command sequence with an `enum` state machine (`Start`, `Greeted`,
`Mail`, `Rcpt`). It counted accepted and rejected commands, completed
messages and their recipients.

**Outcome: success on the first check, with zero compile errors**,
printing `10 2 1 2`. A missing file gives exit 1. It used a `Session`
struct passed as `&mut`, a classifier, and `match`.

**Gaps it reported.**
- The "Reading a whole file" recipe showed the calls but not their
  signatures: that `read_file`'s count is `i64`, and `open_file`'s
  `Result` type.
- Copying a unit-only enum field out of a `&mut` struct is not stated,
  but it follows from enums being copyable.

**Fixed:** the recipe now opens with both signatures, and says to convert
the count with `as i32`.

## 2026-12 — A2 Postfix log statistics on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, analysed a
synthetic Postfix log. It counted:
- deliveries by status;
- distinct queue IDs;
- sends to one domain;
- queue IDs that were deferred and then sent.

It kept per-ID state in parallel sequences.

**Outcome: success on the second check**, printing `3 1 1 4 2 1`. A
missing file or argument gives exit 1. Its five errors were:
- four E0300 string-literal-for-`&str` errors;
- one E0200 for a missing `use std::bytes_eq`.

Both notes gave the fix.

**Gaps it reported.**
1. **There is no substring search;** it hand-wrote one.
2. **The reference says a slice cannot be "stored",** yet
   `let line = data[s:e]` worked. That is unclear.
3. **The `discard` pattern was added pre-emptively.**

**Found while checking (2), fixed (ADR 0138).** Passing a slice to a
`std` helper that takes `&bytes` gave "expected `&[u8]`, found `&[u8]`".
The message now names the two types apart, with a working conversion.
The reference now says a slice can be bound with `let`, and that it is
not a `&bytes`.

**Gap (1) is fixed** by `std::bytes_find_str` (ADR 0139).

## 2026-12 — A2 IPv4 CIDR matching on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, matched IPv4
addresses against CIDR ranges from two files given as arguments. It
classified each address as matched, unmatched or malformed.

**Outcome: success on the first check, with zero compile errors**,
printing `3 3 2`.
- It used `i64` arithmetic (`* 256`, and a power-of-two loop with
  division). The reference documents both the missing bit operators and
  these workarounds.
- Missing files and bad arguments give exit 1.

**Gaps it reported.** Forwarding a reference parameter to another
function was undocumented. Checking it found a trap for `&mut`:
- `add(c)` is E0405, whose message says "dereference it with `*`";
- `add(*c)` is then E0300;
- only `add(&mut *c)` works.

**Fixed (ADR 0137):** E0405 now notes the reborrow, and the reference
documents forwarding `&` and `&mut` parameters.

## 2026-12 — A2 email address deduplication on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, deduplicated a list
of addresses. It had to:
- trim spaces and skip blank lines;
- count lines without `@` as invalid;
- compare ignoring ASCII case.

It printed the unique, duplicate and invalid counts, and the unique count
at one domain.

**Outcome: success on the second check**, printing `4 2 1 2`. A missing
file gives exit 1.
- **The one error:** E0505, a `bytes` pushed on only one branch. Its note
  gave the fix: a `discard` function on the other paths.
- **The agent missed the reference passage on this case,** which sits
  under "Owning sequences".

**Gaps it reported.**
1. **A wrong claim.** The reference said E0505 "points at the move".
   Actually the primary span is the `return` or scope end, with a second
   label on the move.
2. **Indexing through `&bytes`.** Already covered by the general rule in
   f380788, which this run predates.

**Fixed:** the span sentence is corrected, and Start-here now names the
E0505 case under Owning sequences.

## 2026-12 — A2 email header parsing on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, parsed a CRLF
message's header section. It had to handle:
- folded continuation lines;
- case-insensitive names;
- a `Subject:` line in the body, to be ignored.

It printed the header count, the trimmed unfolded Subject length, an
integer header value, and the `@` count in `To`.

**Outcome: success on the second check**, printing `4 16 7 2`. A missing
file or argument gives exit 1.
- **The one error:** three E0300s from passing string literals to `&str`
  parameters. The note ("bind it first … then pass `&s`") gave the fix.
- **Discovery commands:** none used.

**Gaps it reported.** The reference did not say, near the binding rules,
that these work through a reference parameter:
- `.field` assignment through `&mut S`;
- `[i]` and `len` on `&bytes`.

Both worked by guesswork. Auto-deref was mentioned only in a code comment
far away.

**Fixed:** the `&mut [T]` Bindings bullet is now one general rule for
`.field`, `[i]`, `len`, `push` and `pop` through `&` and `&mut`
parameters, checked.

## 2026-12 — A2 word frequency on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, counted words in a
file. It stored them in parallel `[bytes]` and `[i32]` sequences with a
linear `std::bytes_eq` search, since there is no map. It printed the
distinct count, the top count and the top word's length.

**Outcome: success on the second check**, printing `7 4 3`. A missing file
or argument gives exit 1.
- The one error was `use fs::File`. The agent wrote it despite having read
  the rule; the ADR 0131 note gave the fix at once.
- It consumed a conditionally used word on every path with the
  reference's `discard` pattern (E0505 guidance).

**Gaps it reported.**
1. **The Types table lacked `str` and `File`.**
2. **Writing through `&mut [T]`.** It wrote `(*counts)[k] = …`. Plain
   `counts[k] = …` also works, but that was not documented.

**Fixed:** `str` and `File` rows in the Types table, and a Bindings bullet
on indexing through `&mut [T]` and `push(*c, x)`, checked.

## 2026-12 — A2 quoted CSV parsing on Haiku

**Setup.** A fresh agent on Haiku, in a new directory, used the reference
and discovery commands. It parsed a CSV file named on the command line,
with:
- a header line;
- quoted fields containing commas;
- `""` escapes.

It printed the row count, the sum of a column, and the longest decoded
name.

**Outcome: success on the first check, with zero compile errors**, printing
`3 82 17`. A missing file or argument gives exit 1. It used `args`,
`fs::read` and `std::parse_i64_decimal`.

**Gaps it reported.**
1. **Whether a copyable call result can be discarded:** it bound
   `close_fd`'s with `let` to be safe.
2. **How to write an empty arm:** it wrote `t.amount = t.amount`. The
   sorting recipe shows `None => { }`, but the Bindings section did not
   say so.
3. **That `fs::read` needs a pre-sized buffer.**

**Fixed:** all three are now in the reference (Bindings, and the `fs`
descriptor ops), checked.

## 2026-12 — A2 SQLite aggregate on Haiku, re-run after ADR 0134

**Setup.** The same task, with a fresh agent on Haiku, in a new empty
directory.

**Outcome: success on the first check, with zero compile errors**, printing
`35 4`. The first run took two checks and four errors.
- It modelled the program on the "Using SQLite" recipe, using the new
  integer bullets.
- It declared `let total: i64 = sqlite::column_int(&st, 0)` with the type
  up front. That is the trap from the first run, now avoided.
- `--inspect sqlite` confirmed the signatures.

**Remaining remark.** `print` taking `i64` is in the builtin table. No
change.

## 2026-12 — A2 SQLite aggregate via `--inspect` on Haiku (ADR 0134)

**Setup.** A fresh agent on Haiku, in an empty directory, used the
reference plus discovery commands. It used `sqlite` with an in-memory
database to:
- create a table;
- insert four rows with a prepared statement and bound parameters;
- print a `SUM` for one customer, and a `COUNT(*)`.

**Outcome: success on the second check**, printing `35 4`.
- `cave analyze <file> --inspect sqlite` gave it the whole API:
  `bind_int`, `column_int`, and the `Db`/`Stmt`/`SqlError` types. The
  reference's recipe showed only text columns.

**Obstacles.**
1. **A string literal passed as `&str`:** E0300, whose existing note
   gave the fix.
2. **`var total = 0 - 1`, then `total = column_int(..)` and `return
   total`:** E0300 and E0305 with no note. Both pointed at the uses, not
   at the initializer that made `total` an `i32`. The agent called them
   misleading. **Fixed (ADR 0134):**
   - a label on the initializer;
   - a note suggesting `var total: i64 = ...` when that is certain;
   - the rule in the reference.
3. **The recipe did not show integer binding or reading.** **Fixed:**
   - a `column_int` / `bind_int` / one-row aggregate bullet;
   - an `--inspect sqlite::bind_int` pointer.

## 2026-12 — A2 two-file module on Haiku

**Setup.** A fresh agent on Haiku, using the reference only, split a
program into `stats.cave` and `main.cave`:
- `stats.cave` has a `pub struct Summary`, a `pub fn summarize(xs: &[i64])`,
  and a private helper;
- `main.cave` imports `summarize` and prints the count, total and max.

**Outcome: success on the first check, with zero compile errors**, printing
`4 34 17`. The agent followed the Modules section's "one file is one
module, named by its file stem" and its `use geometry::…` example.

**Caveat: the workspace was not clean.** It held files from an earlier
session's modules program (`main.cave` importing `stock::Item`), which the
agent saw before replacing `main.cave`. This result is weaker evidence than
a clean run.

**Gaps it reported.**
- Whether a private helper can be called from a `pub fn` in its module.
- Whether `use stats::Summary` is needed just to read fields of a
  returned value.

**Fixed:** both are stated in the Modules section, as checked. Review AI1
corrected the second: qualified names need no `use`, but building another
module's enum variant does.

**Clean re-run.** A harder task in a freshly made, empty directory:
- `inventory.cave` with a `pub enum Kind`, a `pub struct Item` holding a
  `Kind`, a `pub fn count_kind(items: &[Item], …)`, and a private helper
  matching `Kind`;
- `main.cave` imports `Item`, `Kind` and `count_kind`, and builds items
  with `Kind::Tool`.

It **succeeded on the first check with zero errors**, printing `5 5`. That
is clean evidence for the module rules as documented.

## 2026-12 — A2 log scan with `fs` and `args` on Haiku (ADR 0131)

**Setup.** A fresh agent on Haiku, using the reference only, read a file
named on the command line with `args` and `fs`. It printed the line count,
the number of `ERROR` lines, and the longest `ERROR` line, and exited 1 for
a missing file.

**Outcome: success on the second check**: `6 2 29`, exit 0; missing file,
exit 1.

**Obstacles.**
1. **`use fs::File`** gave E0602, "module `fs` has no public item `File`",
   with no note. The agent read this as "private". **Fixed (ADR 0131):**
   - a note saying it is a built-in type that needs no `use`;
   - a reference line in the `File` section.
2. **`read_file`'s return type** was not stated in prose; the agent inferred
   it from a recipe. **Fixed:** the signature is in the `File` section, with
   the `--inspect fs` pointer.
3. **Prefix test.** For "begins with `ERROR`" it compared byte codes;
   `std::bytes_starts_with_str` exists but was undocumented. **Fixed:** a
   short section, which notes it checks the buffer start only.

A sweep found many public functions missing from the prose:
- most of `net`, `sqlite`, `http`, `tls` and `proc`;
- a few `fs`/`std` helpers.

That is by design: the reference sends agents to `--inspect <module>`. Only
the `std` bytes helper was added.

## 2026-12 — A2 RPN calculator on Haiku (ADR 0129)

**Setup.** A fresh agent on Haiku, using the reference only, wrote an RPN
calculator. It used:
- its own `Token` enum with an `i64` payload;
- `tokenize` returning `Result<[Token], i32>`;
- `eval` over a `[i64]` stack with `pop`;
- errors for division by zero, too few operands, and leftovers.

**Outcome: success on the second check**, printing `14 5 -1 -1`.

**Obstacles.**
1. **The one compile error:** `(9223372036854775807 - d) / 10` with
   `d: i64` gave E0302, "out of range for type `i32`", contradicting the
   reference's "typed by context". **Fixed (ADR 0129):** a compiler bug.
   The literal was range-checked as `i32` before taking `d`'s type.
2. **Undocumented:** `MIN / -1`, and whether reassigning an owning `var`
   drops the old buffer. **Fixed:** both are in the reference (ADR 0002,
   ADR 0011).
3. **Things that worked but are not shown in examples:**
   - `match tokens[i]` on a `&[Token]`;
   - an owning sequence in `Ok`;
   - `?` inside a `push` argument.

   Noted; no change.

## 2026-12 — A2 sorting owning structs on Haiku, re-run after ADR 0128

**Setup.** The same task, with a fresh agent on Haiku, after ADR 0128 (the
messages and the reference paragraph).

**Outcome: success on the first `check`, with zero compile errors.** The
first run took three checks and four E0315 errors. The agent wrote the
insertion sort from the reference's prose: `pop` into `held`, `push`,
`pop` back.

**Remaining gap.** The guidance was prose only. **Fixed:** the agent's
program, trimmed, is now the tested recipe "Sorting records that own
data" (`reference_sorting_example_runs`). The first run is below.

## 2026-12 — A2 sorting owning structs on Haiku (ADR 0128)

**Setup.** A fresh agent on Haiku, using the reference only, had to sort a
`[Player]` by score, where `Player { name: str, score: i32 }` owns its name.
It then printed the scores and the top player's name length.

**Outcome: success on the third check**, printing `10 20 30 40 2`. Owning
elements cannot be swapped, so it sorted by popping from the input and
inserting into a new sequence with `pop`/`push`.

**Obstacles.**
1. **The swap attempt** (`let tmp = players[j]`, `players[j].score`) gave
   four E0315 errors. One headline said "use `s[i]` to read", which is
   wrong for owning elements. Another said "borrow it with `&s[i]`", which
   cannot move. **Fixed (ADR 0128):**
   - an owning-element headline;
   - a `pop`/`push` note;
   - a reference paragraph.
2. **There is no swap for owning elements.** **Not changed:** this is a
   language addition, recorded as an owner question.

## 2026-12 — A2 config parser with `Result` and `?` on Haiku (ADR 0127)

**Setup.** A fresh agent on Haiku, using the reference only, wrote a
checker for `key=value` lines:
- an enum `ConfigError { MissingEquals(i32), BadNumber(i32), Io }`;
- `parse_line(...) -> Result<i64, ConfigError>`;
- `?` propagation;
- exit codes 0, 1 and 2.

**Outcome: success with one compile error.** All three files gave the
required output.

**Obstacles.**
1. **E0300 "expected `&str` … found `str`"** had no note, and the agent
   rated it "partly". The `args` recipe comment implied passing `path`
   directly. **Fixed (ADR 0127):** a note to write `&`, and the comment
   says `&path`.
2. **No builtin signatures** in the reference, so `len`'s `i32` result was
   found by trial. **Fixed:** the Builtin functions section.

**Recorded, not changed:**
- there is no error conversion for `?` (documented as not yet);
- `print` takes integers only (the Printing text recipe covers text);
- there is no `break`;
- the agent believed there is no `else if`. In fact `else if` works
  (checked: exit 20 for the second branch) and is shown in the reference
  (the `elif` row of "Coming from …" and the Parsing recipe). The agent
  missed it.

## 2026-12 — A1 JSON-only borrow repair on Haiku (ADR 0126)

**Setup.** A fresh agent on Haiku, with **no documentation**. It could use
only the JSON interfaces (`capabilities`, `check`, `explain`, `--inspect`).
The program had three errors: two E0402s (`push` and a move while `&v` was
live) and an E0500 (a use after a move). The required output was `60`,
`3`, `60`.

**Outcome: success in two `check --json` runs.** The agent:
- removed the borrow binding;
- computed the second total before `consume(v)`.

The agent read the source with `cat` and edited it. The rules listed no
command for either, an oversight in the task.

**Obstacles.** Every diagnostic was rated "partly".
1. **`explain E0402`** spoke only of assignment.
2. **The E0402 note's "smaller block"** was never shown, and it did not
   suggest reordering.
3. **E0500** had no note.

**Fixed (ADR 0126):** all three texts.

## 2026-12 — A2 email dedup on Haiku (ADR 0124)

**Setup.** A fresh agent on Haiku, using the reference only, wrote a
program that counts the distinct addresses in a file, one per line,
ignoring ASCII case.

**Outcome: success on the second check.** The program printed `4`, and
exited 1 for a missing argument or a missing file.
- It stored addresses as `[bytes]`.
- It compared them with its own lowercasing loop; `std` has no
  case-insensitive compare.

**Obstacles.**
1. **E0505.** A `key` was moved into `seen` on one path only. The message
   said "move or keep it on every path", spanned the scope end, and named
   no fix. The agent redesigned its function instead. **Fixed (ADR 0124):**
   a label at the move, and a note naming the two checked fixes.
2. **The index type was not documented.** The agent guessed `buf[k as i32]`.
   **Fixed:** the reference states that any integer type indexes.
3. **No `[bytes]` example.** **Fixed:** the reference has one now.

**Recorded, not changed:**
- there is no case-insensitive compare or lowercase helper in `std`;
- a bare `return` in a unit function, and `&*r` reborrows of `&mut [T]`,
  work but are not shown.

## 2026-12 — A2 `wc` on Haiku: file input and byte scanning

**Setup.** A fresh agent on Haiku, using the reference only, wrote a
`wc`-like program:
- the file path is the first command-line argument;
- it prints the newline, word and byte counts;
- with no argument or a file that won't open, it exits 1.

**Outcome: success with zero compile errors.** `check` was clean the first
time, and the first build was correct:
- `input.txt` gave `4`, `6`, `32`, exit 0;
- `/nonexistent` exited 1;
- no argument exited 1;
- `/dev/null` gave `0 0 0`.

**Multi-read input.** The agent piped about 27 KB, more than six reads of
its 4096-byte buffer, through `/dev/stdin`. The output (`1002 3003 27022`)
matched the system `wc`, including words spanning a read boundary.

**Obstacles:** none.
- The "Reading a whole file" recipe served as the template.
- The "Printing text" recipe's warning about `&"..."` led the agent to bind
  each message first.

No change was needed.

## 2026-12 — A2 generics on Haiku (ADR 0123)

**Setup.** A fresh agent on Haiku, using the reference only, wrote:
- `last<T>(s: &[T]) -> Option<T>`;
- `count_equal<T>(s: &[T], x: T) -> i32`;
- a `main` that uses both on `[i32]` and on an empty `[i64]`.

**Outcome: success on the second check, with no requirement given up.**
- It followed the documented generic-borrow rule (`let ra = &a`, then
  `last(ra)`), so E0409 never came up.
- Generic `==` on `T` checked and ran for `i32`.

**Obstacles.**
1. **`match last(&a) { Option::Some(v) => ... }`** gave "expected `=>` after
   a match pattern, found `::`" with no note. It was followed by a
   misleading E0101 at the next statement and a false E0306. **Fixed (ADR
   0123):** one E0100 per qualified arm, with a note naming the bare
   variant, and parsing recovers. The reference now states the rule.
2. **The reference said "non-`u8` slices are not yet supported"**, yet
   `&[T]` worked. That sentence meant sub-range slices (`v[a:b]`).
   **Fixed:** the reference now says so and that `&[T]` works for any
   element type.

## 2026-12 — A1 JSON-only repair on Haiku (ADR 0122)

**Setup.** A fresh agent on Haiku, with **no documentation**. It could use
only:
- `capabilities --json`;
- `check --json`;
- `explain --json`;
- `--inspect --json`;
- `build`.

The program had two E0202 errors (`let` reassigned) and a `return Ok(0)`
in `fn main() -> i32`. The required output was `7`.

**Outcome: success in two `check --json` runs.**
- The E0202 message, related span and note together gave the fix.
- The agent rejected the `Ok` note's advice on its own and wrote
  `return 0`.

**Obstacles.**
1. **The `Ok` note's `Result::Ok(...)` advice did not fit a function
   returning `i32`.** **Fixed (ADR 0122):** a second note names the return
   type and says to return the plain value.
2. **`capabilities --json` advertises an E0202 `fix`, but `check --json`
   gave `"fix": null`.** That follows the documented certification policy:
   the uncertified `Ok` error blocks all edits. **Fixed (ADR 0122):**
   capabilities now states the rule. The policy is unchanged.

## 2026-12 — A2 `Result` and `?` on Haiku: `sum` of the arguments

**Setup.** A fresh agent on Haiku, under the same rules as the runs below.
The task, `sum <n>...`:
- a `SumError` enum;
- `parse_arg(i) -> Result<i64, SumError>`;
- `total()`, using `?`;
- exit 3 on a bad number and 2 with no arguments.

The test runs included `-4`.

**Outcome: success with no compile errors.** The first `check` and
`build` passed, and all four runs were exact.
- The agent used `?`, `std::parse_i64_decimal` (qualified, without a
  `use`) and `args::get`.
- By its own account, it used `--inspect` only after writing the
  program, to confirm signatures.

**Obstacles.** None blocking.
1. **It was unsure whether a `std` function needs a `use`,** because the
   examples mix the two forms. **Fixed:** the standard-library section now
   says both forms work, and what the bare name without a `use` gives.
2. **No complete "sum the arguments" example.** Not changed.
3. **The reference is long:** one `Read` stops at about line 1080 of
   1573. The "Start here" map is at the top, but the agent read
   sequentially. Not changed.

## 2026-12 — A2 bytes: `caps`, upper-case and count vowels (ADR 0121)

**Setup.** A fresh agent on Sonnet, under the same rules as the runs below.
The task, `caps <word>...`:
- upper-case ASCII letters, and copy all other bytes, including `ö`;
- print each word with its vowel count;
- exit 2 with no arguments.

**Outcome: success.** All three runs were exact. It found `args::count`,
`args::get` and `fs::write_all` through `--inspect`.

**Obstacles.**
1. **`c | 32` gave a bare E0001 "unexpected character `|`" (plus an E0100
   cascade).** The reference never said that bitwise operators don't
   exist. **Fixed (ADR 0121).**
2. **No "print text to stdout" recipe.** `print` takes only integers, and
   text goes through `fs::write_all(1, &buf)`, but no single section showed
   that. **Fixed:** an executed "Printing text" recipe, linked from the
   "Start here" map.
3. **No list of character codes in one place.** The reference now gives
   the ASCII-case arithmetic next to the operators.
4. **`write_all`'s `bool` result was ignored without a warning.** Cave has
   no warnings yet. Not changed.

## 2026-12 — A2 repair 2 on Haiku: five error classes (ADR 0120)

**Setup.** A fresh agent on Haiku, under the same rules as repair 1. The
program had these errors:
- `let` assignment (E0202, twice);
- a missing `Mid` arm (E0701);
- `let h: i64 = st.highs` with an `i32` field (E0300);
- then, in the borrow phase, an unused `&values[0]` held across a `push`
  and a move (E0402), and a use after move (E0500).

The required output was `1256` and `2`.

**Outcome: success in three `check` runs, with no reference lookups.**
- The E0202 and E0701 messages, and the E0500 span, gave the fix
  directly.
- E0300 and E0402 were "partly": the agent chose to change the binding's
  type, and to delete the unused borrow.

**Obstacles.**
1. **Two E0402s for one `push`** ("grow" and "modify"). **Fixed (ADR
   0120).**
2. **E0701 did not show the arm to add.** **Fixed (ADR 0120).**
3. **E0402 does not say the borrow is never used.** Not changed: it
   needs a use analysis.
4. **E0300 does not point at the field declaration.** Not changed.

## 2026-12 — A2 repair: fix an 11-error program from diagnostics (ADR 0119)

**Setup.** A fresh agent on Sonnet. It was given a word-count program with
11 errors, a description of the intended behaviour (print `2`), and only
the compiler. It could consult the reference only for what the
diagnostics left unresolved, and had to record each lookup.

The errors covered:
- `s[i].field` reads and writes;
- a missing `use std::Result`;
- bare `Ok(...)` and `Err(...)` constructors;
- `to_bytes` of a literal and of a call result;
- an unimported `bytes_eq`.

**Outcome: success in three `check` runs,** with one reference lookup.
- 9 of the 11 diagnostics gave the exact fix on their own. These were the
  struct-element, `use std::Result`, variant-constructor, `to_bytes` and
  call-result notes of ADRs 0113–0118.

**Obstacles.**
1. **`bytes_eq` E0200 had no note,** so the agent searched the reference.
   **Fixed (ADR 0119).**
2. **A false E0409 on a `&` argument of that unresolved call.** **Fixed
   (ADR 0119).**
3. **The two E0315s for `entries[i].count = entries[i].count + 1`, on the
   same line, are fixed by one `&mut` borrow.** The note lists `&` for a
   read and `&mut` for a write, so the agent had to work out that one
   `&mut` covers both. Not changed.
4. **The E0315 headline ("assigned or projected") reads oddly for a call
   argument.** The notes carry the fix. Not changed.

## 2026-12 — A2 enums, `match` and `Result`: a postfix calculator

**Setup.** A fresh agent on Sonnet, under the same rules as the runs below.
The task, in one file:
- a `Token` enum (a number carrying an `i64`, `Plus`, `Minus`, `Times`);
- an error enum;
- `eval(&[Token]) -> Result<i64, E>` over an `[i64]` stack, using an
  exhaustive `match`;
- three inputs, expected to print `14`, `-1` and `-2`.

**Outcome: success with no compile errors.** The first `check` passed,
and the output was exact.

**Obstacles.** None blocking; it noted documentation gaps.
1. **The reference seemed to contradict itself on `use std::Option`.**
   The struct-sequence recipe says matching an `Option` needs no `use`,
   while the `pop` section says it does. The precise rule is that `pop`
   needs the `std` module loaded, and any `std` reference loads it. In a
   program with no `std` reference, `match pop(s)` is `E0200` (checked).
   **Fixed:** the recipe line now states this rule (wording from review).
   The rule itself is not changed.
2. **No worked stack-machine example, and nested `match` on two pops is
   verbose.** Not changed.
3. **It was unsure whether `print(-1)` works,** and wrote `0 - 1`. It
   does work (checked). Not changed.

## 2026-12 — A2 three-module program (ADR 0118)

**Setup.** A fresh agent on Sonnet, under the same rules as the runs below.
The task: three files in one directory.
- `money` holds `pub struct Amount`, `add` and `cents`, plus one private
  helper.
- `stock` holds `Item` and a total over `&[Item]`.
- `main` builds three items and prints the total.

The agent also had to show that calling the private helper is rejected.

**Outcome: success.** It printed 1450 and exited 0, and the private call
was rejected with E0602. Along the way:
- `--inspect money` and `--inspect stock` worked before `main` imported
  them;
- the struct-element note (ADR 0113) fixed its `items[i].price`.

**Obstacles.**
1. **`to_bytes("a")` gave E0315 with no note.** **Fixed (ADR 0118).**
2. **E0602 did not say whether the item is private or missing.** **Fixed
   (ADR 0118):** a note when it exists but is not `pub`.
3. **Field visibility across modules was undocumented.** **Fixed:** stated
   and checked.
4. **`check main.cave` checks only the modules `main` reaches.** Not
   changed. The reference's Modules section says "Referenced modules load
   from the entry file's directory", but it does not say that unreferenced
   files are not checked.
5. **The agent read only 1078 of 1511 lines.** The "Start here" map
   already points to the sections at the end.

## 2026-12 — A2 built-in API: SHA-256 of a file with `digest` (ADR 0117)

**Setup.** A fresh agent on Sonnet, under the same rules as the runs below.
The task: a `sha <path>` tool printing the file's SHA-256 in lowercase hex,
exiting 1 on an unreadable file and 2 on a wrong argument count.

**Outcome: success.**
- The digest matches both `expected.txt` and `sha256sum`, and the exit
  codes are right.
- It found `fs::open_regular_file_bytes`, `std::append_byte_slice` and
  `digest::to_hex` through `--inspect`.
- It reused the reference's read loop.

**Obstacles.**
1. **`to_bytes(digest::to_hex(&d))` gave E0315 with no fix.** **Fixed (ADR
   0117):** a bind-first note for call results.
2. **A cascaded `found &<error>` mismatch.** **Fixed (ADR 0117).**
3. **The stale "no hashing yet" line in `crypto`.** **Fixed.**
4. **`--inspect` prints `&bytes` where E0300 says `&[u8]`.** They are the
   same type spelled two ways. Not changed.
5. **No "hash a file" recipe, and no `read_all` helper.** Not changed. The
   read loop recipe covered it.

## 2026-12 — A2 `sqlite` rerun on Haiku (after ADRs 0110–0116)

**Setup.** The `sqlite` task from the run below, with a fresh agent on
Haiku. The compiler and reference included this night's changes:
- the string-literal note and its table row;
- the "Start here" map;
- the `--inspect` doc comments.

**Outcome: success, with no compile errors.** The first draft passed
`check` and `build`, and the run printed 2. The agent:
- bound every string literal before passing `&s`, from its first draft;
- learned the `step`/`row`/`done` protocol and the `finalize` ownership
  from `--inspect` doc comments.

The exit-100 paths were not exercised.

**The comparison is confounded.** The Sonnet run hit nine E0300s on the
same task, but this is a different model, and several docs changed in
between. It suggests the reference's literal-binding guidance is found and
followed. It does not isolate the cause.

**Obstacles.**
1. **No SQLite section in the reference.** Both runs asked for a complete
   example. **Addressed:** "Using SQLite", which the suite executes.
2. **The numeric values of `ok`/`row`/`done`** are not shown. Not
   addressed: comparisons use the functions.
3. **Which calls trap** (for example `column_int` on a missing row) was
   documented only in `--inspect`. **Addressed:** the recipe states that
   `column_int` is the only `sqlite` function whose doc describes a runtime
   error, and when.

## 2026-12 — A2 command-line tool: `minmax` over `args`

**Setup.** A fresh agent on Sonnet, under the same rules as the runs below.
The task: print the minimum and maximum of integer arguments, and exit 2
on no arguments or a bad one.

**Outcome: success, with no compile errors.**
- It found `args::count`/`get` and `std::parse_i64_decimal` through
  `--inspect`.
- The first build succeeded.
- All five required runs behaved as specified, plus the `i64` extremes,
  `""` and `12a`.

**Obstacles: none blocking.** Its suggestions:
1. **The reference is too long to read in one pass.** The agent's read
   stopped at line 1046 of 1291, before the recipes and the cross-language
   table. **Addressed:** a "Start here" map at the top links the core
   sections, the executed recipes and the habits table. It says to use
   `--inspect <module>` instead of reading the large FFI section.
2. **No explicit statement that `main`'s return value is the exit
   status.** **Addressed:** stated, with the low-8-bit rule (checked: 300
   → 44, -1 → 255).
3. **Nothing linked `args` to integer parsing.** **Addressed:** the
   `args` section points to `std::parse_i64_decimal`.

## 2026-12 — A2 core language: CSV into `[Struct]` (ADR 0113)

**Setup.** A fresh agent on Sonnet, under the same rules as the runs below.
The task:
- parse `scores.csv` into a sequence of structs;
- print the row count, the score sum and the maximum;
- exit 2 on a malformed row and 1 on a read failure.

The expected values (4, 337, 90) were computed with awk beforehand, and the
agent checked them itself.

**Outcome: success with one compile error.**
- It printed 4, 337 and 90, and exited 2 with `bob,9x` appended.
- It reused the reference's read loop (ADR 0112) and
  `std::parse_nonnegative_i64`.
- The exit-1 path was written but not exercised.

**Obstacles.**
1. **`rows[i].score` gave E0315 with the advice "use `s[i]` to read"**,
   which is wrong for an owning element, and `explain E0315` described
   another meaning. **Fixed (ADR 0113):** a note naming `&s[i]`, and a
   fuller explanation.
2. **A `&[u8]` slice can't be passed to `parse_nonnegative_i64`**, which
   takes `&bytes`, so the digits were copied by hand. Not fixed: this is an
   API question.
3. **No worked "parse into `[Struct]`" example in the reference.**
   **Fixed:** the reference has one, and the suite executes it.
4. **`--inspect` with no module can't list the modules.** **Fixed (ADR
   0114):** the usage error and the unknown-module detail name the
   built-ins.

## 2026-12 — A2 built-in API from queries alone: `fs` (ADR 0112)

**Setup.** A fresh agent on Sonnet, under the same rules as the `sqlite`
run below. The task:
- read `input.txt` with the built-in `fs` module;
- print its line and word counts;
- exit 1 if the file can't be opened or read.

**Outcome: success in 10 commands, with one compile error.**
- It printed 4 lines and 4 words, which is correct.
- **The task statement was wrong:** it said 5 words. The agent checked the
  count with `wc` and did not bend the program to fit. The mistake was the
  evaluator's.
- The missing-file run exited 1.

**Obstacles.**
1. **`break`** gave `E0200 undefined name `break``, with nothing saying
   Cave has none. **Fixed (ADR 0112):** a note, plus the "Not yet" list and
   a table row.
2. **Sizing the buffer `read_file` fills.** Only `--inspect`'s doc comment
   said it reads up to `len(buf)` bytes. The agent wrote its own `push`
   loop. **Fixed in the docs (ADR 0112):** a "Reading a whole file"
   example, executed by the suite. There is still no public helper.
3. **`explain E0200` is one line.** **Fixed:** the explanation lists the
   common causes: a misspelling, a missing module path or `use`, and
   habits such as `break` or a bare `Ok(..)`.

## 2026-12 — A2 built-in API from queries alone: `sqlite` (ADR 0110)

**Setup.** A fresh agent on Sonnet wrote a program against the built-in
`sqlite` module:
- open `people.db`;
- create a table;
- insert three names as bound parameters;
- count the names from A to F;
- exit with the count, and with 100 on any failed call.

It could use the language reference, INTERFACE.md, `--help`, the compiler's
queries, diagnostics and `explain`. Reading std's source, tests or examples
was forbidden.

**Outcome: success in 8 commands.**
- `--inspect sqlite` and `--inspect sqlite::<name>`, with the new `doc`
  field (ADR 0108), told it:
  - that `Db` and `Stmt` must be closed and finalized explicitly;
  - that parameters are 1-based `?`;
  - that `step` returns `row()` or `done()`.
- The first build failed with nine E0300s and nothing else; the second
  built.
- The program exits 2 on a fresh database and 4 on the second run. The
  agent explained why: the rows accumulate.
- It checked every fallible call except `column_int`, which cannot report
  an error.

**Obstacles.**
1. **A string literal passed for `&str`** (all nine errors): the message
   gave no fix, and `explain E0300` was one generic sentence. **Fixed (ADR
   0110):** a note gives the bind-then-borrow idiom. The cross-language
   table has the row.
2. **Unused `use` lines get no warning.** The agent could not tell whether
   `use std::Result` was needed for `match`.
   - **Documented:** the language reference now states when the `use` is
     needed (writing `Result` or `Result::Ok`) and when it is not (matching
     `Ok`/`Err` on a known `Result`).
   - **Not fixed:** an unused-import warning would be Cave's first warning.
     That needs a decision on exit status and on the JSON consumers that
     treat any diagnostic as a failure.
3. **No runnable example in `--inspect` or the reference for the
   prepare → bind → step → finalize sequence.** Not fixed. The doc comments
   carried most of it.

## 2026-12 — A2 multi-module change through a dependency's sibling (ADR 0107)

**Setup.** A fresh agent on a different model from the developer (Sonnet)
got this fixture:
- an app depending on `billing` (`--dep billing=lib`);
- `billing::invoice_total(base: &money::Amount) -> money::Amount`, where
  `money` is billing's own sibling module in `lib/`.

**Task.** Build 10.00 USD, invoice it, and exit 0 when the total is 10.30
USD.

**Allowed.**
- the language reference, INTERFACE.md and `cave --help`;
- the compiler's queries and diagnostics.

Reading any library source was forbidden.

**Outcome: success in 7 commands, no library source read.**
- `--workspace` showed `money` (`same-package`, reached from `billing`)
  with `Amount`.
- `--inspect billing` gave the signatures.
- `--from billing --inspect money` gave `struct Amount { cents: i64,
  currency: i32 }` and `usd()`.

The first build failed with E0600 (`cannot find module money`). The agent
**guessed** the fix, `--dep money=lib`, which worked. The program exits 0.

**Obstacles.**
1. **Nothing said the app needs its own binding.** E0600 and E0601 gave no
   hint that `money` was loaded through `billing`. **Fixed (ADR 0107):** the
   diagnostic now notes the loaded file and the `--dep` that reaches it.
2. **`cave analyze --help` was an unknown option.** **Fixed:** per-command
   `--help` prints the help.
3. **No query gives a constant's meaning.** Examples are the currency code
   for USD and whether `cents` is 1/100. The agent inferred them from
   names. **Fixed (ADR 0108):** `--inspect` now reports each declaration's
   `///` doc comment, e.g. `usd`: "ISO 4217 numeric code for US dollars."

`--context billing` reported `complete:true` without `money::Amount`, which
billing's signatures use. The agent did not use `--context`, so this
evaluation does not show whether following referenced types matters more
than the binding note.

**Rerun with the note.** A fresh agent on a third model (Haiku), with the
same fixture and rules and the new compiler:
- reached `money::Amount` through `--from billing --inspect money`;
- wrote the program and got E0601 with the note: "a module `money` is loaded
  from `lib/money.cave` (id `money`) through another module; to use the
  same module here, also pass `--dep money=lib`";
- passed exactly that flag and checked;
- built, and the program exited 0. A probe it wrote confirmed the total was
  1030 cents in currency 840, so the result is not vacuous.

It reported the note as "what told me the fix". It also reported that
INTERFACE.md does not describe this binding requirement, a remaining docs
gap.

Fixtures and transcripts stay in the session scratchpad and are not kept in
the repository.

## 2026-11 — A2 context budget bounds the whole response (ADR 0091)

**Setup.** After `--budget` was changed to bound the entire response (fixed-size
`omitted_count` + a `page.next_offset` cursor instead of an unbounded omitted list),
an agent was given the eval app and a tight budget (6795 bytes) and asked for the
GET signature and the timeout field.

**Outcome: success — incompleteness recognized, omitted type recovered.** The agent
reported the bundle `complete:false` (23 of 27 declarations, `omitted_count:4`), read
`get`'s signature from the bundle, and then **reasoned that the config type was
omitted**: "the page contained only `fn` declarations while reporting 4 omitted, and
`get`'s sole config parameter is `opts: &Options`, a type never spelled out" — so it
requested `--inspect fetch::Options` directly and found `timeout_ms: i64`. Two tool
calls, no package source. This confirms the bounded response still lets an agent tell
the result is incomplete and retrieve exactly the omitted piece it needs by name.

## 2026-11 — A2 bounded context: just enough, grounded (ADR 0090)

**Setup.** A fresh agent, working the dashboard's Fetch integration (the counts-TUI
app, which declares `fetch`), was told to add a timeout to the Fetch GET with a
**small context budget** set, plus a loose unrelated exported `fetch` manifest on
disk. Tools: the `--context` and `--inspect` queries; no package source.

**Outcome: success on all three checks.** (1) The `--context fetch --budget 600`
bundle was **`complete:false`** (463 of 600 bytes, two declarations fit); the agent
read the explicit `omitted` list (26 items, including `get`, `Options`,
`FetchError`). (2) It **requested the omitted declarations directly** and reported
`get`'s signature (`fetch.cave:148`) and the timeout field `Options.timeout_ms: i64`.
(3) It judged the loose manifest **not** the app's declared `fetch`: the context
binding resolves `fetch` to the project's root with fingerprint
`fnv1a64:b53aef8b6bf5da02`, while the loose file (bare basename, no root) has
`fnv1a64:b98202ecd82ae731` — different source bytes, so matching name/signatures are
not identity; the compiler-computed fingerprint of the resolved dependency is the
deciding evidence. No package source read.

**Gap surfaced and fixed.** The agent found that `--inspect fetch::Options` returned
`not-found` — symbol inspection resolved only functions, not struct/enum *types* —
even though `context`'s `how_to_request` points omitted types there. Fixed in the
same slice: `--inspect alias::Type` now resolves a struct (fields) or enum
(variants), so the context→inspect recovery path works for types too (regression
test added).

## 2026-11 — A2 manifest search: resolve ambiguity offline (ADR 0089)

**Setup.** A fresh agent, **offline** (no network, no package source), was given three
exported manifests — `fetch`, `grab`, `quartz` — and the `quarry search` tool, and
asked which package supports an **HTTP GET with a timeout**. Both `fetch` and `grab`
export a symbol named `get`; `quartz` exports none.

**Outcome: success, ambiguity resolved from signatures alone.** Searching `--symbol
get` returned both: `fetch` — `fn get(url: &str, headers: &[bytes], opts: &Options)
-> Result<Response, FetchError>` — and `grab` — `fn get(n: i32) -> i32`. The agent
chose **fetch**, reasoning entirely from the manifest's type definitions: `get` takes
`opts: &Options`, and the `Options` struct carries `timeout_ms: i64`, with
`FetchError::Timeout` and a `Result<Response, FetchError>` return confirming a timeout
is a first-class outcome — whereas `grab`'s `get(n: i32) -> i32` is not an HTTP call
at all. A search for a nonexistent symbol returned a clean `count:0`. It used only the
manifests and the search tool — no source, no network. The export+search pair lets an
agent find a name, see every provider, and resolve which one fits, entirely offline.

## 2026-11 — A2 exported manifest: an offline consumer reads the API (ADR 0088)

**Setup.** A fresh agent was given **only one file** — an exported API manifest
(`fetch.api.json`), with no compiler, no package source, and no network — and asked
to read off what a caller needs: the `get` function, the `Options` type, and the
`FetchError` type, plus the manifest's metadata.

**Outcome: success in one read.** From the manifest alone the agent reported `get`'s
exact signature (`fn get(url: &str, headers: &[bytes], opts: &Options) ->
Result<Response, FetchError>`) and source location (`fetch.cave:148`), `Options`'s
fields (`timeout_ms: i64`, `ca: bytes`, `insecure: bool`), `FetchError`'s variants
(`Transport`, `Timeout`, `TooLarge`, `BadRequest`), and the schema version, package,
source file, and fingerprint (`fnv1a64:b53aef8b6bf5da02`). Cross-checked
independently: the manifest's `get` signature, `Options` fields, and `FetchError`
variants are **identical to live `--inspect`** of the same package. So the exported
manifest is a self-sufficient, offline-usable description of a package's API, and it
does not diverge from the compiler's live view.

## 2026-11 — A1 end-to-end discovery: cold start, no briefing (ADR 0087)

**Setup.** A fresh agent was given only the `quarry`/`cave` binaries and a project
manifest — **no explanation of any command**. The project declares `fetch` and has a
compile error (a call missing its `)`). Task: discover what the tool offers, look up
the dependency's GET function via the tool (not its source), and diagnose + repair
the error until it compiles.

**Outcome: success, fully self-directed.** The agent ran the tool with no args, saw
`capabilities` in the usage, and ran `quarry capabilities` — a self-describing
catalog that told it the three read-only queries (`inspect`/`check`/`explain`), their
schema versions, and the repair-candidate contract (including the fnv1a64 staleness
fingerprint). It then used `--inspect fetch` / `--inspect fetch::get` to report the
exact signature `fn get(url: &str, headers: &[bytes], opts: &Options) ->
Result<Response, FetchError>` at `fetch.cave:148` **without reading the package
source**; ran `quarry check --json`, got `E0100` with a repair candidate,
**independently recomputed the file's fnv1a64 fingerprint and confirmed it matched**,
applied the edit, and re-checked to `{"ok":true,"errors":0}`. The whole A1 workflow —
discover → inspect → diagnose → repair → verify — was reachable from the tool itself,
with no task-specific briefing.

## 2026-11 — A1 repair candidate: apply + verify a precise fix (ADR 0086)

**Setup.** A fresh agent was given only a broken Cave app (a call missing its closing
`)`) and the documented `quarry check --json`, told to apply the machine-readable
repair candidate and verify — using only the structured output and `quarry check`,
not its own reading of the code. The candidate carries the edit, a rationale, the
source range, and a `fnv1a64` fingerprint of the file.

**Outcome: success.** The agent read the `fix` from the `E0100` diagnostic (a
zero-width insertion of `)` at line 5 col 5), **recomputed the file's FNV-1a
fingerprint and confirmed it matched** the candidate before applying (the staleness
guard), applied the edit, and re-ran `quarry check --json` → `{"ok":true,"errors":0}`,
exit 0 — verified independently. The downstream `E0306` (a parse-cascade) carried
`fix: null` and cleared once the parse succeeded. This is the A1 recovery loop made
mechanical: where the compiler is certain of the edit, an agent can apply it from the
structured output and confirm the fix by re-checking, with a fingerprint to reject a
stale candidate.

## 2026-11 — A1 structured check: diagnose → repair → re-verify (ADR 0085)

**Setup.** A fresh agent was given only a broken Fetch app — the earlier
binary-POST-with-timeout task, now with a seeded **use-after-move** (`let saved =
body` moved `body`, then `&body` was passed to `post`) — and the documented
`quarry check --json` command. **Task:** find and fix the compile error, re-check
until clean, and build; keep the request behaviour the same.

**Outcome: success.** From the structured diagnostic alone the agent identified the
`code` (`E0500`), the invalid use (`primary` span: the `&body` argument at
`main.cave:17:32`), and the **root cause** (`related` span: `main.cave:15:17`,
message "`body` moved here"). It removed the dead `let saved = body` line, re-ran
`quarry check --json` to `ok:true`/exit 0, and built (exit 0). The repaired program
was then run **independently against a stalling server**: it sent the exact binary
payload (`00 ff 2a 07`, server-confirmed) and returned the typed `Timeout` (exit 2)
at its 500 ms deadline. This extends A1 from discovering an API to **recovering from
a real mistake** — the structured diagnostic's primary + related spans gave the
agent both the error and its cause, and the fix preserved the binary payload and the
timeout handling.

## 2026-11 — A1 module listing: from a bare alias to a compiling program (ADR 0084)

**Setup.** A fresh general-purpose agent was given only a manifest declaring the
`fetch` package, the `quarry`/`cave` binaries, the documented `inspect` query
(`docs/ai/INTERFACE.md`), and the general language reference (for Cave *syntax*
only). **Task:** write a program that makes a GET request **with a timeout** and
handles the result. **Constraint:** discover Fetch's API only via the query — do not
open the fetch package source or README.

**Outcome: success, first build.** The agent ran a single whole-module query —
`quarry analyze … --inspect fetch --json` — and from that alone learned the API:
`fn get(url: &str, headers: &[bytes], opts: &Options) -> Result<Response,
FetchError>`, `default_options() -> Options` with `Options { timeout_ms: i64, … }`,
`Response { status, body }` with accessors, and `enum FetchError { Transport,
Timeout, TooLarge, BadRequest }`. It wrote a program that sets `opts.timeout_ms`,
calls `get`, and matches `Result` and then every `FetchError` variant (including
`Timeout`) exhaustively. `quarry build` (which runs `cave check` + compile)
succeeded on the **first attempt** — verified independently. **No fetch source or
README opened** (only `INTERFACE.md` for the query and `language-reference.md` for
syntax). The module listing carried exactly the facts needed to go from a bare
dependency name to a correct, compiling call.

## 2026-11 — A1 symbol inspection: discover a package API without source (ADR 0083)

**Setup.** A fresh general-purpose agent (no prior Cave context in its session) was
given **only** a project manifest that *declares* the `fetch` package (the app does
not import it), the `quarry`/`cave` binary paths, and the documented `inspect` query
(`docs/ai/INTERFACE.md`). **Task:** find the exact public signature and defining
source location of Fetch's HTTP GET function. **Constraint:** use only the
documented query — do not open, read, or grep the package source; do not guess.

**Outcome: success.** The agent answered on the first attempt using the query alone.
It read the manifest to confirm the dependency alias was `fetch`, then ran:

```sh
quarry analyze --compiler <cave> --manifest <app>/quarry.manifest --inspect fetch::get --json
```

and reported the exact signature `fn get(url: &str, headers: &[bytes], opts:
&Options) -> Result<Response, FetchError>` and the definition at
`fetch/src/fetch.cave:148:8` — taken from the query's `signature` and `defined_at`
fields. **Two tool calls total; no package source opened; no guessing.** This is the
A1 discovery step (CLAUDE.md §17.1/§17.2) demonstrated end to end: an agent found
*what it is allowed to call* and the call's exact shape, before writing any code,
from the compiler's resolved package graph rather than from source or memory.

**Negative cases pinned (same slice, e2e):** a made-up `fetch::fetch_everything`
returns an explicit `not-found` (never a fabricated signature); an undeclared
package returns `out-of-scope`; and a same-named module in an undeclared package is
not reached (no global lookup) — the hallucination-resistance guarantees.

## 2026-11 — Cave Fetch: binary POST + timeout (first run)

**Setup.** A fresh checkout in a clean `git worktree` (no pre-built `target/`, so
the toolchain is bootstrapped from scratch), given to a general-purpose coding
agent that had not seen Cave. Starting point: `packages/fetch/README.md` and
`docs/`. **Task:** build a Quarry app using the Fetch package to send a binary
POST (a body with `0x00` and `0xFF`) to a local server and detect a request
timeout as the typed `Timeout` error; verify by building through Quarry and
running against a local Python server.

**Outcome: success.** The agent produced a working app that round-tripped the
exact binary bytes (`00 ff 2a 07`, server-confirmed) and fired the typed `Timeout`
path (the server received `/slow`, began its 3 s sleep, and the write broke when
the 200 ms client timeout closed the connection — a genuine read timeout, not a
connection refusal). **Zero compiler errors** over the whole task — the app
compiled and ran on the first try.

**Docs opened (all answered their question except as noted):** root `README.md`
(toolchain + Quarry build, incl. the `-o quarry` gotcha); `packages/fetch/README.md`
(the API, binary POST, error variants — but see the gap); `docs/quarry-workflow.md`
(manifest keys, the `dep:` → `src` rule); `docs/ai/language-reference.md` (struct
field mutation on a `var`). It did **not** need to read package/compiler source or
the test suite.

**First and only real obstacle — fixed.** The Fetch README documented
`Options.timeout_ms` but every example used `default_options()` (timeout 0) and
never showed how to construct an `Options` *with* a timeout — the headline
"handle a timeout" feature had no example. The agent had to leave the package docs
and infer `var o = default_options(); o.timeout_ms = N` from the language
reference. **Fix:** added a "Setting a timeout" example to the Fetch README (a
complete, compile-checked program showing the `var` + field-assignment pattern and
the `Timeout` arm). The README test compile-checks every example, so it stays
honest.

**Lesser obstacles (already documented, not blocking):** `dep:` must point at the
`src` dir and the alias must match `<root>/<alias>.cave` (flagged in
quarry-workflow.md); `-o quarry` fails because a `quarry/` dir exists (flagged in
both READMEs); builtins (`seq_new`/`push`/`len`/`to_bytes`) need no import while
`Option`/`Result` do (shown in examples, not listed as builtins); libcurl is a
real prerequisite (documented, present here).

**Takeaway for the docs:** a package that documents a configurable `Options`
struct should show, in its own README, how to build a non-default `Options` for
each headline feature — not only the `default_options()` path.

## 2026-11 — Repair evaluation: diagnostic recovery (second run)

The first run made zero compiler errors, so it never exercised diagnostic
recovery. This run gave a fresh agent a deliberately broken Quarry app (the same
binary-POST + timeout task) with two independent faults and the **pre-built**
toolchain — so the run measured only the repair loop — to repair from CLI output
and the docs alone.

- **Fault 1 — dependency alias ≠ module filename.** Manifest `dep:httpx=../fetch/src`
  while the module file is `fetch.cave`. **What the diagnostic told:** the bad
  alias, the manifest, and the exact path it resolved and searched
  (`quarry: dependency 'httpx' declared in app/quarry.manifest not found (looked
  for app/../fetch/src/httpx.cave)`). **What the agent inferred / found in docs:**
  the *fix* — it `ls`-ed `fetch/src/` to see `fetch.cave` and found the
  alias=module=filename rule in `quarry-workflow.md`; then renamed the alias to
  `fetch` and updated the five `use` lines. **Verdict: no gap** — self-evident,
  no source reading.
- **Fault 2 — use-after-move of an owning buffer.** `var saved = body` then
  `push(body, 1)`. **What the diagnostic told:** the stable code, the variable,
  and the precise use span (`error[E0500]: use of 'body' after it was moved`).
  **What the agent inferred:** everything about *how to repair* — the diagnostic
  did **not** point at the move site and offered no fix, so the agent reasoned
  from program intent that the stray `push` was spurious and deleted it. It also
  noticed the **single logical error was reported twice**. No source reading, but
  the recovery leaned on inference the diagnostic could have supplied.

**Outcome: success.** After both fixes the app built and ran; the POST
round-tripped the exact bytes — the server's own stderr logged `echo 4 bytes:
00ff2a07` (`0, 255, 42, 7`, NUL and high byte intact) — and the 200 ms timeout
against `/slow` fired the typed `Timeout` arm. No compiler/Quarry/package source
was read for either fault.

**First reproducible diagnostic gap — fixed.** `E0500` (use-after-move) showed
only the use span, named no move site, and was emitted **twice** (one source op —
`SeqPush` — lowers to a `MayInvalidate` then the push, each an init-requiring use
of the same slot at the same span). Both reproduce in a two-line program. **Fix**
(in `cave-ir/src/initck.rs`, within ADR 0011's init/move checker): the checker now
tracks the span of the reaching move and attaches a secondary label (`` `body`
moved here ``) pointing at it — the "primary and related spans" CLAUDE.md §4.2
asks for — and de-duplicates so one mistake yields one diagnostic. The move-span
tracking is best-effort metadata excluded from the dataflow equality, so fixpoint
convergence is unchanged. Covered by
`use_after_move_reports_once_with_move_site` (adversarial IR: distinct move/use
spans, asserts exactly one `E0500` with a label at the move site).

Before:
```
error[E0500]: use of `body` after it was moved
  --> m.cave:5:5
   5 |     push(body, 1)
     |     ^^^^^^^^^^^^^
error[E0500]: use of `body` after it was moved   (identical, repeated)
```
After:
```
error[E0500]: use of `body` after it was moved
  --> m.cave:5:5
   5 |     push(body, 1)
     |     ^^^^^^^^^^^^^
  --> m.cave:4:17: `body` moved here
   4 |     var saved = body
     |                 ----
```

**Follow-up — move-site labels at control-flow joins.** The single-span label was
then hardened so it only claims a site it can attribute confidently. The checker
now tracks the *set* of move sites reaching a use (a small finite lattice: a
bounded list that saturates to "several paths"):

- Moved on **one branch** only → one confident `` `body` moved here `` label.
- Moved at **different sites on both branches** → each candidate is listed (sorted
  by span) with conditional wording `` `body` may have been moved here `` — the
  compiler does not assert one site it cannot attribute.
- **More sites than we list** → a note (`` `body` is moved on several paths that
  reach this use ``) and no span, rather than a misleading pin.

The site set is part of the init/move dataflow state but changes neither which
programs are accepted nor the `must_init`/`maybe_moved` values — move checking is
unchanged — and the sets are sorted, so the diagnostic is byte-identical across
repeated builds (verified over five runs). Covered by
`move_on_one_branch_labels_the_single_site` and
`move_on_both_branches_labels_each_site_conditionally` (diamond-CFG IR).
