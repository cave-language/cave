## Cave 0.1.0-beta.3 (2026-12-15)

The Linux x86-64 archive is licensed under Apache-2.0. The tag names
public source `c7a2ce209476`, built from the mirror of Gitea commit
`cf4ca78`. All five release gates passed, including two independent
40/40 task results. The annotated tag is on both forges. The GitHub binary release is pending a repository-scoped Contents write credential for the upload. See the [release record](release/beta-0.1-readiness.md) for the checksum and checks.

## Cave 0.1.0-beta.2 (2026-12-15)

The annotated tag `v0.1.0-beta.2` names source commit `0a90d3a` from the
verified stabilization branch. The Debian 13 Linux x86-64 archive passed
all five release gates. The digest, test results, two-model evaluation and
source commit are in [the release record](release/beta-0.1-readiness.md).
Beta.2 was retained on the local forge. The owner selected beta.3 for GitHub.

## Autonomous session (2026-12-14 15:22 to 2026-12-15 03:22 EST; local branches, not pushed)

- **Nesting regression** (`dev/nesting-fix`, from `abbb1ea`): post-beta
  code had enlarged the frames of functions on every recursive path
  (`parse_expr` +800 bytes, `check_expr` +304, `check_place` +2224,
  `check_call` +432, `parse_primary` +416, `Linker::rewrite_expr` +800, and
  others), so `nesting_depth_reaches_the_base_compilers_on_an_8_mib_stack`
  failed on Rust 1.99.1 (owner report) and had 31 KiB to spare on 1.93. The
  additions moved out of line; every program of the test now needs the same
  stack as `063eef1` or less (Rust 1.93, debug). Test and limit unchanged.
- **`public.constants` in `analyze --workspace`** (`dev/ws-constants`): each
  parsed module's public constants by name, sorted; private ones omitted;
  `public: null` kept for a module that fails to parse. Test:
  `workspace_graph_lists_public_constants`.
- **Public constants in `--inspect`** (`dev/inspect-constants`, proposed
  ADR 0246): `--inspect m::MAX` gives the checked type and computed value
  (`"type":"i32","value":"4096"`), and `--inspect m` lists `constants`; a
  constant that did not check is `not-checked`. Test:
  `inspect_describes_public_constants_by_checked_value`.
- **Named array lengths in `--inspect`** (`dev/inspect-named-lengths`,
  ADR 0246): an item whose type uses a constant as a length (ADR 0241) is
  shown with the checked length, `[u8; 4096]`, instead of
  `unsupported-item`. Test:
  `inspect_renders_named_array_lengths_with_checked_values`.

## Owner adoption review (2026-12-14; local branch, not pushed)

- `master` fast-forwarded from `d50b35b` to the beta hash `063eef1` and
  pushed with owner approval (that hash only).
- ADRs 0232–0243 adopted for the next beta; statuses, `docs/DECISIONS.md`,
  `docs/spec/grammar.md` and `docs/spec/semantics.md` updated. Corrections
  the owner asked for: ADR 0237's "never traps" is qualified by the output
  buffer's length limit; ADR 0240's second read detects disappearance or a
  length change, not a same-length replacement.
- E0208 (ADR 0243) now says the operation "traps if this code runs" (the
  owner's statement of its claim); still a warning, `check` succeeds.
- The context bundle lists items shown with a named array length (ADR
  0241) as `undescribed`, so the tooling limit is explicit there too.
- **ADR 0244** (owner decision): a struct declaration's last field may omit
  its comma before `}`, also on the next line; commas still separate
  fields; literals and enums unchanged. Test:
  `missing_comma_at_line_end_is_one_error_with_a_fix`.
- **ADR 0245** (accepted for 0.2, not implemented): two statements on one
  line will require `;`; 0.1 keeps current acceptance.
- Next: full fresh-clone gate on this branch's head, then the owner's
  separate integration decision.

## A `u8` index into a fixed array (2026-12-14, `dev/u8-array-index`)

- `t[i]` with `i: u8` on a `[T; N]` was an internal compiler error ("IR
  verification failed: array index projection value is not an
  integer"). The checker accepts any integer index and sequences already
  took `u8`; the IR verifier required `i32` or `i64` for a fixed-array
  projection. It now accepts any integer type, as `BoundsCheck` does;
  the C subscript and the interpreter take it as it is. Reads, writes,
  nested arrays, borrows and the out-of-range trap all work. Reported
  from the Cinnabar quarry.
- Test: `fixed_array_index_may_be_u8`.

## Diagnostics for other languages' habits, second pass (2026-12-14 night; local branches, not pushed)

Owner's 12-hour unattended session. Diagnostics only unless marked: no
valid program changes meaning. Each slice has a full-suite run, an
independent review whose findings were applied (several in two rounds),
and a fresh-clone gate. Integration branch: `dev/night-2026-12-14`.

- Missing `,` at a field or variant line end: one error per comma with a
  certified fix (fix validation is skipped past the CLI's 64-fix budget:
  500 missing commas went from 14 s to 4 ms).
- `P::new(1)` on a struct: "Cave has no associated functions" (calls only).
- `P { 1, 2 }`: one error; an unclosed one stops at the next statement.
- `E::from(1)` and misspelled variants: E0702 lists the variants; an arm
  naming no variant no longer adds a non-exhaustive E0701.
- `a.append(x)`, `a.size()`, `append(a, x)`, `strlen(s)`, `[]`: name
  `push`, `len`, `seq_new()` (conditionally: the receiver's type is not
  known to the parser).
- `switch`, `c ? a : b`, `do { } while c`, C-style `for (;;)`: one error
  each naming the Cave form (the C `for` note gives `for i in a..b` for
  the counting shapes).
- `"x is " + x`, `s += "d"`: E0303 names a `bytes` buffer and
  `std::append_str`.
- Parameters are immutable (ADR 0136): E0202/E0402/E0408 say so instead of
  "declare it with `var`"; `var x: i32` with no value declares `x`.
- `import`, `from`, `#include`, `package`, `use m::{A, B}`, `use m::*`:
  notes naming `use module::name`.
- **ADR 0243 (proposed): warning E0208** for a literal index outside a
  fixed array and an integer `/`/`%` by a literal `0`. Warnings are held
  until checking ends (many checks compare diagnostic counts), and none is
  raised inside a constant's initializer (ADR 0234 on the integration
  branch).
- `let o: Option<i32>` with no value (no `;` follows `>`), and a next-line
  `==`/`:=` taken as a mistyped `=`: one error each.
- A missing `,` after a field whose type ends in `>`: the same one error
  and certified fix (a closing `}` after such a field stays valid).
- `True`/`False`, `func`/`def`/`class`, `f"..."`, `print("x =", x)`:
  name `true`/`false`, `fn`, `struct`, and a `bytes` buffer.
- `&x[a:b]`: E0315 says a slice is already a borrow (advice only where a
  bare slice fits).
- `if x = 4`: one error with a certified `==` fix; `x ** 2`: Cave has no
  power operator.
- A missing `use std::Option`/`Result` used several times in a file: one
  error (with the certified import); its other symptoms are dropped only
  when re-checking with the import adds no error. `cave test` and
  `analyze --workspace` still list every symptom (they skip fix
  validation).
- Docs: traps-table rows for all of the above; E0315 names `len(v[i])` of
  an owning element; what to return instead of a slice; a slice is passed
  without `&`.

Evaluations (held-out oracles; agent claims "per its report"):
- Haiku, HTTP/1.x request parsing: 3 samples + 10 hidden identical; no
  diagnostics.
- Sonnet, email header unfolding: 3 samples + 10 hidden identical; one
  E0315 (`&data[a:b]`) led to the slice note.
- Haiku, RPN i64 calculator: 2 samples + 5 hidden identical.
- Sonnet, two-file module program (CSV, Map, sorting, cents): sample + 6
  hidden identical; a missing `use std::Option` cascade led to the
  one-error change above.

Verification: every slice ran `cargo fmt --check`, `cargo clippy
--workspace --all-targets -D warnings` and `cargo test --workspace`, and
had a fresh-clone gate (gates 559–576; failures were the known network
timing flakes, rerun and passing, and one load-sensitive
`granite_form` timing test, passing at 1.98 s of a 5 s limit when rerun).
Open questions for the owner are in the handoff: the trailing-comma
inconsistency after a `>` type, and the two-statements-per-line rule.
- Haiku, access-log statistics with `Map` and sorting: sample and hidden
  3000-line file identical; one E0315 repaired from its note.
- Sonnet, MIME base64 of a file: sample and nine hidden sizes identical;
  per its report it checked against coreutils `base64` against the
  instructions (disclosed).

## Overnight development (2026-12-14; local branches, not pushed)

- **ADR 0238** (proposed, for owner review), branch `dev/const-patterns`
  (built on the integration of ADRs 0232 and 0234): a constant's name is
  a pattern in a literal `match`, alone or among alternatives; its type
  must equal the subject's. The linker records the name like any constant
  use; IR and backends are unchanged. `m::NAME =>` stays one E0100, now
  without the enum-only note. Test: `const_patterns`.
## Overnight development (2026-12-14; local branch, not pushed)

- **ADR 0241** (proposed, for owner review), branch `dev/const-array-len`
  (on ADR 0234): an integer constant names an array length, `[u8; N]` and
  `[0; N]`, including struct fields; the type is exactly `[T; value]`.
  Constants are entered before struct types are resolved. IR unchanged.
  Test: `const_array_lengths`.

## Overnight development (2026-12-13 night; local branches, not pushed)

- **ADR 0232** (proposed, for owner review), branch
  `dev/match-alternatives`. A `match` arm may list alternatives:
  `1 | 2 | -4 =>` on an integer, `u8` or `bool`, and `A | C =>` or
  `B(_) | D(_) =>` on an enum (no names bound). Each alternative counts
  towards coverage and is checked as its own arm would be (`E0703` for a
  repeat, in or across arms). Literal arms lower to an `||` of
  comparisons; enum arms to one tag test per variant into a single body.
  Native, data-stack placement, the interpreter and
  ASan/UBSan with leak detection agree. Test: `match_pattern_alternatives`.
- **ADR 0233** (proposed, for owner review), branch
  `dev/inclusive-range`. `for i in a..=b` includes `b`. A hidden flag
  ends the loop, so `b` may be the type's maximum (`a..b + 1`, the old
  advice, wraps to an empty range there). Native, data-stack placement,
  the interpreter and ASan/UBSan agree. Test: `for_inclusive_ranges`.
- **ADR 0234** (proposed, for owner review), branch `dev/const-items`.
  Top-level `[pub] const NAME: T = value` for `i32`, `i64`, `u8`, `bool`
  and `f64`. Values are computed when checking, with the run-time rules
  (wrapping, `MIN / -1`, arithmetic `>>`); a division by zero, a bad
  shift, a call or a cast is `E0326`, a cycle `E0327`, another type
  `E0328`. Uses become literals in the typed tree, so IR and backends are
  unchanged. Works across modules (`m::NAME`, `use m::NAME`); a local
  hides a constant. `m::NOPE` on a module is now `E0602`, not "unknown
  enum". Test: `const_items`.
## Overnight development (2026-12-14; local branches, not pushed)

- **ADR 0235** (proposed, for owner review), branch
  `dev/int-literal-forms`: integer literals `0xFF`, `0b1010`, `0o17` with
  `_` separators. Same `Int` token as decimal, so it is a value checked
  against its type's range (not a bit pattern); lowercase prefix only;
  each malformed form is one E0010. Test: `radix_integer_literals`.
- **Diagnostic note** (no ADR), branch `dev/call-borrow-note`. A call's
  result of type `T` passed where `&T` is expected now gets the note to
  write `&` before the call (valid since ADR 0217). The quick reference's
  E0300 row says so too. Found by a held-out Haiku evaluation
  (2026-12-13), which bound each result first. Test:
  `call_result_argument_gets_a_borrow_note`.
- **ADR 0236** (proposed, for owner review), branch `dev/bool-int-cast`:
  `b as T` for a `bool` and an integer type `T` is `1` or `0`. Lowered to a
  branch that stores into a slot (like `&&`), so the IR `Cast` stays
  numeric-only and backends are unchanged. Casts to `bool` stay E0714 with
  the note `n != 0`; `bool as f64` notes `(b as i32) as f64`. Test:
  `bool_to_integer_casts`.
- **ADR 0237** (proposed, for owner review), branch `dev/std-append-hex`:
  `std::append_i64_hex(out, value, min_digits)`, lowercase, zero-padded,
  the 64-bit pattern for negatives, never traps. Written in Cave. Test:
  `std_append_i64_hex_matches_rust` (Rust's `{:0w$x}` as the oracle).
## Overnight development (2026-12-14; local branch, not pushed)

- **ADR 0239** (proposed, for owner review), branch `dev/std-str-eq`:
  `std::str_eq(a: &str, b: &str) -> bool` and `std::str_cmp` (byte
  order, like `bytes_cmp`), in Cave; E0309 on two `str` names the call
  for names and plain literals. Test: `std_str_eq_and_cmp`.
## Overnight development (2026-12-14; local branch, not pushed)

- **ADR 0240** (proposed, for owner review), branch `dev/proc-env-get`:
  `proc::env_get(name: &str, out: &mut bytes) -> bool` reads an
  environment variable (raw bytes; unset, empty name, `=` or NUL give
  false with `out` unchanged). In `proc` rather than a new `env` module,
  which would hide a program's own `env.cave`. Test:
  `proc_env_get_reads_the_environment`.
## Overnight development (2026-12-14; local branch, not pushed)

- **ADR 0242** (proposed, for owner review), branch `dev/std-ascii-upper`:
  `std::ascii_upper`, `std::bytes_upper_ascii`,
  `std::bytes_eq_str_ignore_ascii_case` and
  `std::bytes_starts_with_str_ignore_ascii_case`, in Cave, ASCII-only.
  Test: `std_ascii_upper_and_str_ignore_case_match_rust`.

## Overnight development (2026-12-12 night; local branches, not pushed)

- **ADR 0227** (proposed, for owner review), branch `dev/match-literals`.
  `match` on `i32`, `i64`, `u8` or `bool` takes literal patterns (`0`,
  `-1`, `'a'`, `true`) and a final `_`. Checked exhaustiveness and
  repeats; lowered to a hidden binding and an `if` chain, so the IR and
  backends are unchanged. An alternative (`1 | 2`, `A | B`), a range
  (`1..5`) or a guard after any pattern is now one targeted `E0100`
  instead of three or four parse errors. Native, `--release` with data-stack placement,
  the interpreter and ASan/UBSan agree on the test programs. Test:
  `match_on_integer_and_bool_literals`.

- **ADR 0228** (proposed, for owner review), branch `dev/std-bits`. `std`
  gains `count_ones`, `leading_zeros`, `trailing_zeros`, `rotate_left`
  and `rotate_right` for `i32` and `i64`, written in Cave. 1,500 random
  and boundary cases agree with Python's integers in debug and release.
  Test: `std_bit_counts_and_rotation` (native build and interpreter).

- **ADR 0229** (proposed, for owner review), branch `dev/int-min-literals`.
  `-2147483648` and `-9223372036854775808` are valid literals. Only the
  negated literal one past the maximum is folded, so every expression
  that was valid keeps its typed form. The C backend emits minimums as
  `(INT64_C(-9223372036854775807) - 1)`. Test:
  `integer_minimum_literals`.

## Signal deaths named (ADR 0231, proposed; 2026-12-13)

- `cave run` prints `cave: the program was killed by signal 11 (SIGSEGV):
  a stack overflow causes this ..., and so can a fault in C code` and
  still exits 134 (silent for `SIGPIPE`);
  `cave test` shows the same text in its `FAILED (...)`. Runtime traps
  are unchanged. Test: `signal_death_is_named`.

## `cave fmt` (ADR 0230, proposed; 2026-12-13)

- `cave fmt [--check] <file.cave>...` re-indents (four spaces per `{`,
  one level for `(`/`[` contents and for a line continuing an operator),
  trims trailing whitespace, and keeps at most one blank line. It never
  moves a token to another line, refuses a file with syntax errors or
  `\r`, and leaves a file unchanged unless its token kinds lex the same.
- Evidence: 5 repository files would change; on the 163-program fuzz
  corpus `cave check` gives the same result before and after; 699
  whitespace-scrambled copies of 247 sources all format back to the
  same text. Unit tests in `cave-syntax/src/fmt.rs`, e2e
  `fmt_reindents_checks_and_refuses_broken_files`.
- After review: exclusive temporary file (no writing through a planted
  link), permissions kept, links and read-only files refused, exit 2 on
  failure, continuation lines anchored to their statement.
- The repository's own files are not reformatted in this commit.

## Post-beta development (2026-12-12)

- **ADR 0217.** A shared borrow of a call result can be passed directly
  to another function, including `consume(&make_bytes()?)`. The
  interpreter and native compiler agree on evaluation order. The IR
  drops the two owners in reverse order on success, and sanitizer runs
  cover failure in either argument with leak detection enabled.
- **Parser.** On rustc 1.99.1 the dev baseline overflowed an 8 MiB stack
  on the existing 310-parenthesis test. Moving error formatting out of
  the recursive parser frame restored the original depth test (`61c9a94`).
- **Verification.** `cargo fmt --all -- --check` and strict workspace
  Clippy passed. The workspace suite passed 1,202 tests with one existing
  SQLite test ignored because it allocates over 2 GiB.
- **ADR 0219** (option 2, decision L2). A copyable field of a sequence
  element is read and assigned in place: `rows[i].count`,
  `rows[i].pos.x = 3`. `SeqGet` and `SeqSet` carry a field path, so the
  bounds check, the order (index, then value, then bounds check, then
  store) and the borrow rules are the ones whole elements already had.
  The verifier requires a copyable field at the end of the path. Owning
  fields, borrowing a field, indexing inside an element and `+=` stay
  errors with reworded advice. Both backends agree. A value that empties
  the sequence makes the store trap. ASan and UBSan are clean, with leak
  detection, on owning elements.
- **Next.** ADR 0222 still needs its map design and benchmarks. L1 needs a range
  and overflow proposal. Declaration-time checking of unused generics is
  targeted for 0.2.

## Cave 0.1.0-beta.1 published (2026-12-12)

- **Tag:** the owner approved the release. The annotated tag
  `v0.1.0-beta.1` names the source commit
  `3349f16ce1bf68c28d6d3c42ab078a810fa93a8d`, the fifth candidate. Master
  fast-forwarded from `26350dc` to the evidence commit `a8a4f9f`, and
  master and the tag were pushed to origin. Neither was force-pushed.
- **Archive:** `cave-0.1.0-beta.1-linux-x86_64.tar.gz`, SHA-256
  `fbb7b56ad58c6866d7ae190e133916063db53268f39dfbfe8640401d51c2bf12`,
  built on Debian 13. All five ADR 0169 gates passed on it; the
  evidence is in `docs/release/beta-0.1-readiness.md` on master.
- **Publication.** The owner confirmed uploading the archive and its
  companion SHA-256 file to the local forge's release page.
- **Superseded candidates**, not to be published:
  - the fourth, `4610f17`: no `-fstack-clash-protection`, which Debian
    13's GCC leaves off;
  - the third, `e483bea`: the TLS error-queue bug and unbounded SMTP
    replies;
  - the second, `4aed217`: the TLS hostname and NUL bugs;
  - the first, `9ba2894`.
- **Owner rulings (2026-12-12):**
  - ADR 0169 adopted.
  - ADRs 0213, 0214, 0215, 0223, 0224 and 0225 adopted as reviewed. Of
    these, 0223 and 0225 are only on the development branch.
  - ADR 0217 option 2 is implemented on dev after beta.1.
  - Designs chosen for a later release:
    - ADR 0219 option 2 (decision L2);
    - ADR 0222 option B, for detailed design;
    - unused generics checked at declaration in 0.2;
    - L1 contextual typing in a later beta.

  `docs/DECISIONS.md` records each as adopted, chosen, or implemented.
- **Development branch:** `dev/after-beta1` is local and not pushed. It
  holds the work after the candidate: the parser hint for `if` and
  `match` used as values, the mutation fuzzer, journey 28, and
  documentation fixes from gate 4.

## Release candidate 0.1.0-beta.1, third candidate (2026-12-12; superseded)

- **Candidate:** the third, source `e483bea` on local branch
  `beta/0.1.0-beta.1-candidate-3-src`. It is `4aed217` plus six fix
  commits. Its archive's SHA-256 is
  `e110cbb2a736c6844cb82363717ed56d9b5ae2a1c2cc2fc2357a8dcf8e2f50fd`,
  built on Debian 13.
- **Gates:** all five ADR 0169 gates passed on that archive. In gate 4,
  Sonnet and Haiku each scored 63/63 on the held-out task with no human
  intervention. The evidence commit is `afa2843` on
  `beta/0.1.0-beta.1-candidate-3`, which adds to
  `docs/release/beta-0.1-readiness.md`.
- **Superseded:**
  - the second candidate, `4aed217`. Its archive has these defects, so
    it should not be published:
    - `tls::connect_tls` with an empty hostname skipped the hostname
      check;
    - TLS names and paths containing a NUL byte were cut short;
    - `sqlite::prepare` with a NUL byte ran only the SQL before it;
    - `http` copied from a NULL pointer on an empty URL, which is
      undefined behaviour in C.
  - the first candidate, `9ba2894`. Its shipped release contract
    contradicted the release notes.
- **Next:** tagging `v0.1.0-beta.1` and publication wait for the owner.
  The procedure is in `docs/release/RELEASING.md`.

## Closing the beta gap (night of 2026-12-10)

The owner judged Cave far from a beta and asked for unattended work on the
gap. Each slice below is gated in a fresh clone and reviewed before master.

- **Beta journey 9 (`hdrcount`, from scratch) on 2026-12-11, compiler
  built from the `ce52250` tree, reference at `ce52250`.** Task: count mail
  header names case-insensitively (continuations, CRLF, invalid lines),
  ordered by count then name; usage and read errors. Each model got only
  the task, the reference and the compiler. Grader: 12 held-out cases
  against a Python model, including 120,000 lines and ~20,000 distinct
  names.

  | Model | Held-out | Compiler errors (per its report) | Compiler runs (per its report) |
  |---|---|---|---|
  | Sonnet | 12/12 | none | 1 |
  | Haiku | 12/12 | none | 1 |

  - Both ordered with `std::index_order` and `sort_order_by_*` (ADR 0192)
    and counted with a map, unprompted.
  - **Grader change, made before Haiku's result was seen:** the task does
    not say whether an invalid line ends the previous header for a
    following continuation. Sonnet read it one way and Haiku the other
    (per their reports); the grader accepts either `invalid:` count. Under
    the first grader Sonnet scored 11/12 (stdout identical, the invalid
    count 1210 vs 1276).
  - Reported gaps (fixed in `d38187d`): a stale "Cave has no warnings"
    line, and no example of `m: &mut std::ByteMap`. Haiku also reported
    that it could not read a file whose name is not UTF-8; `fs::open_regular_file_bytes`
    existed, but no whole-file read by a byte path; `fs::read_all_bytes`
    adds one.
- **Beta journey 8 (a web route in Records) on 2026-12-11, compiler and
  tree at `828b441`.** Task: add an authenticated `GET /records.tsv` to the
  Records web app (all of the signed-in user's records with escapes; 401
  when not signed in; 400 for a query; 405 with `Allow: GET` otherwise;
  every existing route unchanged). Grader: 21 held-out checks over HTTP
  with a real sign-in (body against a Python model, more than 200 records,
  status codes, CSRF, create/list/detail/logout and backup regressions),
  plus the repository's 52 `records_app` tests.

  | Model | Held-out | `records_app` | Compiler errors (per its report) | Compiler runs (per its report) |
  |---|---|---|---|---|
  | Sonnet | 21/21 | 52/52 | E0100 ×4, `else` on the line after `}` | 3 |
  | Haiku | 21/21 | 52/52 | E0300 once, `to_bytes` of a `&str` (fixed from the new note) | 4 |

  - Both matched `/records.tsv` in the handler before Granite's exact
    route table, because an exact route never matches a target with a
    query string (as the existing `/records.json` code does). Both said
    the Granite README does not show this.
  - The `else` mistake now has a note (`8fb0a0f`).
- **Beta journey 7 (modify Records) on 2026-12-11, compiler binary at
  `9a690a3`, repository and docs at `d238e61` (plan item 6, its second
  half).** Task: add `records export
  <db> <username>` to the 3,500-line Records app (TSV of the user's
  records with escapes, exact error messages and exit codes, no database
  created for a missing path, every other command unchanged). Each model
  got a copy of the repository, the release compiler and the task.
  Grader: 12 held-out checks (export content against a Python model of the
  spec, every error path, and `claim`/`backup`/usage regressions), plus the
  repository's 52 `records_app` tests on the modified source.

  | Model | Held-out | `records_app` | Compiler errors (per its report) | Compiler runs (per its report) |
  |---|---|---|---|---|
  | Sonnet | 12/12 | 51/52 | E0300 once (`to_bytes` takes an owned `str`) | 3 |
  | Haiku | 12/12 | 51/52 | none | 2 |

  - The one `records_app` failure is the same in both:
    `records_configuration_validation` pins the old usage text, which the
    task told them to extend.
  - Gaps they reported: `fs::open_regular_file` is not in the reference;
    `sqlite::open` has no read-only or must-exist mode (both checked for
    the file first); `to_bytes` consuming its `str` is easy to miss.
- **Beta journey 6 (`bouncestat`, two modules, from scratch) on
  2026-12-11, compiler at `8c21237` (plan item 6).** The task: a DSN
  status summarizer in `src/parse.cave` (with tests) and `src/main.cave`
  (argument validation, CRLF, a strict field grammar, per-domain counts in a
  map, a sort by bounced count then domain, top N). Each model got only the
  task, the release compiler and the language reference. Grader: 14
  held-out cases against an independent Python model of the spec (usage
  errors, missing file, empty file, no final newline, CRLF, 20,000 lines).

  | Model | Held-out | Compiler errors (per its report) | Invocations (per its report) |
  |---|---|---|---|
  | Sonnet | 14/14 | none | 4 |
  | Haiku | 14/14 | E0315 `f(x).field` (~15, one cause), E0100 leading `&&` (2) | 7 |

  - Both used `std::Map` with struct values and passed slices to `&[u8]`
    parameters (ADR 0191) without errors; both wrote their own heapsort,
    as std sorts only integers and byte strings.
  - Both, per their reports, found the reference's "Not yet implemented"
    list stale (it still listed for-each and maps); fixed in `edc0ca4`.
  - Earlier the same night, single-file journeys (Sonnet): `mailstat`
    (Postfix log per-domain status counts) and `dedup` (CSV email dedup)
    both matched held-out outputs exactly; their first-check errors
    (literals for `&str`: 12; literals for `write_all`: 2) led to ADR 0189
    and `fs::write_str`.
- **Beta journey 5 (`dsum`, two modules, written from scratch) at
  `2c78789`.** The task: a delivery-log summarizer in `src/logline.cave`
  and `src/main.cave` (argument validation, a strict line format, ASCII
  case-folding, per-domain counts, a sort by total then domain, top N).
  Each model got only the task, the release compiler and the language
  reference. Grader: 24 held-out cases checked against an independent
  Python model of the spec; a Cave reference passes 24/24.

  | Model | Held-out | Compiler error rounds (per its report) | Time, tool uses |
  |---|---|---|---|
  | Sonnet | 24/24 | 1 (E0405 reborrow) | ~59 s, 10 |
  | Haiku | 24/24 | 1, with 4 errors (E0315 element field ×2, E0405 ×2) | ~116 s, 14 |

  - **Scale (not graded):** 200,000 lines and 20,000 domains, same output
    from all three. Sonnet's hand-written hash table: 0.28 s. Haiku's
    linear search: 36.3 s. The reference's linear search: 32.1 s. With no
    map in `std`, the obvious program is over 100 times slower.
  - **Limitations both models named:** no `break`/`continue`, no
    character literals, no bitwise operators, no map or sort, a value
    moved on only some paths is `E0505` (no drop flags), `&mut *x`
    reborrows, and no `s[i].f` (L2). Sonnet also: `print` takes only
    integers, and a byte slice is not accepted where `&bytes` is.
  - **Interpretations:** both accept leading zeros in `top` (the task
    allows them; not graded). Haiku keeps a CR on a final line without an
    LF, which the task leaves open (not graded).
  - **Since then (2026-12-10, each for owner review):** `break` and
    `continue` (0171), bitwise operators (0173), character literals (0174),
    `std::ByteMap` (0175), `swap` and `std` sorts (0176), `print` of text
    (0177), `for` ranges (0178), implicit reborrow of a call argument
    (0180) and drop flags (0181). Still open: `s[i].f` (L2, deferred by
    the owner). Since 2026-12-11, `std.cave`'s read-only byte helpers and map
    keys take slices (ADR 0191), as does `fs::write_all` (ADR 0194).
    Other std buffers still take `&bytes` (review K list): `fs::write`,
    `write_status`, `write_file`, `realpath`, `open_regular_file_bytes`,
    `proc::arg_append`, `spawn_wait`, `password::hash`/`verify`,
    `tls::send_tls`, `net::send`/`connect_host`, `http::perform`/
    `url_resolve`/`url_origin`, `term::write_out`, and the `digest`,
    `crypto` and `sqlite` buffer parameters; a slice where a user function takes `&bytes`
    is still E0300.
- **`break` and `continue` (ADR 0171, for owner review).** Statements for
  the innermost `while`; scopes inside the loop end as at their block
  ends, so owned values are dropped once; `E0324` outside a loop. Tests:
  `break_and_continue_control_the_innermost_loop`,
  `break_and_continue_drop_owned_values_once` (ASan/UBSan with leak
  detection, both placements).
- **A final `_` arm in `match` (ADR 0172, for owner review).** It covers
  the remaining variants; on an owning enum the caught payload is dropped
  on entry to the arm. Unreachable arms and a `_` covering nothing are
  `E0703`, `_(x)` is `E0704`, and `_` can no longer name a variant. Test:
  `a_wildcard_arm_covers_the_remaining_variants` (ASan/UBSan with leak
  detection, both placements).
- **Bitwise and shift operators (ADR 0173, for owner review).** `& | ^ ~
  << >>` and compound forms, Rust's precedence, a trapping shift count, no
  C undefined behaviour in the helpers. Tests:
  `bitwise_and_shift_operators_match_a_reference` (144 seeded operations
  against Rust, C and interpreter, ASan/UBSan),
  `shift_counts_are_checked_and_operands_are_integers`,
  `bitwise_operators_parse_in_every_spacing`. Also, `break <value>`
  recovery now counts braces, so `break if c { x }` is one error (review of
  `2af60fe`).
- **Character literals (ADR 0174, for owner review).** `'c'` is an integer
  literal holding one byte; bad literals are the new `E0008`. Tests:
  `character_literals_are_bytes` (C and interpreter),
  `bad_character_literals_are_e0008_once`.
  `|`, `&`, `^` on `bool` now say "bitwise operator" and name `||`, `&&`,
  `!=` in a note (review of `f4b0fd8`, Info 1).
- **`std::ByteMap` (ADR 0175, for owner review).** A `bytes` → `i64` hash map
  in Cave (open addressing, FNV-1a, insertion order). Test:
  `std_byte_map_matches_a_hash_map` (400 seeded operations against Rust's
  `HashMap`, growth past 48 entries, ASan/UBSan). 1M operations over 200k
  keys ran in 0.78 s in one local run (not a benchmark).
- **`swap` and `std` sorts (ADR 0176, for owner review).** `swap(s, i, j)`
  (IR `SeqSwap`) and heapsorts `std::sort_i32/i64/bytes`. Tests:
  `swap_exchanges_sequence_elements_in_place`,
  `std_sorts_match_a_reference` (against Rust, ASan/UBSan); the reference's
  sorting examples use them.
- **`print` of text (ADR 0177, for owner review).** Literals, `&str`,
  `&bytes`, slices; call target `PrintText`. Test: `print_prints_text` (C,
  interpreter, ASan/UBSan).
- **`for` range loops (ADR 0178, for owner review).** Desugared in the
  checker to `while`. Tests: `for_loops_count_over_a_range` (C, interpreter,
  ASan/UBSan), `for_loop_errors_are_specific`.
- **`cave test` (ADR 0179, for owner review).** Per-process test runs with
  timeouts. Test: `cave_test_runs_each_test_in_its_own_process`.
- **Implicit reborrow of `&mut` call arguments (ADR 0180, for owner
  review).** Test: `a_mut_reference_argument_is_reborrowed`.
- **String literal arguments (ADR 0189, for owner review).** `f("abc")`
  where `f` takes `&str` passes a reference to a temporary that lives for
  the call. Test: `string_literal_argument_for_str_ref`.
- **Open-ended slices (ADR 0188, for owner review).** `b[i:]` is
  `b[i:len(b)]`, `b[:j]` is `b[0:j]`. Test: `open_ended_slices`.
- **Discarded `Result` warning (ADR 0190, for owner review).** An expression
  statement that drops a `std::Result` is warning E0206; `let _ = f()`
  ignores one on purpose. Test: `discarded_result_is_a_warning`.
- **Loop-header mistakes are one error.** `for x in 5 {` is one E0300 that
  says to write a range; a `{` on the line after an `if`/`while`/`for`/`fn`
  header is one E0100 with a note, and the block is still read (no
  `undefined name` cascade for the loop's name). Test:
  `for_header_mistakes_are_one_error`.
- **Map keys are slices; `std::map_index_or_put`.** `Map`/`ByteMap` key
  parameters take `&[u8]` (ADR 0191), so a slice of a line is a key without
  a copy; `map_index_or_put` gets or inserts an entry and returns its index.
  Test: `map_keys_are_slices_and_index_or_put`.
- **`fs::write_str(fd, s: &str)`** writes text completely, so
  `fs::write_str(2, "usage: ...\n")` works. Test: `fs_write_str_writes_text`.
- **Whole buffers for slices (ADR 0191, for owner review).** `&buf` (any
  shared reference to a whole `bytes`) is accepted for a `&[u8]`
  parameter; std's read-only byte helpers take slices. Test:
  `a_whole_buffer_is_accepted_for_a_slice`.
- **Beta journey 28 (`calc`, from scratch, a line-by-line `i64`
  calculator) on 2026-12-12, the third candidate archive (`e483bea`,
  SHA-256 `e110cbb2…50fd`).**
  - **Task:**
    - `calc FILE` evaluates each line as an expression, or a definition
      `let NAME = EXPR`. The grammar has the usual precedence,
      parentheses and unary minus.
    - It reports `syntax error`, `overflow`, `division by zero` or
      `undefined name NAME`, with exact rules: the whole line is parsed
      first, evaluation runs left to right, and a failed definition binds
      nothing.
    - Arithmetic is exact on 64-bit integers. `MIN / -1` overflows,
      `MIN % -1` is 0, and the remainder takes the sign of the dividend.
      Cave's own integer arithmetic wraps, so overflow has to be detected
      by hand.
    - Parentheses nest 2000 deep, and a line is up to 100000 bytes.
  - **Grader:** 28 held-out checks, md5 `2b7f9911…`, against an
    independent Python model. They include integer limits, the order in
    which errors are found, `let` word boundaries, CR handling, other
    whitespace bytes, NUL and high bytes, deep nesting, long lines, 3000
    random lines and 200000 lines.
    - The assessor's reference (recursive descent, 2000-deep recursion at
      the default `-O0`) passes 28/28.
    - Ten seeded mutants score 16–27. They break the remainder's sign,
      overflow in `+`, `*` and literals, `MIN % -1`, the CR rule, the
      parse-first rule, the 32-byte name limit, the `let` word boundary,
      and failed definitions.

  | Model | Held-out | Lines | Compiler errors (per its report) |
  |---|---|---|---|
  | Sonnet | 28/28 | 364 | E0300 once (`fs::write_all` with a literal) |
  | Haiku | 28/28 | 456 | none |

  - **Interventions:** none. The assessor rebuilt each submission with
    the archive compiler and graded it.
  - Both models wrote an iterative shunting-yard parser to avoid deep
    recursion, per their reports.
  - **Gaps the models reported:**
    - `const` was not documented as absent (Haiku). Added to the
      reference's not-yet list.
    - Sonnet wanted the E0300 note to name `fs::write_str`. It already
      does.
    - Haiku said the `fs` table does not mention directories. It does:
      `read_all_bytes` says a directory gives an error.
    - Both found the reference long, at about 3100 lines.

- **Compiler mutation fuzzing (2026-12-12, `tools/fuzz/mutate_fuzz.py`).**
  - **Corpus:** about 180 programs from the repository: the examples,
    `std`, the benchmarks, the end-to-end tests' embedded programs, and
    the journey 24–27 submissions.
  - **Token edits (seeds 1 and 2, 15,000 mutants):** no compiler panic,
    no hang, and no build failure after a clean `cave check`, other than
    test programs whose `extern "C"` fixtures need `--link`.
  - **Under ASan and UBSan, token edits (seeds 3 and 4, 20,000
    mutants):** every mutant that passed `check` was built and run. 1,174
    runs were clean, and the other 23 hit Cave's own checked traps,
    stack overflow from unbounded recursion, or the 10-second limit.
  - **Under ASan and UBSan, line edits (seeds 5 and 6, 14,000
    mutants):** 2,938 runs were clean, and the rest hit checked traps,
    stack overflow or the time limit. One real finding, now fixed
    (`21d3749`):
    `http::perform` with an empty URL copied from a NULL pointer
    (`memcpy(c, NULL, 0)`), which is undefined behaviour in C. The
    candidate-2 archive has it.
  - **Two design findings:**
    - A Rust-style `if n < 2 { n }` passes `check` silently and recurses
      forever. Warning E0207 now reports it (ADR 0225, for owner
      review).
    - Debian 13's GCC does not add stack-clash probes. The driver now
      asks for them (ADR 0224, for owner review).
- **Beta journey 27 (`runall`, from scratch, runs a list of commands
  with `proc`) on 2026-12-12, the 0.1.0-beta.1 candidate archive
  (`4aed217`, SHA-256 `d91df438…5d04`).**
  - **Task:**
    - `runall [--keep-going] FILE` runs each line's command (words
      separated by spaces, an absolute program path, no shell), one at a
      time, with the standard streams inherited.
    - After each command it reports `ok`, `exit C`, `signal S`, `cannot
      run` or `malformed` on stderr, before the next one starts. It stops
      at the first failure unless `--keep-going` is given.
    - Arguments are raw bytes, and `argv[0]` is the first word.
  - **Grader:** 29 held-out checks, md5 `93537526…`. They cover exit
    codes, signals 9 and 15, missing, non-executable and directory
    programs, stderr ordering against the children's own stderr, the
    exact argv (through a small C program), non-UTF-8 arguments, an
    inherited stdin, and usage errors. The assessor's reference passes
    29/29. Six seeded mutants score 25–28: no stop after a failure, tabs
    as separators, a signal reported as an exit, comments not skipped, a
    `cannot run` counted as run, and the option accepted after FILE.

  | Model | Held-out | Lines | Compiler errors (per its report) |
  |---|---|---|---|
  | Sonnet | 29/29 | 148 | none |
  | Haiku | 29/29 | 212 | none in `runall`; E0315 once in a probe (`to_bytes` of a literal) |

  - **Interventions:** none. The assessor rebuilt each submission with
    the archive compiler and graded it.
  - **Found by the models, per their reports, and acted on:**
    - Sonnet: `proc::arg_append` takes `&bytes`, so each word had to be
      copied out of the line first. ADR 0223 (`a6b7739`, for owner
      review) makes it `&[u8]`; existing calls keep their meaning.
    - Haiku: the reference did not say that a program that cannot be
      started is `SpawnError` (2 or 13), not an exit of 127. Added
      (`8a4f848`).
    - Haiku copied the reference's `proc` example, which built each
      argument through `to_bytes` of a `str` binding. The example now
      uses `std::bytes_from_str("...")` (`acaf9dd`).
- **Beta journey 26 (`splitby`, from scratch, one output file per key)
  on 2026-12-11, the 0.1.0-beta.1 candidate archive (`4aed217`, SHA-256
  `d91df438…5d04`).**
  - **Task:**
    - `splitby OUTDIR FILE` reads `KEY<TAB>REST` lines and writes each
      key's values to `OUTDIR/KEY.txt`, in order of first appearance.
    - Before creating anything it checks every output name. If one
      exists (a file or a directory), it reports the first and creates
      nothing. Files are created exclusively.
    - The input is 1M records over 1,000 keys (about 21 MB).
  - **Grader:** 31 held-out checks, md5 `2adddda7…`. The assessor's
    reference passes 31/31. Seven seeded mutants:
    - six are caught, scoring 19–30: no existence check, uppercase keys
      accepted, no CR removal, a directory not counted as existing,
      exit 0 with malformed lines, and 33-byte keys;
    - one is not caught: truncating instead of creating exclusively.
      The existence check runs first, so the grader cannot tell them
      apart.

  | Model | Held-out | Lines | Compiler errors (per its report) |
  |---|---|---|---|
  | Sonnet | 31/31 | 175 | none |
  | Haiku | 31/31 | 203 | none |

  - **Interventions:** none. The assessor rebuilt each submission with
    the archive compiler and graded it.
  - **Found by the models, per their reports, and acted on:**
    - `fs` has no `exists` or `stat` (`46a83fb`). Both models, like the
      assessor's reference, tested a name by opening it. A dangling
      symbolic link then looks missing, and the later exclusive create
      fails. The reference now says to test a name with
      `fs::create_file`, whose EEXIST covers files, directories and
      dangling links.
    - Haiku read the reference as limiting the implicit `&mut` reborrow
      to non-generic functions, and wrote `&mut *m`. The reference did
      say that, in a paragraph left over from ADR 0180. ADR 0182 had
      already allowed it for a generic parameter written as `&mut T`,
      and a bare `m` passed to `std::map_index_or_put` compiles. Review
      BR found the stale paragraph; it is corrected.
  - **Not acted on:** Haiku asked, per its report, when `use fs::FsError`
    is needed. Matching its variants needs no import, as for `Result`.
  - The reference's length, raised in journeys 9–25, is answered by the
    new quick reference (`d251d21`), which this archive does not ship
    yet.
- **Beta journey 25 (`groupstat`, from scratch, per-key `f64`
  statistics) on 2026-12-11, the 0.1.0-beta.1 candidate archive
  (`4aed217`, SHA-256 `d91df438…5d04`).**
  - **Task:**
    - `groupstat [--top N] FILE` reads `KEY<TAB>VALUE` lines, with a
      strict decimal grammar: no `+`, exponent, `.5` or `5.`. A malformed
      line is reported with its line number.
    - Each group's count, sum, mean, minimum and maximum are printed to
      3 decimals, rounded as `%.3f` does. Groups are ordered by sum
      descending, then by key, and `--top N` keeps the first N.
    - The input is 1M records over 100k keys.
  - **Grader:** 64 held-out checks, md5 `365be2b5…`. The assessor's
    reference passes 64/64. Eight seeded mutants score 29–63: no CR
    removal, any number `parse_f64` accepts, no key tie-break, `--top`
    ignored, blank lines not numbered, 65-byte keys, an integer mean, and
    exit 0 with malformed lines.

  | Model | Held-out | Lines | Compiler errors (per its report) |
  |---|---|---|---|
  | Sonnet | 64/64 | 192 | 2 × E0315 (`&to_bytes("...")` and `to_bytes("literal")`) |
  | Haiku | 64/64 | 266 | none |

  - **Interventions:** none. The assessor rebuilt each submission with
    the archive compiler and graded it.
  - **Found by the models, per their reports, and acted on (`e86f67f`):**
    - The reference did not say that the index sorts are stable when
      descending, or that `sort_order_by_f64` exists alongside the
      others.
    - Neither model found `fs::write_str(2, "...")` for a fixed stderr
      message.
    - The `to_bytes("literal")` note did not offer
      `std::bytes_from_str`.
  - **Not acted on:**
    - Haiku said `parse_f64` accepts `inf` and `nan`. Its doc comment
      and the reference say it does not, and the reference's grammar for
      it is exact.
    - The reference's length (about 3,100 lines) was raised again.
- **Beta journey 24 (`relay`, from scratch, a many-client chat server on
  epoll) on 2026-12-11, compiler `ece5c87`.**
  - **Task:** `relay PORTFILE`, one process and one thread serving every
    connection with the `net` epoll calls: `NICK`, `SAY`, `WHO`, `QUIT`
    over LF or CR LF lines, `JOINED`/`MSG`/`LEFT` broadcasts, lines of up
    to 256 bytes, a stalled or silent client must not delay others, at
    least 50 clients, and a client that does not read may be dropped.
  - **Grader:** 45 held-out checks, including a line sent in pieces,
    several lines in one send, 30 messages in order, a half-line client
    and a silent one while others are served (under 1 s), 256/257-byte
    and endless lines, `LEFT` on close, reset and too long a line, 48
    more clients with a broadcast to 49, and a client that never reads
    while 3000 messages are sent. The assessor's reference passes 45/45.
    Mutants that keep the CR, skip sorting `WHO`, send no `LEFT` on
    close, echo `MSG` to the sender or drop the length limit fail 1, 4,
    5, 15 and 5 checks; one that waits for the rest of a line in a
    blocking read had failed 11 checks when the 150 s time limit stopped
    the grader.

  | Model | Held-out | Lines | Compiler errors (per its report) |
  |---|---|---|---|
  | Sonnet | 45/45 | 368 | many × E0315 (`conns[j].field` on a sequence of structs), 1 × E0317 (a local shadowing a parameter) |
  | Haiku | 45/45 | 511 | many × E0315 (element projection; `len(&h.outs[j])`), 1 × E0508 (after an E0315) |

  Both models, per their reports, moved to parallel sequences (one per
  field) to avoid E0315 on `v[i].field`, the deferred decision L2.
  - **Found by the models, per their reports, and acted on:**
    `net::epoll_mod` (waiting for write readiness) was listed by
    `--inspect net` but not in the reference; `epoll_wait1`'s comment said
    "read-ready" only and did not say which event fired; the reference
    stated the element-projection rule only in one bullet. The reference
    now documents `epoll_mod`, the listener being reported, and a trap row
    for `v[i].field`.
  - **Acted on afterwards:** `net::send` gives `-1` for a full buffer and
    a dead peer alike, so the epoll advice could not tell them apart
    (review BE); ADR 0220 adds `net::send_status` (`-errno`), and
    `epoll_mod`'s write mode stops reporting a half-closed peer on every
    wait (review BF; tests `net_send_status_reports_the_cause`,
    `epoll_write_mode_ignores_half_close_but_reports_reset`).
  - **Recorded, not acted on:** L2 (in-place element fields) stays
    deferred by owner ruling; ADR 0219 sets out a proposal for that
    decision.
  - **Evaluation note:** at 14:48 the held-out grader gained one line
    (`sys.exit(...)` from its results). Another review session made it,
    per its report: a run scoring 41/45 had exited 0; now a failing run
    exits 1. The checks were unchanged. That session also rebuilt both
    submissions with `ece5c87` and got 45/45 for each, per its report.
    Haiku, running at the time, reports it never read or wrote anything
    under the held-out directory.
- **Beta journey 23 (`notes`, from scratch, logins, sessions and CSRF)
  on 2026-12-11, compiler `a597ed5`.**
  - **Task:** `notes DB PORTFILE` on Granite with `sqlite`, `password`,
    `crypto` and `digest`: register (409 for an existing user), login
    (401 `invalid` for an unknown user and a wrong password alike; a new
    `__Host-sid` session cookie and a CSRF token), per-user notes (`GET`
    and `POST /notes`, CSRF on writes), logout ending one session; only
    `password::hash` results and `sha256` of session ids stored;
    everything survives a restart.
  - **Grader:** 42 held-out checks, including isolation between users,
    a session from another user's CSRF token (403), made-up, malformed
    and repeated session cookies (401), cookie attributes, the database
    file (and any journal) scanned for the plaintext passwords and for
    the session ids in six encodings, Argon2id hashes present for every
    user, a CSRF token that is not the session id, an ended session
    staying ended after a restart, and unique note ids after it. The
    assessor's reference passes 42/42; mutants that skip the CSRF check or
    list every user's notes fail 5 and 2 checks. Review AX showed that the
    first 40 checks passed unsalted SHA-256 passwords and a CSRF token
    equal to the session id (when the token is stored hashed, like the
    id); each now fails an added check.

  | Model | Held-out | Lines | Compiler errors (per its report) |
  |---|---|---|---|
  | Sonnet | 42/42 | 525 | 2 × E0315 (`to_str(to_buf(x))`, `&as_text(&tb)`) |
  | Haiku | 42/42 | 554 | 7 × E0100 (`FormResult::Parsed` and similar qualified match patterns) |

  The assessor's reference hit E0503 (`to_bytes(s.user)`, a field) and
  E0300 (`&bytes` for `set_session_cookie`'s `&str`), then a runtime bug
  of its own: a BLOB column read with `column_text`, which requires TEXT.
  - **Found by the models, per their reports, and acted on:** Granite's
    form decoding does not check `Content-Type`, and an empty route table
    was not documented as allowed (both now stated).
  - **Recorded, not acted on:** both models also hash or verify a
    password for an unknown user, so both 401s take similar time; the task
    did not ask for it.
    Sessions have no expiry (the application's job, per ADR 0098).
    `&f()` (ADR 0217, proposed) appears again.
  - **Acted on afterwards:** both models wrote a helper (`to_buf`,
    `bytes_of`) wrapping `seq_new` plus `append_str` to get bytes from text
    they still needed, as both models did in journey 21 (Haiku's
    `text_body`, Sonnet's copy into a response body); the reference used
    `to_bytes` throughout. ADR 0218 adds
    `std::bytes_from_str(&s)`, which the E0500 `to_bytes` note and the
    E0300 text-for-bytes note now suggest (test
    `bytes_from_str_copies_and_keeps_the_text`). Reviews AX to BB also
    reworked when E0500 says a move came from an earlier loop iteration:
    the move-site dataflow now records the loops a move travelled around,
    counting only loops that contain both the move and the use (ADR 0126
    addendum; probes from five reviews and regression tests).
- **Beta journey 22 (fixing a buggy module against its spec, with `cave
  test`) on 2026-12-11, compiler `aa7ea12`.**
  - **Task:** `addr.cave` (email-address normalization: trimming, case,
    local part and domain label rules, error codes 1 to 5, `domain`,
    `same_mailbox`) with five seeded defects (trailing tab not trimmed,
    local part lowercased, 64-byte labels accepted, trailing hyphen
    accepted, two invalid inputs compared equal), `SPEC.md`, and a test
    file with five tests of which one fails. Fix the module to the spec and
    add tests.
  - **Grader:** 33 held-out `cave test` tests run against the model's
    `addr.cave`; the given module fails 9, the assessor's correct module
    passes 33; also the model's own tests must pass and `SPEC.md` must be
    unchanged.

  | Model | Held-out | Defects found | Own tests | Compiler errors (per its report) |
  |---|---|---|---|---|
  | Sonnet | 33/33 | 5/5 | 20 pass | about 10 × E0315 (`&rep(98, 63)`), E0315 (`len(&d)`), E0100 (`&&` starting a line) |
  | Haiku | 33/33 | 5/5 | 40 pass | 18 × E0315 (`&bb("...")`) |

  - **Borrowing a call's result (`&f()`) is the most frequent error of
    journeys 19 to 22** (Sonnet in 19 and 22, Haiku in 22, the assessor
    in 21): ADR 0217 (proposed, for owner review) sets out the options.
  - **Found by the models, per their reports, and acted on:** the
    reference's "not yet implemented" list read as if `for i in a..b`
    were missing; `append_bytes`'s prose said `&bytes` where std takes
    `&[u8]` (both fixed).
- **Beta journey 21 (`hooks`, from scratch, a signed webhook receiver)
  on 2026-12-11, compiler `cb34838`.**
  - **Task:** `hooks DB SECRET PORTFILE`, using Granite and Quartz (source
    and README given) and the built-in `sqlite`, `digest` and `crypto`.
    `POST /hook` checks, in order, body size (413 over 4096 bytes), an
    `X-Signature: sha256=<hex HMAC-SHA256>` header compared in constant
    time (401), and a JSON event with `id`, `type` and `amount` (0 to
    10^12) (400); it stores the event once (`stored`, or `duplicate` for
    a known id, across restarts). `GET /total/TYPE` and `GET /count`
    report from the database.
  - **Grader:** 37 held-out checks: storing, duplicates (also with other
    fields), a total past i32, seven signature failures (missing, wrong
    key, the key with its LF, uppercase hex, no prefix, truncated, another
    body's signature), 413 before the signature and at 4097 bytes with
    4096 accepted (the 4097 check was added after review AU showed a
    body limit 24 bytes too large passed), 15 invalid events, routing 404/405, a malformed request
    then more service, keep-alive, and persistence across a restart. The
    assessor's reference passes 37/37; mutants that skip the signature or
    the amount bound fail 12 and 5 checks.

  | Model | Held-out | Lines | Compiler errors (per its report) |
  |---|---|---|---|
  | Sonnet | 37/37 | 333 | 2 × E0300 (`&str` for a `&[u8]` helper), E0311 and 2 × E0601 (`Result` without `use std::Result`) |
  | Haiku | 37/37 | 325 | 4 × E0300 (a `str` binding passed without `&`) |

  The assessor's reference hit E0315 (`&to_bytes(id)`) and E0500
  (`to_bytes` moves its argument); both notes pointed at the fix.
  - **Found by the models, per their reports, and acted on:** the
    reference did not say how `crypto::equal` treats different lengths or
    how to compare a `sha256=<hex>` header (added). Haiku saw a 413 arrive
    as a connection reset after `close_conn`; the assessor could not
    reproduce it on loopback (0 of 200 tries, bodies of 5 KB to 200 KB),
    but Granite documents that hazard (ADR 0157), so its README sketch
    now closes with `close_conn_graceful`.
  - **Recorded, not acted on:** Granite applies `max_body` before routing,
    so an oversized body to an unknown path is 413, not 404; chunked
    request bodies are refused (documented); Quartz treats `1e3` and
    `1.0` as not integers.
- **Beta journey 20 (`uptime`, from scratch, HTTP checks with the
  `fetch` package) on 2026-12-11, compiler `0557098`.**
  - **Task:** `uptime CHECKS` reads `NAME URL [TEXT]` lines (TEXT may
    contain spaces), GETs each URL with a 1500 ms total timeout and up to
    3 same-origin redirects, and prints `NAME UP CODE`, `NAME DOWN CODE`,
    `DOWN TEXT`, `DOWN TIMEOUT` or `DOWN ERROR`, then `U up, D down`;
    invalid lines are reported as `line N: invalid` on standard error.
    Exit 0, 1 or 2.
  - **Grader:** 17 held-out checks against a local HTTP server: 2xx with
    and without TEXT, 404/500, a two-hop redirect, a redirect loop (4
    requests, then the 302), a cross-origin redirect never requested, a
    slow response and a stalled body (both TIMEOUT, and each alone takes
    1.2 to 2.6 s, so a longer budget fails: added after review AT showed
    a 3500 ms mutant passed the first 15 checks), a
    9 MiB body and a closed port (ERROR), binary bodies, CRLF, a 32/33-byte
    NAME, comments and blank lines, an empty file, usage and unreadable
    path. The assessor's reference (143 lines) passes 17/17.

  | Model | Held-out | Lines | Compiler errors (per its report) |
  |---|---|---|---|
  | Sonnet | 17/17 | 171 | none |
  | Haiku | 17/17 | 272 | none |

  - **Found by the models, per their reports, and acted on:** the
    `fetch` README's Limits section still said there were no redirects
    or response headers, and `FetchError::BadRequest`'s comment said only
    "out of memory" (both fixed); the reference's heading for
    `bytes_eq_ignore_ascii_case` said `&bytes` where std takes `&[u8]`
    (fixed); the "Reading a whole file" recipe now names
    `read_all_bytes` for a `bytes` path.
  - **Recorded, not acted on:** `fetch` takes the URL as `&str` only, so
    a non-UTF-8 URL must be checked with `try_to_str` first; `Transport`
    does not distinguish a
    refused connection, DNS and TLS (now stated in the README).
  - **Acted on afterwards:** both models wrote a byte search loop because
    `bytes_find_str` takes a `&str` needle; ADR 0216 adds
    `std::bytes_find(input, needle: &[u8], from)`, with the same contract
    (test `bytes_find_execution_and_native`).
- **Beta journey 19 (`mailmerge`, from scratch, SMTP over required
  STARTTLS) on 2026-12-11, compiler `9b6cadd`.**
  - **Task:** `mailmerge PORT CA FROM RECIPIENTS TEMPLATE`, using the
    `smtp` package (its source and README given), sends one personalised
    message per `ADDRESS,NAME` line over required STARTTLS (certificate
    checked against CA for `mail.test`), substituting `{{name}}` and
    `{{address}}`. It prints `SENT ADDRESS`, `FAIL ADDRESS CODE` (the
    reply code, or 0 for connection, TLS or STARTTLS failures) or
    `SKIP N` for an invalid line, and exits 0, 1 or 2.
  - **Grader:** 39 held-out checks against a strict local STARTTLS server
    (envelope commands in cleartext refused and recorded; a second `MAIL`
    in an open transaction is 503; recipients rejected with 550, 451 and
    554): exact delivered messages including dot-stuffing and CRLF, the
    report lines and exit status, 30 recipients in order, a certificate
    from another CA, a hostname mismatch, no STARTTLS, a closed port,
    argument errors with no connection made, and an empty list. The
    assessor's reference (182 lines, one connection per recipient) passes
    39/39; two mutants (reply code dropped, CR kept) each fail a check.

  | Model | Held-out | Lines | Compiler errors (per its report) |
  |---|---|---|---|
  | Sonnet | 39/39 | 219 | 1 × E0315 (`&to_bytes(u)` as an argument) |
  | Haiku | 39/39 | 255 | none |

  - **Found by the models, per their reports, and acted on:**
    - a closed connection was reported as `Timeout` (Sonnet): ADR 0214,
      for owner review, makes it `Transport`;
    - a TLS write to a peer that had gone killed the process with SIGPIPE
      (Haiku, who added `net::ignore_sigpipe()`): every `tls` call that
      may write now blocks and discards SIGPIPE (review AQ found the same
      for `close_tls`).
  - **Reported, not acted on yet:** `err_code` maps every `Protocol(c)`
    to 6, so the reply code needs a `match` (both); the caller must check
    `has_cap(..., "STARTTLS")` before `starttls`, or a server without it
    gives `Protocol(502)` (Sonnet); the message framing drops a CR not
    followed by LF (Haiku, from the source); an envelope address with a
    space is sent as is (Haiku).
  - The journey also showed `smtp` could reach only 127.0.0.1, which
    led to ADRs 0212 and 0213 (below).
- **Connecting to remote servers (ADRs 0212 to 0214), 2026-12-11.**
  - **`net::connect_host_within`** (ADR 0212, std): a connect by name
    bounded by a deadline, `-110` once it passes; the time left is shared
    by the addresses not yet tried, so an unreachable IPv6 address leaves
    time for IPv4. DNS is not bounded. Tests:
    `net_connect_host_within_times_out`,
    `net_connect_host_within_tries_every_address`.
  - **`smtp::connect_plaintext_to` / `connect_implicit_to`** (ADR 0213,
    for owner review): the package could reach only 127.0.0.1; these take
    a host. No MX lookup yet.
  - **`smtp` read errors** (ADR 0214, for owner review): a closed or
    failed read is `Transport`, only a deadline is `Timeout` (found by
    Sonnet in journey 19).
  - Test: `crates/cave-cli/tests/smtp_connect_to.rs`. Review AP accepted
    0212 and 0213; its medium finding (the first address took the whole
    budget) is fixed. Review AQ approved 0214 and the fixes.
  - **`tls` and SIGPIPE** (review AQ for `close_tls`, journey 19's Haiku
    for writes; older than these ADRs): a close-notify or a write to a
    peer that had gone raised SIGPIPE and killed the process (exit 141),
    though the smtp README says to call `close_session` after any failure.
    `tls_close_after_reset_does_not_kill` fails without a fix. The first
    fix blocked and discarded SIGPIPE around every OpenSSL call that may
    write; review AR approved it and measured four extra syscalls per
    call. It is replaced by a socket BIO whose writes use `send(...,
    MSG_NOSIGNAL)` (reads `recv`), attached in place of `SSL_set_fd`, so
    no signal is raised or masked. On 100k 16-byte `send_tls` calls over
    loopback, five runs each: 239 to 254 ms with the guard (85b0683), 107
    to 119 ms with the BIO, matching review AS's 237 to 254 and 114 to 121.
    Review AS found the first BIO never reported end of stream, so an
    unexpected EOF stopped being fatal and a later `send_tls` succeeded;
    the BIO now sets `BIO_FLAGS_IN_EOF` and answers `BIO_CTRL_EOF`, and
    `tls_recv_status_tells_timeout_unclean_close_and_close_notify_apart`
    writes after the -3 and expects -1 (it printed 2 without the fix).
    Every `tls`, `smtp`, `imap` and `granite` test passes.
- **Beta journey 18 (changing existing code: `hits` made persistent) on
  2026-12-11, compiler `b4802db`.**
  - **Task:** each model got a working 147-line `hits` (the journey 16
    HTTP counter service on Granite, from the assessor's reference), the
    language reference and Granite's README, and was asked to:
    - store counts in a SQLite file given as a second argument, so they
      survive a restart, with each count stored before its response;
    - add `DELETE /count/NAME`, answering the old count;
    - report a usage error (exit 2) and an unusable DB (exit 1, before
      the port file is written).
  - **Grader:** 74 held-out checks: all of journey 16's behaviour, deletes,
    a restart on the same DB, a `kill -9` straight after a write followed
    by a restart, and startup errors (directory, non-SQLite file, missing
    parent directory). A reference change (227 lines) passes 74/74.

  | Model | Held-out | Lines | Compiler errors (per its report) |
  |---|---|---|---|
  | Sonnet | 74/74 | 253 | 1 × E0315 (`push(&mut msg, 10)`) |
  | Haiku | 74/74 | 273 | 3 × E0300 (a slice to a `&bytes` parameter), 2 × E0200 (bare `None`, bare `Some`) |

  - **Designs:** both dropped the starter's in-memory map and query the
    database on every request (the reference keeps the map and writes
    through). Sonnet reads the new count back with a `SELECT` after its
    upsert; Haiku uses `RETURNING`.
  - **Diagnostics:** Haiku's three errors already carried notes giving the
    fix. Sonnet's E0315 said only "this expression is not a place". A
    borrow of a sequence passed to `push`, `pop` or `swap` now says the
    builtin takes the sequence itself, with an edit deleting the `&mut`
    (`seq_builtin_given_a_borrow_says_pass_the_sequence`). After review
    AM, `len(&xs)` gets the same treatment when `len` of the bare place
    checks cleanly (`len_given_a_borrow_says_pass_the_value`).
  - **Gaps reported by both:** `sqlite::open` and `sqlite::prepare` take
    `&str`, so a path from `args::get` (bytes) must be converted with
    `std::try_to_str`, which moves it; there is no `_bytes` form as in
    `fs`. The SQLite section did not show `ON CONFLICT ... DO UPDATE` or
    `RETURNING` (both worked, per the reports). ADR 0211 adds
    `sqlite::open_bytes`, `open_existing_bytes` and `open_read_only_bytes`
    (`sqlite_byte_path_openers`), and the reference now notes that SQL
    text goes to SQLite unchanged, with upserts and `RETURNING`, and that
    `prepare` compiles only the first statement. `prepare` still takes
    `&str`: SQL is normally written in the program, so it is text.
- **Beta journey 17 (a two-package Quarry project, from scratch) on
  2026-12-11, compiler `e69c287`.**
  - **Task:** two packages, built with `quarry build` and tested with
    `cave test`:
    - a `durations` library exporting `parse(&bytes) -> i64` (`1h30m` to
      seconds, -1 if invalid) and `format(i64, &mut bytes)` (the canonical
      form);
    - a `durations_test.cave` file with at least five tests;
    - a `tally FILE` app that sums durations per name, reports invalid
      lines by number, and exits 2 on a usage error or 1 on a missing file.

    Each model got the language reference and `docs/quarry-workflow.md`.
  - **Grader:** 16 held-out checks:
    - a clean `quarry build`;
    - `cave test` passing with at least five tests;
    - the library's public API, compiled against a separate harness with
      `--dep`: 183 `parse` cases and 114 `format` cases;
    - 11 app cases.

    A reference project passes 16/16. Writing it, the assessor hit L1
    (`p("1m1h") == 0 - 1`, an `i64` against literal arithmetic typed
    `i32`) and a manifest path written relative to the wrong directory.

  | Model | Held-out | Compiler errors (per its report) | Quarry errors | Tests written |
  |---|---|---|---|---|
  | Sonnet | 16/16 | 3 × E0100 (a line starting with `&&`), 1 × E0315 (`&"literal"`), 1 × E0300 (`&str` to `write_all`) | none | 6 |
  | Haiku | 16/16 | 1 × E0100 (a bare `use durations`), 1 × E0300 (`&str` where `&[u8]` expected) | none | 7 |

  - **Doc fixes:**
    - **Packages:** the reference said Quarry was "separate and later
      (M8)". It now describes `quarry build` and the manifest. The models
      got the corrected text.
    - **Parse signatures:** the `parse_nonnegative_i64` and
      `parse_i64_decimal` sections said `&bytes` where the functions take
      `&[u8]` (Sonnet's report). They now say so, and that a slice works.
    - **Bare `use lib`:** added to the traps table (Haiku's report). The
      compiler's note already gave the fix.
  - **Text and bytes:** across journeys 14 to 17, passing a `&str` where
    `&[u8]` or `&bytes` is expected, or the reverse, was one of the most
    frequent compiler errors: 4 errors, per the models' reports (Sonnet in
    journeys 14, 15 and 17, Haiku in journey 17). The E0300 now carries a
    note naming the text and byte forms and the conversions
    (`text_and_bytes_mismatch_names_the_other_form`):
    - the forms: `write_str` / `write_all`, `append_str` /
      `append_bytes`, `map_put_str`, and the `fs` `_bytes` openers;
    - the conversions: `to_bytes`, and `try_to_str` for an owned buffer.

    A string literal passed as bytes gets the note too.
  - **Claims not borne out:** per its report, Sonnet said there is no way
    to write a string literal to stderr without a `bytes` buffer.
    `fs::write_str(2, "...")` does that, and the reference shows it.
- **Beta journey 16 (`hits`, from scratch, an HTTP counter service on
  Granite) on 2026-12-11, compiler `e69c287`.**
  - **Task:** `hits PORTFILE` serves on loopback:
    - `GET /count/NAME`, `POST /count/NAME` (empty body or 1 to 9 digits)
      and `GET /top`;
    - exact targets (404), 405, 413 over 64 bytes, `text/plain`;
    - keep-alive for at least 20 requests;
    - no client holding up another for over 3 s;
    - 400 or close for a malformed request.

    Each model got the language reference, plus Granite's source and README.
  - **Grader:** 52 held-out checks:
    - routes, bodies and status codes;
    - 20 requests on one connection;
    - a silent client and a half-sent request, each while another client
      is served;
    - four malformed requests;
    - 300 random POSTs, then `/top`;
    - SIGTERM.

    A 144-line reference solution passes 52/52.
  - **Grader correction:** the first grader demanded 25 keep-alive
    requests, more than the task's "at least 20". Haiku capped connections
    at 20, which meets the task, and failed that check and, as a result,
    `/top`. The grader now requires 20. The reference and both models
    were graded again with it.

  | Model | Held-out | Compiler errors (per its report) | Lines | Design (per its report) |
  |---|---|---|---|---|
  | Sonnet | 52/52 | 1 × E0300 (`str` where `&str` needed), 1 × E0100 (a missing `}`) | 302 | one process, `net` epoll, buffering each connection until a request is complete |
  | Haiku | 52/52 | none | 254 | one process, connections served in turn with 1 s deadlines and at most 20 requests each |

  - **Granite documentation gaps:** both models reported points they had
    to work out from the source. (Fixed: a "Serving many clients" section
    in `packages/granite/README.md`.)
    - **Haiku:** what `first` does with the two deadlines.
    - **Sonnet:** the readers block. Its first version, calling a reader
      on each epoll readiness event, let six half-sent requests delay
      another client by 4.9 s. Sonnet also noted that `prefork` workers
      cannot share in-memory state.
  - **Gap:** Granite had no non-blocking "is this request complete?"
    check, so an event loop repeated Granite's framing logic, as Sonnet's
    did. (Proposed, for owner review: ADR 0210,
    `granite::buffered_request_ready`.) Per Haiku's report, its turn-by-turn design lets one
    slow keep-alive client hold the server for up to 20 × 1 s.
- **Beta journey 15 (`todo`, from scratch, a to-do list in SQLite) on
  2026-12-11, compiler `421eaf9`.**
  - **Task:** `todo DB add|done|list [--all]|search|stats`. Ids are never
    reused, text is stored exactly (quotes, `%`, `_`, `\`), search folds
    ASCII case only and treats `%` and `_` literally, a usage error does
    not create DB, and a non-SQLite file or a directory is `cannot open`.
  - **Grader:** 11 held-out checks (six multi-run scenarios, plus DB
    creation and open-failure cases). A 250-line reference solution
    passes 11/11.

  | Model | Held-out | Compiler errors (per its report) | Lines |
  |---|---|---|---|
  | Sonnet | 10/11 | 2 × E0315 (`len(f())`), 2 × E0100 (`else` on a new line), 1 × E0300 (`&str` passed where bytes expected) | 266 |
  | Haiku | 11/11 | 2 × E0315 (`len(argv[i])` of an owning element; it bound `&argv[i]` first) | 367 |

  - **Sonnet's failure:** its search used SQLite's
    `instr(lower(text), lower(?))`. This host's libsqlite3 is built with
    `ENABLE_ICU`, so `lower('CAFÉ')` is `café`, and `search CAFÉ` matched
    `Café`, which the task forbids. Debian 13's SQLite 3.46.1 has no ICU
    and gives `cafÉ`, so the same program would pass there. Per its
    report it had checked that `É` "matched only itself"; on this host
    the grader observed otherwise. Haiku folded case in Cave with
    `std::ascii_lower`. (Fixed: the reference's SQLite section now warns
    that `lower`, `upper` and `LIKE` folding depend on the library build.)
  - **Missing API:** Sonnet found no way to read a new row's id and used
    `SELECT MAX(id)`. (Fixed: ADR 0209, `sqlite::last_insert_rowid`.)
  - **Doc gap:** per Haiku's report, `column_text_into`'s doc comment
    said "see the protocol above", which `--inspect` does not show. (Fixed:
    the four `*_len`/`*_into` doc comments now stand alone.)
  - **Claims not borne out:** per its report, Sonnet said a `str` cannot
    be indexed, and that the reference lists `len(f())` only for
    builtins. Indexing a `str` gives a byte (only slicing is refused, as
    documented), and the `len` row names `len(f())` as `E0315`.
  - **Both models** chose `todo: no item 7` for `done 007`, the reading
    the task intends.
  - **`else` on the next line:** Sonnet hit E0100 twice for `}` then
    `else` on the next line, per its report. The note already gave the
    rule. Now the `}` is labelled, and `check --json` carries a certified
    edit that joins the lines when only whitespace lies between them
    (`else_on_the_next_line_gets_a_join_edit`).
- **Beta journey 14 (`dedup`, from scratch, email deduplication) on
  2026-12-11, compiler `5b0c54a`.**
  - **Task:** validate and normalise email addresses (local part and
    domain label rules, domain lowercased), write the distinct ones to OUT
    in first-seen order, and print per-domain counts. The counts are
    sorted by count descending, then domain, followed by totals.
  - **Grader:** 14 held-out cases, covering validity limits, CRLF, ties,
    20,000 random lines, 500,000 lines under 10 s, argument errors, an
    unwritable OUT and truncation. A 161-line reference solution passes
    14/14.

  | Model | Held-out | Compiler errors (per its report) | Lines |
  |---|---|---|---|
  | Sonnet | 14/14 | 3 × E0300 (a `str` variable passed as `&str` twice; `&bytes` passed as a `&str` path) | 156 |
  | Haiku | 14/14 | none | 213 |

  - **Shared gap:** both models reported, independently, that an OUT path
    that is not UTF-8 cannot be created. `fs` read raw byte paths but
    could not write them. (Fixed: ADR 0208,
    `fs::create_or_truncate_bytes`, `create_file_bytes`,
    `open_append_bytes`.)
  - **What worked without errors:** both used `ByteMap`, `index_order`
    and the stable sorts by key as the reference shows. Haiku: "its
    statements about `args::get`, `fs::read_all_bytes`, `ByteMap` and
    sorting matched the behaviour I observed".
- **Beta journey 13 (`jcsv`, from scratch, JSON lines to CSV) on
  2026-12-11, compiler `036d5e4`.**
  - **Task:** select columns from JSON-lines records into CSV. A line is
    valid only if the whole line is strict JSON: every string valid at any
    depth, distinct top-level names compared after decoding, depth at most
    64, and each selected member a string, finite number, boolean or null.
    Numbers use the shortest round-trip form; CSV quoting follows the usual
    rules.
  - **Grader:** 23 held-out cases against a Python model, covering
    validity, depth, 3,000 random doubles, 1,500 random strings, 100,000
    records and argument errors.
    - A 128-line reference solution using `quartz::parse` passes 23/23.
    - The same program built against the Quartz before ADR 0206 fails the
      validity case, so the grader does detect lenient strings.

  | Model | Held-out | Compiler errors (per its report) | Lines | Used `quartz::parse` |
  |---|---|---|---|---|
  | Sonnet | 23/23 | 1 × E0315 (`len(names[i])` on an owning element) | 178 | yes |
  | Haiku | 23/23 | E0010 + E0300 (`1e20`, in a probe), 1 × E0315 (call result borrowed) | 263 | yes |

  - **Validation:** after ADRs 0204–0206, both models validated each line
    with `quartz::parse` (per their reports), where in journey 12 they
    wrote their own validators (559 and 832 lines). Sonnet's reason: it
    "already does the validation the task asks for".
  - **Gap reported by Haiku:** Quartz has no accessor for a member's
    kind, so telling an array or object apart takes three lookups
    (`get_literal`, `lookup_f64`, `lookup_str`). Sonnet's source chains
    the same three. (Fixed: ADR 0207, `quartz::kind`.)
  - **`len(names[i])`:** the E0315 Sonnet hit now carries a note with the
    borrow to write, `let r = &names[i]`, then `len(r)`. The note appears
    only when the base and index check cleanly (3c03e24, review AF).
  - **Repeat error:** Haiku hit `1e20` (E0010) again, which is the open
    owner question about exponent literals.
- **Beta journey 12 (`jstat`, from scratch, JSON + SQLite + floats) on
  2026-12-11, compiler `60d384b`.**
  - **Task:** ingest JSON-lines records into SQLite (validity rules for
    `host`/`ms`/`ok`, accumulating across runs), and report per host as
    JSON lines (count, mean in ingest order, max, failures), with numbers
    in the shortest round-trip form. Quartz and SQLite were provided.
  - **Grader:** 14 held-out cases against a Python model. A sum in ingest
    order is told apart from SQLite's compensated `AVG` (0.25 against 0.5).
    The cases include 50,000 records, UTF-8 host order, and number-format
    boundaries. A reference solution using `quartz::parse`, `lookup_str`,
    `lookup_f64` and `append_json_f64` (216 lines) passes 14/14.

  | Model | Held-out | Compiler errors (per its report) | Lines |
  |---|---|---|---|
  | Sonnet | 14/14 | 1 × E0503 (`js.value` moved out of a struct) | 559 |
  | Haiku | 14/14 | 2 × E0010 (`1e21`), 2 follow-on E0300, 1 × E0315 (`&":memory:"`) | 832 |

  - **Both wrote their own strict JSON validator instead of using
    `quartz::parse`** (per their reports), because `parse` rejects input
    that RFC 8259 allows:
    - top-level keys with escapes (`EscapedKey`), such as `"h\u006fst"`
      (fixed: ADR 0204, for owner review, decodes them strictly);
    - integers of 19 or more digits (`Overflow`; fixed: ADR 0205, for owner
      review, parses them);
    - nesting past 64 (`TooDeep`).

    Getting the bytes out of a `JsonString` needs a copy (E0503), which
    Sonnet also hit.
  - Haiku stored `ms` as text to keep `-0.0`, which a `REAL` column loses
    (as the reference says). Sonnet added a sign column.
  - **The task's own gaps** (both reported them): a mean that overflows to
    `inf` has no JSON form, and the sum's starting value (`0.0`, so a lone
    `-0` has mean `0.0`) was not stated.
  - The reference solution (the 216-line one above) hit `fs::write_all(2, &s)` with a `&str`
    (E0300; `fs::write_str` exists) and `for c in &s` over a `str`
    (E0315).
- **Beta journey 11 (`stats`, from scratch, floats and math) on
  2026-12-11, compiler `d58e125`.**
  - **Task:** count, mean, population standard deviation, min, max, median
    and nearest-rank p95 (`%.3f`) of the valid samples in a file.
  - **Grader:** 14 held-out cases against a Python model, including
    200,000 samples.

  | Model | Held-out | Compiler errors (per its report) | Compiler runs (per its report) |
  |---|---|---|---|
  | Sonnet | 14/14 | none | 1 |
  | Haiku | 14/14 | none | 1 |

  - Both used `std::sqrt`, `std::ceil`, `std::parse_f64` and
    `std::append_f64_fixed` unprompted.
  - Both wrote their own heapsort, because `std` had no `f64` sort.
    ADR 0199 adds one, plus `fmin`/`fmax`, which Haiku also missed.
  - Haiku reported that `parse_f64` accepts `+`, exponents and inf/nan.
    The first two are true. `inf` and `nan` are rejected: review U observed
    `inf`, `-inf`, `nan` and `Infinity` all returning `None`, and
    `std_append_f64_and_parse_f64` covers `nan`.
- **E0010 (ADR 0198, for owner review).** A number followed directly by
  a letter is an error. Before, `let a = 1e3` type-checked as `let a = 1`
  followed by the statement `e3`, and `0x10` as `0` followed by `x10`
  (review Q). Fixes are given where certain: `16` for `0x10`, `1.0e3`.
  Test: `a_number_glued_to_a_letter_is_rejected`. Two statements on one
  line without `;` are still accepted; that is an open question for the
  owner.
- **Beta journey 10 (`rates`, from scratch, floats) on 2026-12-11,
  compiler `bc5ecf0`.**
  - **Task:** per-domain delivery rate (`%.1f`) and mean latency (`%.2f`)
    from `DOMAIN<TAB>STATUS<TAB>MILLIS` lines, with strict number syntax
    and skipped-line counting.
  - **Grader:** 10 held-out cases against a Python model, including
    150,000 lines over about 25,000 domains and halfway-rounding cases.

  | Model | Held-out | Compiler errors (per its report) | Compiler runs (per its report) |
  |---|---|---|---|
  | Sonnet | 10/10 | none | 2 (1 `--inspect`) |
  | Haiku | 10/10 | 1 × E0315 (`s[i].f`, L2) | 5 (3 `--inspect`) |

  - Both used `std::parse_f64` and `std::append_f64_fixed` unprompted.
  - Reported gaps:
    - the "not yet implemented" list still said floats (fixed);
    - `append_f64_fixed` fell back to the shortest form from 1e21, unlike
      `%.Nf` (Haiku; fixed, now exact);
    - the reference has no index of `std` functions (Sonnet; both used
      `--inspect std` instead);
    - `fs::read_all_bytes` is easy to miss.
- **`f64` (ADR 0195, for owner review).** IEEE-754 binary64:
  - float literals (`1.5`, `1.0e-7`; E0009 when too large);
  - `+ - * /`, unary `-`, and IEEE comparisons;
  - `as` to and from the integers: float to integer truncates, and traps
    on NaN or out of range;
  - `print`, using the shortest round-trip form;
  - works in struct fields, arrays, sequences and generics;
  - no implicit int/float mixing; the note on `x * 2` says to write `2.0`;
  - a program's own type named `f64` keeps its meaning;
  - no fused multiply-add (`-ffp-contract=off`, plus the clang pragma).

  Tests:
  - `f64_arithmetic_comparison_conversion_and_printing` (C, interpreter,
    ASan/UBSan);
  - `f64_printing_round_trips_and_agrees_with_the_interpreter`;
  - `f64_to_integer_conversion_traps_out_of_range`;
  - `f64_mistakes_get_certain_fixes`;
  - `f64_keeps_the_meaning_of_existing_programs`.

  Text (ADR 0196): `std::append_f64`, `std::append_f64_fixed` (`%.Nf`)
  and `std::parse_f64`. Test:
  `std_append_f64_and_parse_f64`, run in C, in the interpreter with `std`,
  and under ASan/UBSan. Also `std_append_f64_fixed_rounds_like_c`.
  Math (ADR 0197, for owner review): `std::sqrt`, `fabs`, `trunc`,
  `floor`, `ceil`, `round`, with C's names and IEEE results. Five are
  written in Cave. Test: `std_math_functions_match_ieee`, bit-exact against
  Rust's `f64` methods, in C, the interpreter and ASan/UBSan.
  Sorting (ADR 0199): `std::sort_f64`, `std::sort_order_by_f64` (stable,
  NaN last), and `std::fmin`/`fmax`. Tests:
  `std_f64_sorts_are_stable_with_nan_last`, `std_fmin_fmax`.
  Not yet: `pow`, `exp`, `log`, trigonometry, `f32` (libm's can be
  declared `extern "C"` and linked with `--link -lm`).
  - **FFI (ADR 0200, for owner review):** `f64` crosses `extern "C"` as
    `double`. Test: `ffi_f64_crosses_as_double` (C fixture, ASan/UBSan).
  - **SQLite (ADR 0201):** `sqlite::bind_f64` and `column_f64`; a lost
    row stops the program, as for `column_int`. A `REAL` column stores
    `-0.0` as `0.0` (review W). Tests: `f64_columns_round_trip`,
    `f64_negative_zero_in_typed_columns`, and
    `column_int_rejects_a_lost_row` (now also for `column_f64`).
  - **JSON (ADR 0202):** `quartz::lookup_f64` (`Value`, `Missing`,
    `Other`, `TooLarge`) and `quartz::append_json_f64` (refuses NaN and
    infinities). Tests: `json_f64_round_trips_through_quartz_and_python`,
    `json_lookup_f64_kinds`. Review X: 1,760 numbers bit-exact against
    Python, and 300,014 writer outputs all valid JSON.
  - **JSON strings (ADR 0203):** `quartz::lookup_str` returns a top-level
    string member's strictly decoded text, or `Missing`, `Other` or
    `Invalid(offset)` (since ADR 0206 not produced from a parsed `Doc`).
    Test: `json_lookup_str_matches_python` (400 strings against Python). Quartz's duplicate-key check now sorts, so 100,000
    members take 0.25 s instead of 66 s, with identical results (review Y:
    33,500 documents).
  - **Strict JSON strings (ADR 0206, for owner review):** `quartz::parse`
    checks every string, nested ones included, and rejects a bad one as
    `Syntax` at the offending byte; with ADRs 0204 (escaped names decoded)
    and 0205 (long integers parse), a successful `parse` now means the
    document is JSON within Quartz's limits (depth 64, distinct top-level
    names, no unpaired surrogates). Review AD: 3,000 fuzzed documents, 0
    mismatches against a strict model; 3,075 error offsets match an
    independent scanner.
  - **JSON kinds (ADR 0207):** `quartz::kind` gives a top-level member's
    kind (`Missing`/`Null`/`Bool(b)`/`Number`/`String`/`Array`/`Object`)
    in one lookup. Test: `json_kind_matches_python` (300 documents). Review
    AE: 800 differential documents, other lookups unchanged.
  - **Interpreter speed:** `len`, indexing and slice reads borrow instead
    of copying, and slices are shared. A 5,000-element `sort_f64` takes
    0.23 s, down from 11.3 s, with identical output (review V).
- **Debian 13 fresh-checkout suite (2026-12-11).** A git bundle of
  `f5a1dfd` cloned on the LAN Debian 13 box (cargo 1.100.0, gcc 14.2,
  SQLite 3.46.1, `/bin/sh` = dash): 1128 passed, 3 failed. Fixed in
  `ff07b44`: `sqlite::clear_bindings` on a comment-only (NULL) statement
  crashed on a SQLite built without `SQLITE_ENABLE_API_ARMOR` (Debian's; the
  Gentoo build has it), so the shim now returns SQLITE_MISUSE on every
  build (review N corrected the commit's version claim), and two tests
  assumed bash as `sh`. At `ff07b44` on the same box: **1131 passed, 0
  failed, 1 ignored**.
- **Granite `path_is` and `has_query`.** `path_is(&req, "/x")` compares
  the target's path (before the first `?`) exactly; `has_query(&req)` says
  whether there is a `?`. Both journey-8 models hand-matched
  `/records.tsv` because exact routes include the query (per their
  reports). Test: `granite_path.rs` over real requests.
- **A slice can be sliced (ADR 0194, for owner review).** `s[i:j]`,
  `s[i:]`, `s[:j]` on a `&[u8]` value: new IR instruction `SliceSub`
  (interpreter, C, verifier), checked against the slice's length; the
  result carries the source's loans through value taint. Test:
  `a_slice_can_be_sliced` (interpreter parity, ASan/UBSan, trap, E0402,
  generic E0414).
- **`use` of a module alone is explained.** `use fs` is one E0100 at the
  module name (not the next line) with a note giving `use fs::name` and the
  qualified call `fs::name(...)`; `use std::fs` is E0602 with a note that
  `fs` is a built-in module. Test: `use_of_a_module_alone_says_how_to_import`.
- **SQLite opens that never create (ADR 0193, std only).**
  `sqlite::open_existing` (read-write) and `sqlite::open_read_only` use
  `sqlite3_open_v2` without `SQLITE_OPEN_CREATE`: a missing file is
  `Err(SqlError::Open(14))` and is not created; a read-only write returns 8.
  Test: `open_existing_and_read_only_never_create`.
- **Stable sorts by key (ADR 0192, std only).** `std::index_order`,
  `sort_order_by_i64` and `sort_order_by_bytes` reorder an index sequence
  by parallel keys, ascending or descending, stably; every index is
  bounds-checked. Test: `stable_order_sorts_by_key` (with ASan/UBSan).
- **Borrow check time (ADR 0187 amendment).** Holders are per-slot shared
  sets with live-loan counts. 400 distinct buffers copied in a cycle: 45 s
  to 0.40 s; 800: 2.6 s (was over 300 s). Diagnostics are byte-identical
  on 227 probe programs (review K: also on 38,216 more). **Still about
  cubic** for loops that move slices back one variable per iteration
  (review K: 400 such `match`es take 167 s); see the ADR 0187 amendment.
- **ADR 0187 review-H fix.** A store through a reborrow, field or element
  reference of a reference parameter is E0414 (escapes to the caller);
  two of the routes predate ADR 0187. Test:
  `stores_through_derived_references_of_a_parameter_escape`.
- **ADR 0187 review-G fixes.** A borrow made in a function never leaves it
  (E0414 at the return): closes generic-instance escapes of slices, two of
  which predate ADR 0187. Known cost: N distinct buffers copied in a cycle
  check in O(N^3) (400 buffers: 45 s). `cave test` shows a final line longer
  than 64 KiB. Tests: `a_borrow_never_leaves_the_function_that_made_it`,
  `cave_test_shows_a_long_last_line`.
- **ADR 0187 review-F fixes.** A call storing a slice through a `&mut`
  argument (heap use-after-free) is E0414; reads through a reference no
  longer carry the reference's own loan (false E0414s fixed); match
  temporaries end on early exits (false E0402s fixed); holders indexed by
  slot and coalesced by loan class (an 800-copy chain: 51 s to 0.43 s).
  Test: `loan_holders_follow_calls_and_references`.
- **For-loop mistakes are one error with the fix** (ADR 0186 follow-up):
  `range(n)`, `.iter()`, `.iter_mut()`, `for (i, x) in` / `for i, x in`,
  and `print(x)` of a `&`/`&mut` number (`print(*x)`; was E0405 + E0303).
  `for x in nope` reported nothing (the trial check's errors were dropped);
  it is now E0200. Test: `for_each_mistakes_are_one_error_with_the_fix`.
- **`std::map_remove` / `map_remove_str`.** Backward-shift deletion in the
  linear-probing index, then swap-remove of the entry (the last entry takes
  the removed index); the key and value are dropped. Test:
  `std_map_remove_matches_a_model` (20,000 random operations against a
  model; owning values clean under ASan/LSan).
- **`cave test` output is bounded** (ADR 0179 amendment): the last 64 KiB
  of each stream of a failing test, from a line start, with a count of what
  was dropped. Test: `cave_test_shows_only_the_tail_of_a_loud_failure`.
- **Getting-started refreshed.** `docs/release/getting-started-cli.md` said
  0.1 had no `for`/`break`/`continue` and did not mention `cave test`; the
  `lines` tool now uses `for b in data` and a range loop, carries two
  `test_` functions, and the page shows `cave test`'s real output
  (`getting_started_cli_tool_works_as_documented` runs it). Known
  limitations updated for `for x in xs` and `std::Map<V>`.
- **`for x in xs` (ADR 0186, for owner review).** Rewritten in sema to a
  range loop over a borrow of the sequence; copy, `&` and `&mut` forms;
  E0300/E0315 for a non-sequence or owning elements by copy. Eval task
  `repair-for-loop` retired (now valid), replaced by `repair-for-each-mutate`.
  Tests: `for_each_visits_elements`, `for_loop_errors_are_specific`.
- **Interpreter writes through sequence-element references.** The reference
  interpreter dropped writes through `&mut s[i]` (its `nav_write` skipped
  sequences), so it disagreed with C; found by ADR 0186's tests. Test:
  `interpreter_writes_through_sequence_element_references`.
- **Loan holders (ADR 0187, soundness).** Review E found that a byte slice
  assigned or copied into an outer `var` (directly, via another binding, or
  inside an inferred generic enum) outlived its buffer (heap use-after-free
  under ASan). The borrow checker now tracks which slots hold each loan;
  a buffer dying while a named binding holds a loan on it is E0414. Match
  temporaries now end at the match join. Test:
  `a_slice_never_outlives_its_buffer`.
- **`print` of a `bool` (ADR 0185, for owner review).** Test:
  `print_prints_a_bool`.
- **Second-review fixes (generics, trees).** A byte slice never stands for
  a type parameter or struct type argument, nor does an explicit reference
  type argument (`id::<&i32>`; it predates ADR 0182); each was a heap
  use-after-free. A generic signature that nests a reference is reported at
  its declaration. A struct field or enum payload that is an array of an
  owning struct is E0506 (the C build failed). Drop depth of recursive
  structures is documented. Tests:
  `slices_and_explicit_type_arguments_never_stand_for_a_reference`,
  `an_array_field_of_an_owning_struct_is_one_error`.
- **`std::Map<V>` and inference from the expected type (ADR 0184, for owner
  review).** Unbound type parameters come from the expected type; integer
  literals adapt to a bare `T`. Tests:
  `generic_inference_uses_the_expected_type_and_literals_adapt`,
  `std_map_holds_any_value_type`.
- **`print(m)` for a `&mut str`/`&mut bytes` reborrows** (ADR 0180 at a
  builtin; it was E0405 whose `*m` advice failed). E0303's note names the
  variable or says to bind a computed value. Test:
  `print_reborrows_mut_text_and_names_the_fix`.
- **Calling `main` is E0325.** It passed `check` and the C build failed.
  Test: `calling_main_is_one_error`.
- **A generic reference return is E0412 even uncalled.** An uncalled
  template is never instantiated, so `fn keep<T>(a: &mut T) -> &mut T`
  passed `check`. Test:
  `a_generic_reference_return_is_one_error_even_uncalled`.
- **`cave test` is not held open by a forked child** (review of ADR 0179):
  processes carrying the test's environment token are killed when it
  ends (a process group broke Ctrl-C). Tests:
  `cave_test_is_not_held_open_by_a_forked_child`,
  `interrupting_cave_test_stops_the_running_test`.
- **Recursive structs through sequences (ADR 0183, for owner review).**
  Trees build and run (ASan clean, both placements); E0313 is by-value
  only. Test: `recursive_structs_through_a_sequence_are_trees`.
- **Generic structs (ADR 0182, for owner review).** Plus `&T`/`&mut T`
  parameters on generic functions. Tests:
  `generic_structs_are_instantiated_per_type`,
  `generic_functions_take_references`.
  Review fixes (ADR 0182 amendment): a type parameter is never inferred as a
  reference (E0407; was a use-after-free), the literal inference trial no
  longer hides an instance's only error, and polymorphic generic-enum
  recursion is one E0707 instead of a compiler stack overflow. Tests:
  `a_type_parameter_is_never_inferred_as_a_reference`,
  `runaway_generic_instances_are_one_error`.
- **Recursive types are one E0313, not a crash.** A struct or enum holding
  itself through a sequence overflowed the compiler's stack in `cave build`
  (check said ok), and `enum L { Cons(L), Nil }` was accepted by `check`.
  Both are now E0313 at the declaration; recursion through a sequence is
  "not supported yet" (lifted by ADR 0183). Test:
  `recursive_types_are_one_error_not_a_crash`.
- **Drop flags (ADR 0181, for owner review).** `DropIf` IR instruction;
  `E0505` retired. Tests: `conditional_moves_get_a_drop_flag` (ASan, both
  placements), `drop_if_flag_and_place_are_verified`.

## Beta 0.1 readiness (2026-12-10)

- **Owner decisions (2026-12-10):** D1 prebuilt Linux x86-64 archive built
  on Debian 13; D2 ADR 0169's compatibility section as drafted; D3 MIT OR
  Apache-2.0. The owner approved adding `LICENSE-MIT` and `LICENSE-APACHE`. L3
  settled before beta.1; L1 and L2 favoured for a later beta.
- **Fresh archive rehearsal at `f7e4ef9`.** A Debian 13 x86-64 build
  container produced the `0.0.1` archive. On a new Debian 13 slim
  filesystem, the documented prerequisite install, archive self-check,
  CLI and SQLite success/error cases, pinned Quartz rebuild and Records
  restart/backup smoke all passed. The readiness report records the image
  digest, archive checksum and outputs. The larger AI journey and the
  versioned release-candidate checks remain.
- **ADR 0170, L3 implemented:** inside a generic function or enum, a type
  parameter wins over a struct or enum of the same name. E0205 is a
  warning at the parameter, Cave's first non-fatal diagnostic: the program
  still checks, builds and runs, and `check --json` counts only errors in
  `ok`/`errors`. The owner's migration example,
  `first::<i32>(T { v: 7 })`, compiled before (the type argument was
  ignored) and is now E0300. Enum variant paths `T::V` through the
  parameter's name are E0702 (review of `dac8012` found them still
  resolving to the enum). Inferred calls such as `first(T { v: 8 })`, E0705
  before, now compile. ADR 0170 lists each case, checked on both
  compilers. No tracked `.cave` file triggers E0205. Test:
  `a_type_parameter_wins_over_a_struct_of_the_same_name`.
- **Version identity (plan step 2):** `cave --version` names the commit
  (`cave 0.0.1 (commit dac80122cac2)`; `CAVE_BUILD_COMMIT` overrides it
  for an exported tree, else `unknown`), via a dependency-free
  `crates/cave-cli/build.rs`. `quarry --version`/`-V`/`version` prints
  `quarry 0.0.1`. The number moves to `0.1.0-beta.1` in the release
  commit. Test: `cave_and_quarry_report_one_toolchain_version`.
- **Release archive (plan step 3, D1):** `tools/release/build-archive.sh
  <new-dir>` builds `cave-<version>-linux-<arch>.tar.gz` and `.sha256`
  (compiler, Quarry, Quartz and Fetch sources, examples, docs,
  `docs/release/INSTALL.md`, `BUILD-INFO`, `MANIFEST.sha256`,
  `check-install.sh`). Two builds give the same sha256; the unpacked tree
  passes `check-install.sh` after a move, and a changed file fails it.
  Every `INSTALL.md` command was run from an unpacked archive on the
  development host. Not yet built on the Debian 13 reference machine.
  `BUILD-INFO` says "licence files: none (ADR 0169 release gate 5 is not
  met)" until LICENSE files exist. Test:
  `release_archive_is_reproducible_and_checks_itself`.
- **Review of `9d29546` (Low):** `build.rs` now watches only files that
  exist, and `packed-refs` in the common git directory, so a linked
  worktree or a packed ref no longer rebuilds `cave-cli` on every cargo
  run. It reports `unknown` when the enclosing repository does not track
  its own `build.rs` (a tree unpacked inside another repository). Inside a
  generic item whose parameter hides an enum `E`, `m::E::V` keeps E0100
  but drops the ADR 0132 note advising `E::V`.
- **Archive built on the reference machine:** `745b509` on Debian 13
  (gcc 14.2.0, rustc 1.100.0): the build took 15 s, sha256
  `04c3e13d2298…`, and the unpacked archive's `check-install.sh` printed
  `OK`. That machine already had the build prerequisites.
- **Review of `9a6f8bc`:** `build.rs` watches the directory holding the
  branch ref (the nearest that exists), so a commit after `git pack-refs`
  no longer leaves `cave --version` naming an old commit; tests
  `build_commit.rs` (fails on `9a6f8bc`'s script). The archive script
  ships only tracked files from Cave's own checkout, so an untracked
  example no longer ships under a clean commit, and a tree exported into
  another repository reports `source: unknown` (both checked by hand).
  `check-install.sh` now checks `fib` prints 55.
- **Reference examples:** two complete programs in
  `docs/ai/language-reference.md` did not compile: the `args` example
  (E0505, `to_str` inside an `if` moves on one path; now uses
  `std::try_to_str` on every path, with a sentence on why) and the
  references example (no `struct Point`). New test
  `every_reference_program_type_checks` checks all 28 blocks with a `main`
  (multi-file blocks split at `// name.cave`).
- **Conformance fix (release-note item):** `Option::Some::<bool>(1)`
  compiled, with the type argument dropped, building an `Option<i32>`.
  Type arguments on a variant construction are now E0100 with a note to
  annotate the binding; the reference already listed turbofish on
  construction as unsupported. No `.cave` file or test in the repository
  used the form. Test:
  `type_arguments_on_a_variant_are_rejected_not_ignored`.
- **Review of `82e8501` (Low):** known-limitations lists every `cave`
  command and the omitted reference items (checked: each is a compile
  error); the reference's "not implemented" list no longer says Quarry
  itself is missing. `build.rs` never watches above `refs`;
  `build_commit.rs` runs git with hooks disabled.
- **Safety fix (review of `957b881`, pre-existing):** an array literal
  whose element type was inferred skipped E0506, so `[Option::Some(t)]`,
  `[O { name: t }]` (an owning struct), `[Option::Some(t); 2]` and nested
  forms compiled and leaked their owned strings under ASan; the repeat
  form made two owners of one string. They are now E0506, as the annotated
  `[T; N]` already was, with a note to use a sequence. Copyable elements
  are unaffected. Test: `an_inferred_array_literal_cannot_own_its_elements`.
- **Conformance fix (review of `957b881`, pre-existing):** type arguments
  on a builtin (`print`, `seq_new`, `push`, `pop`, `len`, `is_utf8`,
  `to_str`, `to_bytes`, `file_adopt`, `file_release`) were dropped, so
  `let s: [i32] = seq_new::<bool>()` built an `[i32]`. They are E0707
  "builtin `seq_new` is not generic and takes no type arguments", with an
  annotate-the-binding note for `seq_new`. Test:
  `type_arguments_on_a_builtin_are_rejected_not_ignored`.
- **Safety fix, use-after-free (review of `e7f3a7e`, pre-existing):** an
  array literal copied an owning `str` or `bytes` element without moving
  it. `let a = [t]` left `t` usable; once `take(t)` freed it, reading
  `a[0]` was a heap use-after-free under ASan (also for `bytes`, across a
  block, and back to `c4c02dc`); `[t, t]` and `[t; 2]` aliased one buffer.
  An inferred array literal with any move-only element became E0506
  (`233c28d`), at first with an exception for literals made only of string
  literals; L4 below removed that exception in `f7e4ef9`. Moving an element
  out of such a table by value (`let x = names[0]`) was an IR-verifier
  internal error and became E0503; since L4 no source program reaches that
  path, because the table itself is rejected. A rejected literal
  is an error value, so its later uses do not cascade. Test:
  `an_array_literal_cannot_alias_an_owned_buffer`.
- **Review of `233c28d` (pre-existing):** `Option::Some(["x", "y"])`
  passed `check` and failed in the C compiler (no drop glue for
  `[str; 2]`), breaking "check never says ok for a program build stops
  on". An array of owning elements as an enum type argument is now E0506.
  The same gap through an inferred generic (`inseq<T>` pushing its
  argument into a `[T]`, review of `c35212f`) is closed where every
  generic call binds its type parameters: an array of owning elements as a
  type argument is one E0506 at the call, so `id(["a", "b"])` is rejected
  too. Since L4 (`f7e4ef9`) both guards are backstops that no source
  program reaches: every way to write such an array is rejected first, by
  the literal rule or when an annotated type is resolved. Their tests,
  `an_owning_array_cannot_be_an_enum_payload` and
  `an_owning_array_cannot_be_a_generic_type_argument`, now exercise the
  literal rule (review of `6082666`).
- **L4 decided for beta.1:** Inferred fixed tables of string literals now
  receive E0506 (ADR 0038's array-element rule). Their buffers previously
  leaked on each evaluation. Use an owning `[str]` sequence and borrow
  its entries. The Granite and Quartz fixtures use this rewrite.
- **Release notes drafted:** `docs/release/RELEASE-NOTES.md`, shipped in
  the archive as `RELEASE-NOTES.md`: scope, install, contents, the two
  compatibility notes (ADR 0170; variant type arguments), the journey
  evidence, and to-do items for the fresh-machine rehearsal and the
  licence files.
- **Getting started:** `docs/release/getting-started-cli.md`, a complete
  `lines FILE...` tool with usage, error and exit-status handling, shipped
  in the archive. Writing it hit the same E0505; test
  `getting_started_cli_tool_works_as_documented` builds the page's program
  and checks the outputs the page states.
- **Archive rehearsal at `e7f3a7e` on the Debian 13 machine:** the archive
  built (sha256 `e4d255352a7d…`), `check-install.sh` printed OK, and from
  the unpacked archive the getting-started `lines` tool (extracted from
  the page) printed `3 three.txt` / `76 lines.cave` and reported the
  missing file, and the pinning page's vendored-Quartz project built with
  `quarry build` and printed `"Tom & Jerry"`. The machine already had the
  prerequisites, so this is not the fresh-machine step 5.
- **Beta docs (plan step 4):** `docs/release/known-limitations.md` and
  `docs/release/pinning.md`, both shipped in the archive. The pinning
  example (a vendored Quartz with `quarry build`) was run from an unpacked
  archive; a copy rebuilt in another directory was byte-identical.

- **E0408 through a shared reference:** `&mut s[0]` with `s: &[P]` said
  to "declare the sequence with `var`", which a parameter cannot use. The
  note now names the reference: "reached through a shared reference
  `&[P]`; a `&mut [P]` reference is required", as `pop` already did.
  Found in review. Test:
  `mut_element_ref_through_shared_ref_names_the_reference`.
- **E0315 conformance fix (L2 write-up):** the message for reaching inside
  a sequence element no longer says the element "cannot be borrowed". It
  now reads "a sequence element cannot be projected in place (`s[i].f`,
  `s[i][j]`); borrow it first with `let r = &s[i]` …". For an owning
  element it reads "an owning sequence element cannot be projected or used
  in place; …". The rule itself is unchanged. Test:
  `sequence_element_projection_message_allows_the_borrow`.

- **Proposed:** ADR 0169, a release contract for a developer beta: CLI
  tools, local automation and small data-driven apps on Linux x86-64.
  D1–D3 decided 2026-12-10 (above).
- **Assessment:** `docs/release/beta-0.1-readiness.md`. Four journeys were
  run at `98724bd` on the Debian 13 reference machine. All four pass:
  - install from source, then the dashboard demo;
  - Records packaged, restarted and backed up, plus 52 `records_app` tests;
  - a separate repository consuming a commit-pinned Quarry package, with
    a byte-identical rebuild;
  - a CLI feature change by Haiku and by Sonnet, each 15/15 on a held-out
    grader.
- **Blockers at the initial `98724bd` assessment:**
  1. no release archive or version identity;
  2. no licence files;
  3. no compatibility policy;
  4. no truly fresh-machine rehearsal;
  5. no getting-started page for a CLI tool;
  6. undocumented pinning.
- **Three language questions** are written up with minimal programs.
  - L1 (literal arithmetic) and L2 (sequence element fields) conform to
    the adopted rules. L3 (a type parameter named like a type) is
    unspecified.
  - One conformance bug was found: E0315 says a sequence element "cannot
    be borrowed", but borrowing it is allowed.

## Concurrent line server evaluation; epoll in the reference (2026-12-09)

- **Evaluation:** Haiku and Sonnet each wrote `linehub`, a one-thread
  epoll line server with per-connection idle timers and `COUNT`, at
  compiler 259be82. **Done-when met by both:** each matched all 26 lines
  of the held-out grader's output, on two runs each. Four broken
  variants fail the grader.
- **Reference:** both agents found no epoll example in it. It now has
  "Serving many connections with epoll", whose example the test suite
  runs (`reference_epoll_example_runs`).
- **A function used as a value is E0315, not "undefined":** `let f = add`
  said "undefined name `add`" although `add` exists. The linker now
  records bare names that name a function in scope (the module's own, or
  one imported with `use`), and the checker reports E0315 "is a function
  and cannot be used as a value or place", with a note to call it. A
  local of that name still wins. Test:
  `a_function_used_as_a_value_is_named_as_a_function`. Foreign-syntax
  refinement (ADR 0094) also anchors on this E0315, so a file that
  declares `fn elif` still gets "Cave has no `elif`"
  (`elif_repair_is_offered_only_when_certain`). Not changed: a
  qualified `lib::add` used as a value says "unknown enum `lib`" (E0601).
- **A declaration that fails to parse still reports a duplicate name:**
  `fn total(a: i32, b)` next to a valid `fn total` gave only the parse
  error, so E0201 appeared only on the next attempt. Now E0201 is reported
  as well, at the later name, in either order and between two failed
  declarations (functions with externs, structs with enums). A body-only
  parse error is not a failed declaration. Test:
  `a_failed_declaration_still_reports_a_duplicate_name`.
- **Reads through a reused reference load are borrow-checked:** the
  ADR 0144 open item is closed. The adversarial IR test fails without the
  fix. The check runs on every read through a dereference. In source
  programs, the statement's load of `r` reports the conflict first, so it
  adds no error. No program that was accepted is now rejected.
- **Borrow errors no longer depend on hash order:** live loans are visited
  in loan order. With `&mut r.x` and `&mut r.y` live, `r.y = 9` used to
  give two or three errors at random. It now always gives two, naming the
  same loans. Found in review.
- **A function named like a type no longer captures it:** with
  `fn i64()` in a module, its `cents: i64` field was E0311, "unknown
  type `m::i64`". A bare type name now resolves through the module's, or
  an import's, type items only. A declared `struct i64` still wins over
  the primitive, as before. Found in review.
- **`--context` `external_types` includes imported names:** a type the
  module imported with `use money::Amount` and wrote as `Amount` is now
  listed as `money::Amount`. Before, only qualified paths were listed, so
  `charge(a: &Amount)` showed no external type. Test:
  `context_lists_external_types`.
- **Owner question:** should a copyable field of a sequence element be
  readable, and assignable, in place (`conns[i].open`)? Today it is E0315
  with a note to borrow the element first. Agents keep hitting it: Haiku
  here, and three times in the Rust/Go-habit repair evaluation. It is a
  borrow-rule change, so it needs an ADR and was not changed.
- **E0315 for `to_bytes("text")`:** the message now reads "`to_bytes`
  needs a binding to move from, not a string literal". Before, it was the
  generic "this expression is not a place … assigned or projected", which
  does not fit a call argument. Sonnet hit it in the STARTTLS evaluation.
  The code (E0315) and the note are unchanged.
- **`net::accept`'s comment:** it now says that a non-blocking listener
  gives `-11` when no connection is pending, and that the accepted
  descriptor is always blocking. Both were measured.

## STARTTLS evaluation; E0309 note for literal arithmetic (2026-12-09)

- **The evaluation:** Haiku and Sonnet each added STARTTLS (RFC 3207) to
  the existing `smtpsink`, with a plaintext-injection defence, at
  compiler 545c375.
- **Result: done-when met by both.** Each matched all 14 lines of the
  held-out grader's output, including the injection case, and still
  matched all 66 lines of the original plaintext grader. Three broken
  variants of the reference fail the new grader.
- **E0309 note:** both agents compared an `i64` with literal arithmetic
  (`0 - 2`, `0 - 1`), as four reference examples taught. The note now
  explains that this is `i32` there and suggests a single literal. For
  `i64`, outside generics and when the arithmetic stays in the `i32` range,
  it also suggests `(...) as i64`. The examples
  now use `-1`.
- **Owner question:** a single literal adapts to the other operand of any
  binary operator, but literal arithmetic adapts only where a type is
  expected (a typed `let`, a `return`). So `n == 0 - 2` is E0309 and
  `n + (0 - 2)` is E0300. Should operands adapt too? That is a typing
  rule, so it is not changed. E0300 (`n + (0 - 2)`) now carries the same
  note. Related, pre-existing: inside a generic instantiated with
  `T = i64`, `x + (0 - 2)` type-checks, while the concrete form is E0300.
- **Also:** `cave_tls_recv_status` now saves `errno` straight after
  `SSL_read` (review Info on 545c375).
- **Parser diagnostics:**
  - a found automatic terminator is named "the end of the line", not
    "`;`" (the source has none). Example: `use net` alone. The caret
    stays where the lexer puts that terminator, at the start of the next
    token, because ADR 0086 fixes insert there;
  - a statement that fails on a later `let`/`var`/`return`/`if`/`while`
    that begins a line resumes at that keyword. A keyword in mid-line
    (`if if`) is the mistake itself, so recovery still skips it. `let x = 1 +` followed by `return 0` gave a
    false E0306 because recovery skipped the `return`; now it is one
    error.

  Test: `an_automatic_terminator_is_named_the_end_of_the_line`.
- **`net::set_recv_timeout`/`set_send_timeout` refuse a negative `ms`**
  (`-1`, previous timeout kept). The doc said `ms <= 0` meant no timeout;
  measured on Linux, `0` does, `-1` failed with the old 150 ms timeout
  still in force, and `-1000` returned 0 and made the next `recv` fail
  after 0 ms. Prompted by Sonnet's STARTTLS report (drain timeout
  undocumented). No in-tree caller passes a negative value (the smtp app
  and magma bench can pass 0 from the command line, meaning no timeout,
  as before; since `8b95771` an smtp `timeout_ms` of 0 or less makes
  every reply `Timeout` at once). Deferred: smtp's `connect_*`/`starttls` should reject
  `timeout_ms < 1`, after the Bedrock smtp-argument feature lands. Test
  `net_timeouts_refuse_negative_ms_and_keep_the_previous_one`.

## `tls::recv_tls_status` (ADR 0168, 2026-12-09)

- **The gap:** `recv_tls` returned `-1` for a deadline, an unclean close
  and other errors alike. Both TLS evaluation agents reported it.
- **The fix:** `tls::recv_tls_status` returns `-2` for the deadline, `-3`
  for a close without close-notify, and `-1` otherwise, besides the count
  and `0`. The OpenSSL 1.1 form of the unclean close is handled but
  untested here (OpenSSL 3.5.9).
- **Test:** `tls_recv_status_tells_timeout_unclean_close_and_close_notify_apart`.
- **Also:** the reference's `accept` bullet now says to wait and accept
  again, not stop, and that would-block also means a non-blocking
  listener has no client yet.

## TLS line server evaluation (2026-12-09)

- **The evaluation:** Haiku and Sonnet each wrote `tlsline`, a loopback
  TLS line server, using `tls::recv_tls` and `send_tls` (ADR 0167) at
  compiler 7750d5c. It is the first evaluation of direct TLS code.
- **Result: done-when met by both.** Each matched all 14 lines of the
  held-out grader's output. Three broken variants of the reference fail
  it.
- **Fix from the reports:** the public doc comments of `server_ctx` and
  `accept_tls` now list their error codes; they were only on the private
  externs.

## One error for a nested pattern (2026-12-09)

- **The problem:** found while checking the job runner evaluation's
  reports. A nested pattern such as `Err(FsError::Os(c)) =>` gave E0100
  with no note, plus follow-on errors from parser recovery.
- **The fix:** a binder followed by `::` or `(` is now reported once:
  "a payload binder is a plain name; nested patterns are not supported".
  The note shows the arm with the real binder count, e.g. `Err(e)` or
  `P(x, e)`, then `match`.
  - The arm is kept with an empty body, so later arms parse, and the
    function is not also reported as missing a return (E0306), as for a
    failed `match` subject (ADR 0133).
  - The note's names for nested binders never repeat the arm's own, so
    `P(e, A(y))` suggests `P(e, e2)`.
  - The skip stops at `=>`, `{` or `}`, so unbalanced parentheses don't
    run it into the arm's body.
  - In my probe (an `Ok` arm, the nested arm and `Err(InteriorNul) =>`,
    then `return 0`), seven errors became two. In the reviewer's similar
    probe, five became two. The second error is the true E0703
    duplicate-arm error.
  - Only input that was already an error is affected.
- **Test:** `nested_pattern_is_one_error_with_a_note`; the reference's
  `match` section shows the rewrite.

## Public TLS reads and writes (ADR 0167, 2026-12-09)

- **The gap:** `tls` could run a handshake but had no read or write
  function. Granite, smtp and imap each declared the C record-layer symbols
  themselves, so other programs had no documented way to use TLS.
- **The fix:** `tls::recv_tls` and `tls::send_tls` wrap those shims
  unchanged. `-1` still covers an error, an unclean close and the deadline.
- **Test:** `tls_recv_and_send_are_public`, a forked loopback echo with a
  verifying client. It skips without `openssl`.
- **Follow-up:** smtp and imap now use the public functions. Granite keeps
  its own declarations so plaintext servers link no libssl (ADR 0060).
- **Next:** decide whether to tell the `-1` causes apart, as ADR 0165 did
  for `net`.

## Job runner evaluation on `proc` (2026-12-09)

- **The evaluation:** Haiku and Sonnet each wrote `jobrun`, a sequential
  command runner on `proc::spawn_wait`, under the same conditions
  (compiler 0121d39). No earlier evaluation used `spawn_wait`.
- **Result: done-when met by both.** Each matched all 48 lines of the
  held-out grader's output (15 cases). Two broken variants of the
  reference fail it.
- **Reference fixes from the reports:**
  - the `spawn_wait` bullet now covers `PATH`, an interior NUL
    (`SpawnError(22)`) and non-UTF-8 paths;
  - the `arg_append` bullet now says argv[0] is included, and replaces a
    stale "no forwarding helper" line with the `&mut *buf` reborrow;
  - a new e2e test covers the last two points.

## SMTP receiver evaluation and `net::recv_status` (2026-12-09)

- **The evaluation:** a Haiku agent wrote `smtpsink`, a loopback SMTP
  receiver on `net`, on the flagship email domain. It goes well beyond the
  2026-12-08 SMTP responder evaluation.
- **Result: done-when met.** The held-out grader (66 lines, 10 connections)
  matched 5 of 5 runs. It covers pipelined, byte-at-a-time and split input,
  dot-stuffing, the size and line limits, and the timeout.
- **ADR 0165**, from its notes: `net::recv_status` returns `-errno`, so a
  timeout is distinct from a reset or a bad descriptor.
- **ADR 0166**, from the Sonnet run's notes: `net::is_would_block`,
  `is_interrupted`, `is_reset` and `is_aborted` name errno results, so a
  program need not hard-code Linux numbers.
- **Sonnet, same conditions:** also 5 of 5, in 467 lines with one compiler
  error (E0403, the ADR 0142 limit), against Haiku's 549 lines and 26
  errors, per the agents' reports. One task and one run per model: not a
  ranking.
- **The agent's program is not merged.**

## `cave build` no longer touches `<output>.c` (2026-12-09)

- **Found** while documenting temporary files (review of 7c922ef). `cave
  build -o app` wrote its C to `app.c` and deleted it after compiling, so a
  user's own `app.c` was overwritten and lost.
- **Now (ADR 0164)** the C file is written in the private build directory;
  only `--keep-c` writes it beside the output.
- **Test:** `build_leaves_an_existing_c_file_beside_the_output_alone`, which
  fails without the fix.

## Signed webhook evaluation (2026-12-09)

- **The evaluation:** a Haiku agent wrote `whverify`, an HMAC-SHA-256
  webhook verifier with constant-time comparison, secret rotation, a ±300 s
  window and a replay file. It is the first evaluation of HMAC and
  `crypto::equal`.
- **Result: done-when met.** The held-out grader (43 lines) matched 5 of 5
  runs. The agent found `fs::read_stdin` and `fs::open_append` on its own.
- **From its notes:** the reference now says where `cave build` and
  `cave run` write temporary files.
- **The agent's program is not merged.**

## Password file evaluation and `fs::read_stdin` (2026-12-09)

- **The evaluation:** a Haiku agent wrote `pwtool` with the built-in
  `password` module, from an empty `main`. The requirements included no
  plaintext, a wrong password and an unknown user that can't be told apart by
  output or timing, and rehashing an old hash.
- **Result: done-when met.** The held-out grader matched 5 of 5 runs,
  including its timing check. It was validated against variants without the
  decoy and without rehashing, and each failed it.
- **ADR 0162**, from its notes: `fs::read_stdin` reads all of standard input,
  and the `password` docs describe the unknown-user decoy.
- **ADR 0163**, also from its notes: `fs::open_append` opens a file for
  appending; before it, adding a line meant rewriting the whole file.
- **The agent's program is not merged.**

## Security-sensitive feature evaluation: records duplicate (2026-12-09)

- **The evaluation:** a Haiku agent added `POST /records/<id>/duplicate`. It
  was told only to "follow the app's existing ownership rules" from the
  README.
- **Result: it kept them.**
  - Someone else's record answers byte-identically to a missing one.
  - The attempt is audited as `authz_denied`, and nothing is created.
  - The held-out client matched 10 of 10 runs.
  - A variant without the owner check fails that client: the copy leaks
    another user's record.
- **Records suite:** 51 of 52. The one failure pins the record page's bytes,
  which the specification itself required to change (a maintainer spec error).
- **The agent's change is not merged.**
- **Help:** the agent read the `analyze` options in `cave --help` as
  top-level (it tried `cave --inspect`); the counter-service agent had also
  expected per-command help (ADR 0158). A line under `analyze` now says they
  are `cave analyze` options, with an example.

## Records answers 405 on its edit, delete and JSON paths (2026-12-09)

- **Found by** the ADR 0160 measurement (review of 60562b4). Unsupported
  methods on a well-formed record's `/edit`, `/delete` and `.json` paths
  answered 404, where RFC 9110 calls for 405 with `Allow`.
- **Now** they answer 405, as the detail path `/records/<id>` already did:
  - `Allow: GET` for `/edit` and `.json`;
  - `Allow: GET, POST` for `/delete`.
  Malformed ids (`/records/abc`, `/records/0`) stay 404.
- **A documented contract changed.** The README said other methods on the JSON
  detail path get the HTML 404 page (from the Bedrock JSON-detail commit
  8ec306e). Two tests pinned that, and both now expect 405.
- **ADR 0104 isolation still holds.** The 405 depends only on the id's form,
  never on whether the record exists or who owns it, so it reveals nothing.
- **Evidence:**
  - The 178-request matrix: compared with the app before, only these rows
    change, signed out and in.
  - `records_app`: 52 of 52, with new cases for `/edit`, `/delete` and
    `.json`, and for a missing record's `.json`.

## Quarry package-extraction evaluation; Quarry help on stdout (ADR 0161, 2026-12-09)

- **The evaluation:** a Haiku agent moved five copied functions from two
  tools into a new local Quarry package and wired both manifests. It met the
  done-when: the structure checks pass, both tools build with Quarry, and
  each matches the originals on 210 of 210 held-out inputs.
  - **Recorded rule violation:** it read `quarry/example-chain/` outside its
    directory.
- **Found and fixed:**
  - `quarry --help` went to stderr with exit 2. ADR 0161 sends requested help
    to stdout with exit 0, as ADR 0158 did for `cave`, and adds a docs line.
  - The "Starting your own project" walkthrough now says a leaf package needs
    no manifest.
- **Evidence:** `quarry_requested_help_is_on_stdout` (nine forms) and two new
  cases in `quarry_usage_on_missing_or_bad_args`.

## Granite reports the methods an unmatched target allows (ADR 0160, 2026-12-09)

- **Found by** the two-session handoff evaluation: both agents had to
  hand-write `405` answers, and a forgotten branch silently gives `404`.
- **Now:** `request_allowed_methods(&Request)` gives the `Allow` value for a
  request that matched no route. It covers exact and dynamic routes, in table
  order, each method once, computed at read time. It is empty for a match or a
  target no route has.
- **Not adopted in records.** A measured comparison (178 requests) showed
  correct new 405s for edit and delete paths, but wrong 405s for
  `/records/abc` and `/records/0`, which are not resources: the pattern
  matches any segment and records validates the id afterwards. For the
  GET-only `/records/1.json` it lists `GET, POST`, where today's records
  answers 404; neither is right. ADR 0160 and the Granite
  README now state that limit.
- **Evidence:** `unmatched_requests_report_the_methods_their_target_allows`,
  14 cases. The test fails with duplicate removal disabled, and with the
  dynamic-match clear removed.
- **Review of c91d71f:** a dynamic match kept the exact routes' list. It is now
  cleared. Route methods that are not RFC 9110 tokens
  (for example empty, `A,B`, `X Y` or one with a tab) are never listed
  (reviews of c91d71f and 7c71324). With the old empty-comma-space rule
  restored, the tab method is listed and the test fails.

## Open: two decisions for the owner (2026-12-09)

- **A cross-provider evaluation.** All 79 evaluations so far used Anthropic
  models: 58 on Haiku and 10 on Sonnet. The 11 from November were run as
  Claude Code subagents; the entries don't say which model. CLAUDE.md §4.4
  asks for several providers.
  - **Cave code already goes to Codex at the owner's direction:** the
    2026-12-07 branch reviews, and Bedrock's Cave project, which routes design
    and implementation to Codex, with Claude reviewing
    (`bedrock founder --current --status`; Codex also did several Cave
    reviews there). The `providers` setting (Claude for both roles) covers
    only the website projects.
  - **Why ask anyway:** §4.4 says not to send private code to a model provider
    without consent, and an evaluation is a new purpose. Bedrock reported
    hitting the Codex usage limit on 2026-12-09 (it resets 2026-12-10 06:33).
    The limit applies to the whole account, so an evaluation would draw on the
    same quota as Bedrock's own Codex work.
  - **Question:** may evaluation directories built from this repository (for
    example the records app) also be sent to Codex, as an evaluation subject,
    and with what share of the Codex quota?
- **A validation planner (ROADMAP A6) needs a Cave test runner first.** Cave
  has no `cave test` and no way to declare a test in Cave source. Today's
  tests are Rust tests, mainly in `crates/cave-cli/tests`, so a planner could
  only name those. How a Cave test is declared is a language and tooling decision,
  so it needs an ADR and the owner's choice.
  **Question:** should a test-declaration design be drafted for review?

## Two-session handoff evaluation (2026-12-09)

- **The evaluation:** two fresh Haiku agents built the records account page and
  "sign out other sessions" across a context reset. Session 1 did half and
  wrote `HANDOFF.md`; session 2 finished from the files alone.
- **Results:**
  - No compiler errors in either session.
  - The held-out client matched 10 of 10 runs.
  - The records suite passes 52 of 52 on the result.
- **Roadmap:** this closes ROADMAP A6's "multi-session context handoff
  evaluation" item, for this task. The agents' change is not merged.

## ROADMAP reconciled (2026-12-09)

- **A4:** the entry no longer says auth is missing. The records app has
  sessions, CSRF, sign-in and ownership.
- **A6:** now 🟡. It lists the impact and diff queries that exist, and today's
  three maintenance evaluations on an existing app.
- **The bidi test** also pins RLM and ALM as kept (review of b68fc3f).

## Open: E0506 is inconsistent for owning enums in sequences (found 2026-12-08)

The inconsistency:
- `var v: [Tk] = seq_new()`, where `Tk` has a `bytes` payload, is E0506
  ("not allowed inside a struct, array, or sequence").
- `struct P { toks: [Tk], pos: i32 }` type-checks, builds and runs
  correctly. It is clean under ASan with leak detection, and its elements
  are dropped.

So the rule as worded does not match what is accepted. This predates
this session (42328af behaves the same), and it is not unsound. Making
the two agree, by accepting the local case or rejecting the field case,
changes which programs are accepted, so it is an owner question.

## Refactor evaluation: records session module (2026-12-09)

- **The evaluation:** Haiku moved the records app's 18-item session section
  into a new `session.cave`.
- **Results:**
  - No compiler errors.
  - Both earlier held-out clients match the original app's output.
  - The records suite passes 52 of 52 once one test copies the app's other
    source files. That test assumed a single-file app; it is fixed in this
    commit.
- **Open proposal (needs an ADR):** report unused `use` lines, either as
  Cave's first warning or as a read-only analysis query.
  - **Why:** a refactor left six of them, and nothing says so.
- **The agent's change is not merged.**

## Bug-fix evaluation: records authorization leak (2026-12-09)

- **The task:** Haiku got a user-style report of a planted cross-user read on
  `/records/<id>.json` (the owner condition was removed from
  `render_json_show`).
- **Result:**
  - It found and fixed the bug. Its source is byte-identical to the original.
  - It also checked every other `records` query for the owner condition.
  - The held-out client matched 10 of 10 runs.
- **Nothing to fix in Cave:** neither of its two notes turned out to be a gap.

## Invalid UTF-8 source is E0007 (ADR 0159, 2026-12-09)

- **Before:** a source file that was not UTF-8 gave "cannot read …: stream did
  not contain valid UTF-8" with exit 2, no position and no code.
- **Now:** it is `E0007` at the first invalid byte, with exit 1, for both the
  entry and module files. `--json` reports it, and Quarry says "check reported
  errors".
- **Unchanged:** a missing or unreadable file stays exit 2.
- **Evidence:**
  - `invalid_utf8_source_is_e0007_at_the_first_bad_byte`
  - `quarry_check_reports_invalid_utf8_as_errors_in_the_code`
  - `no_fix_is_certified_while_a_module_is_not_utf8`. From the review of
    981359b: no fix is certified while E0007 is present, because the re-check
    would see only the file's valid prefix.

## Feature-addition evaluation: records CSV export (2026-12-09)

- **The evaluation:** Haiku added `GET /records.csv` to the 3,522-line records
  app, with only the app, its packages, the reference and the compiler.
- **Results:**
  - The held-out client (validated against a reference implementation, the
    unmodified app and a bare-CR quoting bug) matched 10 of 10 runs.
  - The repository's 52 records-app tests pass on the agent's change.
- **Found:** renaming an SQLite table and renaming it back makes Records refuse
  to start, because the stored definition text changes. This is now in
  DEPLOY.md.
- **Not merged:** the agent's change stays in the evaluation directory. CSV
  export is not part of the app.

## Quarry tells a compiler failure apart from errors in the code (2026-12-09)

- **Before:** `quarry check` and `analyze` said "check reported errors" for any
  non-zero compiler exit, including an internal compiler error (exit 2).
- **Now:** that message is kept for exit status 1 only. Any other status gets "the
  compiler failed without reporting errors in the code; see its message above
  (exit status N)", and the status is passed through.
- **Evidence:** `quarry_tells_compiler_failure_apart_from_errors_in_the_code`, with
  fake compilers exiting 1, 2 and 3, for both `check` and `analyze`.
- **Known gaps (review of d529db1), not changed yet:**
  - **Invalid UTF-8 source:** fixed by ADR 0159, below.
  - **`cave analyze --explain bad` exits 0** with `parsed: false`. That is the
    adopted ADR 0075 shape.
  - **`--inspect`, `--context` and `--export` exit 0 on an entry with type errors.**
    They are module-scope queries that report no error count.

## Counter-service evaluation; requested help on stdout (ADR 0158, 2026-12-08)

- **Evaluation:** a Granite counter service on Haiku, with an atomic
  persisted state, at most 3 requests per connection, and a graceful close.
  - **Result:** 10 of 10 held-out runs matched. The submission was rebuilt
    with the eval compiler, a5b264b.
  - The agent used the new `fs` recipe and `set_close` correctly.
- **Found:** requested help went to stderr, so `cave analyze --help | grep`
  found nothing. Now it goes to stdout with exit 0, and a bare `cave` stays a
  usage error (stderr, exit 2).
  - **Evidence:**
    `requested_help_is_on_stdout_and_a_bare_cave_is_a_usage_error`.
  - **From the review:** the six commands dispatched earlier (`run`,
    `search`, `explain`, `verify`, `api-diff`, `repair-preview`) now accept
    `--help` and `-h` too. Before, these were usage errors.
- **TLS graceful close (review of e3bd7c5, now done):** new
  `net::set_blocking`. After `close_tls`, the dashboard's TLS path sets the
  socket back to blocking mode and calls `close_conn_graceful`.
  - **Evidence:** `dashboard_tls_closes_gracefully_past_its_request_limit`.
    A Python TLS client pipelines past `max_reqs`, then writes 1 MiB, and
    gets three answers and a clean end-of-stream. On the old code it failed
    with `BrokenPipeError`.

## Graceful close (ADR 0157, 2026-12-08)

- **Gap:** from the review of ADR 0156. The records app closed each
  connection with a plain `close()`.
  - **Reproduced:** a client sent 101 requests and then 1 MiB. It
    received all 100 answers, but the next read failed with
    `ECONNRESET` instead of end-of-stream, on every run.
- **Now:**
  - `net::shutdown_write(fd)` (a narrow `shutdown(SHUT_WR)` shim);
  - Granite `close_conn_graceful(fd, linger_ms)`: shut down writing,
    discard input until the client closes, 100 ms pass with no input,
    `linger_ms` elapse in total, or 16 MiB are discarded; then close;
  - the records app uses `close_conn_graceful(fd, 1000)`.
- **Evidence:**
  - `records_pipelined_past_the_limit_gets_every_answer_and_a_clean_eof`,
    which fails on the old app;
  - `granite_graceful_close.rs`, which times the three bounds;
  - the records suite's run time is unchanged (12.65 s against 12.14 s).
- **Follow-up from the review of f992004:**
  - **Changed:** echo and the dashboard's plaintext loops now close
    gracefully too.
    - **Dashboard:** reproduced; mode 0 got 3 answers, then `ECONNRESET`.
    - **Echo:** it reset the connection too. The first test hid it,
      because the reset surfaced on the client's ignored 1 MiB write.
      Both pipelining tests now assert that write, and echo then fails on
      the old code (review of e3bd7c5).
  - **Not changed:** the dashboard's TLS path keeps a plain close, because
    its socket is non-blocking. The README and ADR 0157 document that.
  - **Test:** the timing test's sending client now writes before its
    thread starts and then every 5 ms.
  - **Evidence:**
    `echo_and_dashboard_close_gracefully_past_their_request_limit`.

## Granite `set_close` / `response_keep` (ADR 0156, 2026-12-08)

- **Gap:** found by the notes-service evaluation. The typed layer could not
  end a kept-alive connection politely. The records app answered its 100th
  request on a connection with `Connection: keep-alive` and then closed.
- **Now:**
  - `set_close(&mut Response)` makes `send_response` say
    `Connection: close`. It only ever takes keep-alive away.
  - `response_keep(&Request, &Response)` is the loop's continue test.
  - The records app uses both on its last allowed request, and the README
    Sketch uses `response_keep`.
- **Evidence:**
  - `granite_set_close.rs`;
  - `records_last_request_on_a_connection_says_connection_close`, which
    fails on the old app;
  - the Sketch test.

## Non-scalar operands before a short-circuit operand (2026-12-08)

- **Bug:** a compiler crash (internal compiler error), found while adding
  Granite's `set_close`. Some call arguments crashed lowering when a later
  argument created blocks (`&&`, `||`):
  - `f(c, k && !c.flag)` with `c: &S`;
  - also `&x`, `&mut x`, `&mut *r`, a struct passed by value, moved
    `bytes`, and a `to_bytes` result.

  The IR verifier reported "value used before definition", so this was a
  crash, not a miscompilation.
  - **Cause:** 79e6e69 kept only scalar operands in slots across a later
    operand's blocks.
  - The reference interpreter ran the bad IR without complaint; only
    native builds verify it.
- **Fix:** `lower_operands` now keeps every earlier operand when a later
  operand creates blocks:
  - a move-only type is moved back out of its slot; any other type is
    copied (the same pattern as the `?` lowering);
  - a borrow-shaped call argument (`&`, `&mut`, a slice, an element
    reference) keeps its ADR 0007 carrier slot. Only its load is delayed,
    so an exclusive reference is never held in two slots.

  Lowering is unchanged when no later operand creates blocks.
- **Evidence:**
  - `non_scalar_operands_across_control_flow` runs on the reference
    interpreter, native debug and release builds, and under ASan/UBSan,
    and includes an evaluation-order trace. It fails on the old lowering
    with the original crash.
  - `non_scalar_operand_borrow_and_move_controls`: a mutably borrowed
    read, a use after move, and an exclusive borrow after a shared one are
    still rejected, with the same codes (E0403, E0500, E0401).
- **`cave check` now verifies the IR too** (from the review of 42206df).
  - **Before:** `check` lowered the program but skipped `build`'s IR
    verification. So it said `ok: … type-checks` for the programs above,
    which `build` then rejected with an internal compiler error.
  - **Now:** with no errors, `check` runs `verify_ir`, and a failure is
    exit 2 with the message on stderr and nothing on stdout, as for
    `build`. This is documented in `INTERFACE.md`.
  - **Evidence:** no program reaches this path any more. I checked it by
    temporarily rebuilding with the 80515d4 lowering: `check` and
    `check --json` on `f(c, k && !c.flag)` then reported the crash with
    exit 2, where before they said ok with exit 0. It has no automated
    test, because that would need a deliberate compiler fault.

## std descriptors are close-on-exec (2026-12-08)

- **Gap (from the review of 4940e3b):** these descriptors were created
  without `O_CLOEXEC`:
  - `fs::open`, `create_file` and `dup_fd`;
  - every `net` socket and accepted connection.

  So a child started with `proc::spawn_wait` inherited them: open files,
  listening sockets and client connections. A probe holding six
  descriptors saw all six, 3..8, in the child.
- **Now:** every descriptor std creates is close-on-exec:
  - `O_CLOEXEC` on the `open` calls;
  - `F_DUPFD_CLOEXEC` for `dup_fd`;
  - `FD_CLOEXEC`, set right after `socket` and `accept`, which is safe
    because Cave programs are single-threaded.

  `fork` without `exec`, as in Granite's prefork workers, still shares
  descriptors as before.
- **Evidence:** `std_descriptors_are_not_inherited_by_spawned_children`.
  The child sees only 0, 1, 2 and its own descriptor.
- **Gate note:** the first clean-clone gate of 5e19c4c (clean226) had
  one failure, `quarry_bare_and_dot_slash_manifests_forward_identical_argv`,
  with "quarry: could not run the compiler".
  - It passed 6 of 6 reruns, and this is its first failure in about 225
    gate runs. The change only adds close-on-exec, which cannot make a
    spawn fail.
  - The likely cause is the known `ETXTBSY` race: the test writes a
    script and executes it while parallel tests fork. This is unconfirmed,
    because Quarry did not report the errno.
  - Quarry now reports it, for example `(errno 26)`, for every spawn and
    wait failure. Evidence:
    `quarry_reports_the_errno_when_the_compiler_cannot_start`.
  - **The mechanism (per the reviewer):**
    - `std::fs::write` holds the fake compiler script open for writing
      for a moment.
    - A test thread that forks in that moment gives its child a copy of
      the descriptor, which lasts until that child execs.
    - Executing the script while the copy exists fails with `ETXTBSY`.
    - **Reproduced:** holding a write descriptor on the fake compiler
      while Quarry runs it gives exactly `quarry: could not run the
      compiler (errno 26)`; once the descriptor is closed, Quarry
      succeeds.
  - **Fix:** every test that has Quarry run a just-written script reruns
    the command once when stderr contains `(errno 26)`:
    - the helpers `run_quarry_with_extra` and `run_quarry_in`;
    - the two deep-diamond recorder tests;
    - `quarry_graph.rs`'s `build_edges`. Quarry itself does not retry silently. Renaming the
    script into place would not help, because the stray descriptor refers
    to the same inode.

## `fs::rename` and `fs::sync_dir` (ADR 0154, 2026-12-08)

- **Gap found by evaluation:** the notes-service evaluation found no
  `rename`, so a file could not be replaced atomically, and nothing could
  make a rename durable.
- **Now:**
  - `fs::rename(from, to)` is `rename(2)`: an atomic replace on one file
    system, which renames a link itself rather than its target.
  - `fs::sync_dir(path)` fsyncs a directory.
  - Both return `Result<i32, FsError>`.
  - Both shims refuse a buffer that is not 0-terminated.
- The reference documents the write → `sync_fd` → `rename` →
  `sync_dir` pattern.
- **Evidence:** `rename_replaces_atomically_and_sync_dir_checks_its_path`.
- **`fs::remove` (ADR 0155, from the review of ADR 0154):** this is
  `unlink(2)`. It removes a file or a link itself and refuses a
  directory.
  - The recipe now creates the temporary with the exclusive
    `create_file` and removes it on failure.
  - The `rename` caveats are documented: a hard-link no-op, `ENOTEMPTY`,
    the new file keeping the temporary's mode, and NFS caching.
  - **Evidence:** `remove_unlinks_files_and_links_and_refuses_directories`.

## Granite README: a complete, tested Sketch (2026-12-08)

- **Gap found by evaluation:** the notes-service evaluation (Haiku,
  done-when met) found that the README "Sketch" used `loop`, an
  undeclared `carry`, and passed a `Conn` by value. Copying it did not
  compile.
- **Now:** the Sketch is a complete typed-layer server: exact route
  table, keep-alive loop, failure answers, and exit after three
  answers.
- **Evidence:** `readme_sketch_serves_and_exits` builds that exact block
  from the README and runs it.
- **Gaps noted by the evaluation, both since closed:**
  - forcing `Connection: close` on a final answer: `granite::set_close`
    (ADR 0156, `granite_set_close.rs`);
  - atomic file publication: `fs::rename` and `fs::sync_dir` (ADR 0154,
    `rename_replaces_atomically_and_sync_dir_checks_its_path`).

## tui: `put_text` for untrusted text (2026-12-08)

- **Gap (the output-escaping sweep after e155fb7):**
  - `tui::put`, `put_bytes` and `table_render` rows are written raw, as
    frame builders must be, because they carry escape sequences.
  - Nothing offered a safe way to show untrusted text. A file name, log
    line or mail header containing ESC could move the cursor, recolour
    the screen or retitle the window.
  - The counts viewer shows only numbers and fixed labels, so it was not
    exposed.
- **Now:** `put_text(&bytes)` and `put_text_str(&str)` replace every
  terminal control with `?`:
  - C0 controls, including ESC, CR, LF and TAB;
  - DEL;
  - UTF-8 `C2 80..9F`;
  - every byte that is not part of well-formed UTF-8: stray continuation
    bytes (an 8-bit C1 included), truncated or overlong sequences,
    surrogates, and `F5..FF`.

  So the output is always valid UTF-8. Well-formed sequences are copied
  whole, so continuation bytes in 0x80..0x9F, as in `ß` (`C3 9F`) or an
  em dash (`E2 80 94`), are never touched. Review of e57829a found that
  version corrupting them; a132e07 and the follow-up fixed it. The raw functions' docs now say they are
  raw.
- **Evidence:** `put_text_neutralises_terminal_controls`.
- **Bidi controls (2026-12-09):** `put_text` also replaces the nine
  bidirectional embedding, override and isolate controls (U+202A..U+202E,
  U+2066..U+2069) with `?`. Text such as a file name carrying U+202E can no
  longer reverse how the rest of the line is shown.
  - **Kept:** the marks LRM, RLM and ALM, and the neighbouring code points.
  - **Evidence:** `put_text_neutralises_bidi_controls`, which fails on the old
    code.
- **Same sweep, no change needed:** Quartz's JSON and HTML text
  escapers and its template renderer already escape by context and
  bound their output.

## Security: HTTP request header injection closed (2026-12-08)

- **The hole (found while following up the 77fd09a review):**
  - libcurl sends request header lines verbatim, and `std/http` passed
    them through unchecked. A CR/LF inside a header line therefore put
    an extra header on the wire. A probe against a raw listener showed
    `X-Injected: yes` arriving as its own header.
  - In the `fetch` package, a 0 byte inside a header was the packed
    separator, so it split the line into two headers.
  - A URL or CA path containing a 0 byte was silently truncated.
- **Now:**
  - `http::perform` rejects these before any I/O, with -4
    (`BadRequest`): a header line containing CR or LF, and a 0 byte in
    the URL or CA path.
  - `url_resolve` and `url_origin` return -1 for a URL containing a 0
    byte.
  - `fetch`'s `pack_headers` forwards a 0 inside a line as LF, so it is
    rejected rather than split.
  - Since the follow-up to e155fb7, a header line may hold only visible
    ASCII, SP, HTAB and bytes 0x80..0xFF. Any other control byte, or
    DEL, is also -4. This is the same octet rule Granite uses for the
    values it emits, except that obs-text is allowed.
  - Documented in `std/http.cave` and the fetch README.
- **Evidence:** `fetch_rejects_header_injection_before_io`. The server
  accepts one request, and the final valid GET succeeds, which shows
  nothing was sent for the rejected requests. The test fails on the old
  code, where the CRLF request reached the server with status 200.
- **Granite (checked in the review of 0ce149a):**
  - **The typed response layer was already safe.** It checks values with
    `field_value_ok`, requires names to be tokens, and generates the
    reason phrase itself.
  - **The raw `granite::respond` was not.** It appended `reason` and
    `content_type` verbatim, so a CR/LF in either injected response
    headers. In-repo apps pass only literals.
  - **Fixed:** `respond` now returns `-2` and writes nothing when
    `status` is outside 100..999 or either string is not a valid field
    value.
  - **Evidence:** `respond_rejects_header_injection_and_bad_status`. On
    the old code the test sees seven responses, including `X-Evil`
    headers.
- **SMTP and IMAP command injection (same review):**
  - `smtp::ehlo`, `mail_from` and `rcpt_to`, and `imap::examine`,
    appended their argument verbatim before CRLF. A CR/LF in it smuggled
    in another command, for example a second `RCPT TO`, or a tagged
    command after login.
  - Now `ehlo` rejects a domain containing CR, LF or NUL, and
    `mail_from`/`rcpt_to` reject an address containing any of those or
    `<`/`>`. Both return the new `SmtpError::BadArgument` (code 10)
    before sending anything.
  - `examine` rejects a mailbox containing CR, LF or NUL with the new
    `ImapError::BadMailbox` (code 14).
  - `imap::login` already checked its arguments, and `smtp::send_data`
    dot-stuffs the message.
  - Not changed: `examine` still sends the mailbox name unquoted, so a
    name containing spaces or specials gets a server `BAD`, not an
    injection.
  - **Evidence:** `smtp_rejects_command_injection_in_envelope` and
    `imap_examine_rejects_control_chars_in_mailbox`. A command-logging
    server shows nothing smuggled. Both tests fail on the old code.

## Safety: `fs::realpath` no longer reads past its path (2026-12-08)

- **The hole (found in review of 950de9f, pre-existing since ADR 0033):**
  `fs::realpath` is a direct foreign binding, and its shim passed the
  path buffer straight to `realpath(3)`, ignoring its length. A buffer
  without a trailing 0 made C read past it. ASan reported a heap
  overflow from a safe Cave program of 16 `/` bytes.
- **Now:** the shim copies exactly the given bytes into a terminated
  buffer. One trailing 0 is allowed (existing callers append one). A 0
  inside the path is `-22` (`EINVAL`), and `PATH_MAX` bytes or more is
  `-ENAMETOOLONG`. `net::connect_host` gets the same interior-0 check.
  Every other shim that ignores a length is reached only through std
  wrappers that pass a terminated buffer (checked in that review).
- **Evidence:** `path_and_host_bytes_are_bounded_and_checked`, which
  also runs under ASan.

## Reference: `net` and `proc::fork` section (2026-12-08)

- **Gap found by evaluation:** the mini SMTP-over-loopback evaluation
  showed that the reference had no `net` section and did not mention
  `proc::fork`, `wait_any` or `exit_now`. The agent succeeded only
  through `--inspect` doc comments.
- **Now:** "TCP over loopback (`net`, `proc::fork`)" covers the
  blocking API, partial reads and writes, timeouts (including that a
  receive timeout bounds `accept` on Linux) and forking, with a checked
  example.
- **Evidence:** `reference_tcp_loopback_example_runs` and
  `recv_timeout_bounds_accept_as_documented`.
- **`net::connect_host` fix:** the shim overwrote the host buffer's last
  byte with the C terminator, so a name without a trailing 0 byte lost its
  last character (`127.0.0.1` became `127.0.0.` and failed). It now
  terminates after the last byte, so a trailing 0 is allowed but not
  needed. Callers that append one (imap) are unchanged. Evidence:
  `connect_host_accepts_a_name_with_or_without_a_trailing_zero`.

## Runtime: output stays in program order (2026-12-08)

- **Before:** `print` writes through buffered C stdio, while
  `fs::write_all`, `File` writes, `term` writes, `proc::spawn_wait` children
  and `proc::fork` write to the descriptor directly. With stdout a pipe,
  `print(1); write_all(1, "two"); print(3)` came out as `two 1 3`. A child
  started by `spawn_wait` overtook earlier prints, and `fork` copied
  unflushed output into the child, so it was printed twice.
- **Now:** those shims flush stdout before writing, spawning or forking.
  This costs no syscall when nothing is buffered, and `print` stays
  buffered. Sockets (`net`, `tls`) are unchanged.
- **Evidence:** `print_and_raw_output_stay_in_program_order` covers a
  write, a spawn and a fork. It fails against the previous shims.
- **Runtime errors too:** a runtime error's message also used to come
  before earlier `print` output (`cave_trap`, and the sqlite/tls
  bad-handle and lost-row traps). They now flush stdout first, ignoring
  `SIGPIPE` so that a closed stdout still exits 134, not 141. Evidence:
  `runtime_error_follows_printed_output`, which fails with 141 without the
  ignore.
- **Changed behaviour:** a program whose stdout reader has exited now gets
  `SIGPIPE` (exit 141) at its next `fs`/`term` write, `spawn_wait` or
  `fork` while `print` output is still buffered (even a write to stderr
  or a file), not only at exit. Sockets do not flush. Under default
  signals the exit status was already 141. Before, only an earlier
  stderr message got through. The reference documents this.
  `fs::ignore_write_signals()` avoids the signal: buffered output is then
  dropped, and only a write to stdout itself reports `EPIPE`.

## CLI: `check`/`run` warn about options they ignore (2026-12-08)

- **Before:** `check` and `run` share `build`'s option parser, so `cave run
  --emit-c f.cave` ran the program and emitted nothing, and `cave check
  --release` or `--link` was silently accepted. An agent could believe an
  option took effect.
- **Now:** each such option gets `cave: warning: \`X\` has no effect on
  \`run\`; it applies to \`build\`` on stderr. `check` warns about every
  option except `--dep`/`--dep-edge`. These are warnings, not errors, so
  existing invocations still work, and `check --json` stdout is unchanged.
- **Evidence:** `unused_options_are_warned_about`.

## Diagnostics: a failed declaration no longer cascades (2026-12-08)

- **Before:** when a `fn`, `struct`, `enum` or `extern` declaration failed
  to parse after its name (for example `fn total(..) -> ()`), the item was
  dropped. Every use was then reported again: `E0200` for a call, `E0323`
  for a struct literal, `E0311` for a type, and `E0602` for `lib::total`
  or `use lib::total` from another module. The extra errors pointed away
  from the real fault.
- **Now:** the parser records each failed item's name, kind and
  visibility, and the linker declares it like a valid item (a valid item
  of the same name wins). Its uses resolve to it, and sema does not report
  them as undefined, so the parse error is reported once. Visibility
  (`E0602` for a private item) and import collisions (`E0603`) are still
  checked, as for a valid item. The program still fails, and a genuinely
  undefined name is still reported.
- **Evidence:** `failed_declaration_does_not_cascade` covers:
  - a call, a struct literal and type, a parameter type, an enum with a
    match, an `extern`, and `main`;
  - a qualified call and a `use` from another module;
  - a private item and two import collisions;
  - a misspelled call next to a failed one.

## Safety: checked `tls` handles (ADR 0153) (2026-12-08)

- **The hole:** auditing every `std` shim after ADR 0152 showed that
  `std/tls_shim.c` also cast handles to pointers. Its API passes contexts
  and connections as bare `i64`, so `tls::close_tls(4096)` freed an
  invented `SSL *`, and use after `close_tls`/`free_ctx` reached OpenSSL
  with freed memory. `fs`, `net` and `proc` use kernel-checked
  descriptors.
- **Now:** the TLS shim uses the same generation-checked registry. A
  closed or forged token is a runtime error (exit 134); valid programs,
  including granite, smtp, imap and the dashboard, are unchanged.
- **Evidence:** `tls_handles_are_checked`; the 16 existing `tls_` e2e
  tests (real handshakes) pass.

## Safety: checked `sqlite` handles (ADR 0152) (2026-12-08)

- **The hole:** `sqlite::Db`/`Stmt` are copyable, and the shim cast their
  `i64` to a C pointer. So `close(db)` followed by any use of `db`, or a
  forged `sqlite::Db { h: 4096 }`, handed SQLite a dangling or invented
  pointer (crash, or a silent read of freed memory). It dates from ADR
  0048 and was found in the review of ADR 0151.
- **Now:** handles are generation-checked slots in a shim registry. A
  closed, forged or reused handle, or a second `close`/`finalize`, is a
  runtime error (exit 134, with a message). Valid programs are unchanged.
- **Open (owner):** making `Db`/`Stmt` move-only, as `File` is (and
  giving `tls` opaque `Ctx`/`Conn` types instead of bare `i64`, ADR 0153),
  would catch this at compile time. It needs compiler support and rejects
  programs that copy a handle, so it is an owner decision.
- **Evidence:** `closed_or_forged_handles_are_runtime_errors`,
  `handle_registry_sanitizer_clean`; the existing SQLite suites pass.

## SQLite: `bind_bytes` is a BLOB (reference); `sqlite::errmsg` (2026-12-08)

- **Now:** the reference's SQLite section says to bind text with
  `bind_text`; `bind_bytes` stores a BLOB, `column_text` on a BLOB is
  `Err(SqlError::Sql(20))`, and `column_bytes` reads it.
- **Then (ADR 0151):** `sqlite::errmsg(&db) -> bytes` returns SQLite's
  message for the last failed call on the connection ("no such table: t",
  "UNIQUE constraint failed: t.k"), through the shim's copy-out protocol.
  Tests `errmsg_reports_the_last_failure` and `errmsg_sanitizer_clean`
  (ASan/UBSan, leak detection).
- **Evidence:** `sqlite_bind_bytes_is_a_blob_as_documented`; the SQLite
  evaluation in `docs/ai/evaluations.md`. The capabilities drift test
  now escapes `"` and `\` as the JSON emitter does (review of 0239194).

## `()` in a type: a note, and the reference says there is no unit type (2026-12-08)

- **Now:** E0102 on `()` where a type is expected (`Result<(), E>`,
  `-> ()`) notes that Cave has no unit type: a function that returns
  nothing has no `->`, and a `Result` with no success value can be
  `Result<bool, E>` returning `Result::Ok(true)`. The reference's "Not yet
  implemented" list names the unit type with the same idiom.
- **Also (review of f108e50):** `Result::Ok(…)` or `Option::Some(…)`
  without the `use` no longer also gets "no module file" and `--dep`
  notes, which pointed away from the import; only the import note
  remains. `use Option::Some` / `use Result::Ok` (E0600) notes `use
  std::Option` then `Option::Some(...)` instead of `--dep` (review of
  e61f9a1). Neither applies when the user bound the name with `--dep
  Option=DIR` or `--dep-edge` for that name: a module may be called
  `Option` (review of d321899). An edge for another alias, as in a Quarry
  build, does not count (review of 1671855); and the std-import note is
  not offered for a name bound that way.
- **Also:** `cave capabilities` and INTERFACE.md list every edit kind: the
  ADR 0146 string-literal binding was missing from the human text, and
  the E0405 reborrow edit (29833a8) from both.
- **Closed (checked 2026-12-09):** a function whose signature fails to
  parse is no longer also reported as undefined at its call sites (E0200).
  Test: `a_bad_signature_is_not_also_undefined_at_its_calls`.
- **Evidence:** `unit_type_gets_a_note`,
  `std_enum_path_without_import_gets_only_the_import_note`; the config-validator evaluation
  in `docs/ai/evaluations.md`.

## E0309 names the `std` comparison for bytes (2026-12-08)

- **Now:** `==`, `!=` or an ordering on two `bytes` names, or `==`/`!=`
  between `bytes` and `str` names, gets a note with the call:
  `std::bytes_eq(&a, &b)`, `!std::bytes_eq(...)`,
  `std::bytes_cmp(&a, &b) < 0`, or `std::bytes_eq_str(&b, &s)`. Only for
  two plain names, where `&name` is certain to borrow, and not in a
  generic body, where the advice would break other instantiations.
  `str == str` has no `std` function and no note. The reference's
  "Coming from" table has the row.
- **Also:** ADR 0137 records the reborrow edit from 29833a8, and a
  misleading comment in `check_borrowable` is reworded (review of
  29833a8).
- **Evidence:** `bytes_comparison_names_the_std_function` (each noted
  form runs).

## E0405 offers the reborrow as an edit (2026-12-08)

- **Now:** E0405 on a bare name passed on where a `&mut` reference is
  expected carries the edit `&mut *name`, and where a `&` reference is
  expected, `&*name`. As every edit, it is kept only when the edited
  program then checks clean (ADR 0086), and withheld otherwise.
- **Evidence:** `passing_on_a_mut_ref_offers_the_reborrow_edit` (both
  edits offered and the edited programs run; withheld with another
  error left); the suppression-list evaluation in
  `docs/ai/evaluations.md`.

## `None` note; a bad indexed base reported once (2026-12-08)

- **Now:**
  - `return None` (E0200) notes `Option::None`, as `Some(...)` already
    did. No note when the program has its own `None` variant.
  - An indexed write or element borrow whose base is not a place
    (`zz[0:2][yy] = ww`, `&qq[0:2][pp]`) reports the base's error once
    and still checks the index and value. Before, the base was reported
    twice and the index not at all.
- **Evidence:** `bare_none_gets_the_option_note`,
  `indexed_target_with_bad_base_reports_once`; the repair evaluation in
  `docs/ai/evaluations.md`.

## `len` of a temporary: notes and a corrected example (2026-12-08)

- **The problem:** `len(f())`, `len("abc")` and `len(b[i:j])` are E0315
  (the operand must be a place). The call case had a note; the literal
  and slice cases had none. The reference's `len` row said
  `len("héllo")` is 6, which does not compile.
- **Now:**
  - E0315 on `len` of a string literal or of a valid byte-slice
    expression notes to bind it first. This is only for `len`: for
    `to_str`, a bound literal would still be the wrong type.
  - A slice inside `len` whose base is undefined or not a byte buffer
    now reports that error. Before, only E0315 was shown. The same now
    holds wherever a place is needed (`is_utf8(zz[0:2])`, `&x[0:1]`).
  - The `len` row states the place rule with the bound form.
- **Also:** `--help` says `check` uses only `--dep`/`--dep-edge` (it
  validates `--experimental-placement`) and `run` also ignores `--keep-c`
  (review of 4585af8).
- **Found:** in the two-module queue evaluation (docs/ai/evaluations.md).

## A missing module says where it looked and how to pass `--dep` (2026-12-08)

- **The problem:** `quartz::f()` with the package in `deps/quartz` gave
  only "E0601: module `quartz` is not available". `--help` showed `check`
  without options, and the reference showed `--dep` only for `build`.
- **Now:**
  - E0601 for a qualified reference adds "no module file `./quartz.cave`
    was found".
  - When no `--dep` or edge was involved, both E0601 and E0600 (`use`)
    add the `--dep quartz=DIR` form and the commands that take it.
  - A wrong `--dep` directory names the file there, without repeating
    the `--dep` advice.
  - The note is limited to errors in files of the importing directory, as
    for the hidden built-in file note, and appears on the first E0601 for
    each (directory, module) only.
- **Docs:** `--help` shows `check <file.cave> [options] [--json]`, and
  says `check` uses only `--dep` and `--dep-edge` of the build options
  (it validates `--experimental-placement`), and `run` ignores `-o`,
  `--emit-*` and `--keep-c`. The reference says every
  command takes `--dep` and that `--inspect` works on `--dep` packages.
- **Candidate (not done):** `--export` manifests carry no doc comments,
  though `--inspect alias::name` shows them. INTERFACE.md defines the
  manifest as the same facts as `--inspect alias` (the listing, which has
  no docs either), so adding `doc` is an additive A2 schema change.
- **Found:** in the Quartz discovery evaluation (docs/ai/evaluations.md).

## Reference: match binders, `_`, repeated names (2026-12-08)

- **Documented as they are:** every payload field needs a binder; an
  unused one is accepted; `_` is an ordinary, readable name; `Two(x, x)`
  is accepted and binds the last field (ASan/UBSan clean with owning
  payloads, both placements).
- **Open (owner):** rejecting repeated binders or reads of `_` would
  reject programs that compile today.
- **Found:** in the SPF evaluation (docs/ai/evaluations.md).

## `fs::read_all` and `fs::read_to_end` (ADR 0150, 2026-12-08)

- **Why:** the header, DSN and relay-IP evaluations each hand-wrote the
  same buffer-sizing and read loop.
- **Now:** `fs::read_all(path)` returns the whole file as `bytes`;
  `fs::read_to_end(&f, &mut out)` appends the rest of an open handle.
  Both are Cave over `read_file_status`, retry EINTR, and trap at the
  chunk that passes `i32::MAX` bytes.
- **Evidence:** e2e `fs_read_all_and_read_to_end` covers four 64 KiB
  chunks, appending after existing bytes, an empty file, ENOENT and
  EISDIR, and runs under ASan/UBSan with both placements. Both
  reference examples run.
- **Docs:** "Reading a whole file" leads with `read_all`; the loop is
  now "Reading a file in chunks".

## Unknown options name the nearest real option (2026-12-08)

- **Now:** for `build`, `check` and `run`, "unknown option `X`" adds
  "note: the nearest compiler option is `--release`, one edit away"
  when exactly one accepted option is nearest, at an edit distance of
  1 or 2 that is at most a third of `X`'s length. So `--relase`,
  `--keepc` and `--emit_c` get the note; `-v`, `-O` and `--zzz` do not.
  The note states a fact about the option list, not a guess at intent.
- **Kept in sync:** the `nearest_option_list_is_accepted` unit test
  checks that every listed option parses.
- **Found:** in review of ab53fdc.

## `cave run` says where program arguments go (2026-12-08)

- **The problem:** `cave run hdr.cave msg.eml received` failed with only
  "expected a single input file". Program arguments must follow `--`,
  and the reference said that with no `--` "no program arguments are
  passed", which reads as if extras were ignored.
- **Now:** the parser names the rejected operand ("…, but also got
  `msg.eml`"). For `cave run` only, that error and "unknown option"
  add a note: program arguments go after `--`, with the exact form.
  The note is conditional ("to pass `X` to the program"), because the
  operand may be a mistyped compiler option. `build`, `check` and
  `analyze` get the operand name but no note.
- **Docs:** the reference says an extra operand without `--` is an error.
- **Found:** in the header-unfolding evaluation (docs/ai/evaluations.md).

## E0602 names a file hidden by a built-in module name (2026-12-08)

- **The problem:** a sibling, `--dep` or `--dep-edge` file named like a
  built-in module (`http.cave`) is never loaded, because built-ins
  resolve first. `use http::get` then gave a bare E0602.
- **Now:** a note names the unused file and says to rename the module.
- **Docs:** the reference lists the twelve built-in names.
- **Found:** in review of e80235b.
- **Test:** `shadowed_builtin_module_file_is_named_on_e0602`.

## E0200 names the module function for an unqualified call (2026-12-08)

- **What:** `close(f)` with `fs` loaded notes "`fs::close` is a public
  function of built-in module `fs`: call it as `fs::close(...)`, or add
  `use fs::close`".
- **When:** only for exactly one public function of that name in a
  loaded module other than `std`. `std` keeps its own note.
- **Other modules:** the note states the fact and the condition ("if
  this module can reach `inner` …"). A module can be loaded only as a
  dependency of a dependency and be unreachable from the caller (review
  of e80235b).
- **Test:** `unqualified_module_function_call_note`.

## Assignment into a field or through a reference drops the old value (2026-12-08, ADR 0149)

- **The bug:** `h.b = nb`, `w.h.b = nb`, `*r = nb`, `*h = H {…}` and
  `*o = Option::Some(…)` leaked the old owning value: 41 bytes in 10
  allocations on the test program. Only whole-slot reassignment dropped
  first. It was found in review of dc3735a.
- **Now:** drop elaboration inserts `Drop` on the same place before such
  a store.
- **Test:** `assignment_into_field_or_through_reference_drops_old_value`
  (ASan and UBSan, both placements).

## E0510: no move out through a reference (2026-12-08, ADR 0148)

- **The bug:** `check` accepted three moves out through a dereference.
  `run` and `build` then failed with an internal compiler error (the IR
  verifier: "Move must target a whole slot"). The three forms were:
  - `let y = *r` with `r: &bytes`;
  - `take(*r)`;
  - `match *c` on an owning enum.
- **Now:** E0510 at check time. E0700 on `match c`, where `c` is a
  reference to an enum, notes `match *c` for copyable enums and "match
  it where it is owned" for owning ones.
- **Test:** `move_out_through_reference_is_e0510`.
- **Open owner question:** a non-consuming `match` through a reference.

## Entry file names that are not C identifiers (2026-12-08)

- **The bug:** `my-prog.cave` or `p1.fixed.cave` passed `check` but failed
  in the C compiler. The module name went into C identifiers unescaped.
  This broke "never zero errors for an invalid build" for valid programs.
  It was found in review of 47b1726.
- **The fix:** `sanitize` in the C backend writes such a segment as `0`,
  its hex length, `_`, then hex bytes. It stays injective, because plain
  segment lengths never start with `0`.
- **Follow-up (review of 39a65af):** a segment that starts with a digit
  (`1a.cave`) is escaped too. Before, its digits merged with the length
  prefix, so `1a::bbbbbbbbbbbbbbbbbb10cccccccccc` and
  `a30bbbbbbbbbbbbbbbbbb::cccccccccc` collided and cc rejected the
  program. `validate_fixes` also counts identical edits once in its first
  group re-check: two E0202 errors on one `let` plus a literal fix are
  now all offered.
- **Tests:**
  - unit test `sanitize_escapes_non_identifier_module_names`;
  - e2e test `entry_file_names_need_not_be_identifiers`.

## Note for a line that begins with a binary operator (2026-12-08)

- **New:** "expected …, found the end of the line" (an automatic
  terminator; "found `;`" before 2026-12-09), and
  "expected an expression, found `&&`", note when the next line begins
  with a binary-only operator: move it to the end of the previous line.
- **Test:** `leading_binary_operator_note`.

## Certified edit for a string literal where `&str` is expected (2026-12-08)

- **New (ADR 0146):** `check --json` gives E0300/E0315 on a string literal
  a certified two-edit fix: bind the literal on the line before, then pass
  `&text`. This is the most frequent first error in evaluations.
- **Withheld** where the line-start insertion cannot be certified.
- **Test:** `string_literal_argument_gets_certified_binding_edit`.

## `cave analyze` schema v8: `referent_named` (2026-12-08)

- **New:** each loan gains `referent_named`, the field-named form that
  diagnostics use (ADR 0145). `referent` is unchanged, and the human
  `--borrows` text uses the named form.
- **Test:** `analyze_json_reports_loans`.

## Borrow diagnostics name fields (2026-12-08)

- **Changed:** E0401, E0402 and E0403 now name struct fields, through
  references and arrays: `w.ps[2].y` and `ix.words`, not `w.f0[2].f1`.
  This was the review nit on be809ca.
- **Unchanged:** `cave analyze --json` `referent` keeps the positional
  `.fN` form, so the machine output is stable.
- **Test:** `borrow_diagnostics_name_fields`.

## Soundness fix: writes through a reference (2026-12-08)

- **The bug (ADR 0144):** safe Cave accepted a heap use-after-free. A
  shared borrow made through a `&mut` reference (`let a = &r[0]`, a slice
  of `r`, `&r.x`) did not block `push`, `pop` or writes through `r`.
  - It was found by independent review, and confirmed with ASan.
  - It predates M2 closure reports (cave71).
- **Fixed:** writes through `*r` are checked against loans on `r`, and
  loans through a reference keep their projection. Disjoint fields are
  still accepted.
- **Closed (2026-12-09):** a read through a reused load after a later
  exclusive loan through the same load is now checked (ADR 0144,
  amended). Test: `read_through_reused_ref_load_is_checked_against_its_loans`.
- **Open:** field-precise *exclusive* loans through references.
- **Tests:**
  - `shared_borrow_through_mut_reference_blocks_writes_through_it`;
  - `borrows_through_reference_stay_field_precise` (with ASan);
  - adversarial `write_through_reused_ref_load_is_checked_against_its_loans`.

## `std::bytes_cmp` (2026-12-08)

- **New:** `std::bytes_cmp` and a checked "Sorting byte strings" recipe
  (ADR 0143), from the address-normalization evaluation.
- **Tests:** `bytes_cmp_orders_unsigned_prefix_first`,
  `reference_sorting_bytes_example_runs`.

## Honest note for borrows through a reference (2026-12-08)

- **Changed:** a conflict with a borrow such as `&mut ix.words[0]`,
  `ix: &mut Ix`, now says it may be conservative instead of "inherent"
  (ADR 0142). Acceptance is unchanged.
- **Open:** field-precise loans through references (would need the ADR
  0036 argument re-checked).
- **Test:** `borrow_through_reference_conflict_is_not_called_inherent`.

## `fs::create_or_truncate` (2026-12-08)

- **New:** write an output file, replacing it (ADR 0141). It truncates
  only a regular file; a directory, device or FIFO is refused unchanged.
- **Docs:** the reference, SECURITY.md.
- **Test:** `create_or_truncate_writes_and_refuses_non_regular`.

## Repair notes from the JSON repair evaluation (2026-12-08)

- `to_bytes(*text)` (E0405) notes the `append_str` copy.
- An annotated integer binding mismatch (E0300) notes the initializer's
  type and both fixes (ADR 0140).
- Test: `repair_notes_for_borrowed_text_and_annotated_integer_binding`.

## `std::bytes_find_str` (2026-12-08)

- A substring search over borrowed bytes, written in Cave (ADR 0139).
- It is documented in the reference, with an example.
- Test: `bytes_find_str_execution_and_inspection`.

## Slice versus `&bytes` mismatch message (2026-12-08)

- A mismatch between a byte slice and a whole-buffer `&bytes` now names
  them apart and gives a conversion that works (ADR 0138).
- Test: `slice_and_whole_bytes_mismatch_names_them_apart`.

## Reborrow note for a forwarded `&mut` (2026-12-08)

- E0405 where a `&mut` is expected now notes the reborrow `&mut *c`
  (ADR 0137).
- The reference documents forwarding reference parameters.
- Test: `forwarding_mut_reference_note_says_reborrow`.

## Shared sequence reference write wording (2026-12-08)

- E0202 and E0402 on a sequence behind a shared reference now name it and
  its `&mut` form, such as `&S` → `&mut S`, instead of "declare it `var`"
  (ADR 0136).
- Test: `shared_sequence_reference_write_says_mut_reference`.

## Naming `File` loads `fs` (2026-12-08)

- A program that names `File` but makes no `fs::` call now builds. Before,
  it checked clean and then failed in the C compiler (ADR 0135).
- The workspace graph shows the `fs` edge.
- Test: `naming_file_without_an_fs_call_loads_fs`.

## Inferred binding type: label and note (A2, 2026-12-08)

- An integer mismatch assigning to, or returning, a local declared without
  a type now points at its initializer, with a note (ADR 0134).
- The reference documents the rule and the SQLite integer API.
- Test: `inferred_binding_mismatch_points_at_the_initializer`.

## No E0306 cascade after a failed `match` subject (A2, 2026-12-08)

- **Fix.** A `match` whose subject fails (an undefined name, a non-enum,
  or a three-part path) no longer adds "may finish without returning" for
  its function (ADR 0133).
- **Unchanged.** Other functions' genuine E0306s still show.
- Test: `failed_match_subject_does_not_add_a_missing_return`.

## Three-part path diagnostic (A2, 2026-12-08)

- `stats::Kind::Small` (or `std::Option::Some(1)`) gives one E0100,
  reported by the linker (ADR 0132).
- **Note:** names `use stats::Kind`, then `Kind::Small`, only when the
  enum and its variant are confirmed.
- **Payload:** type-checked.
- Test: `three_part_path_gets_one_error_and_a_note`.

## Built-in type import note; `File` docs (A2, 2026-12-08)

- **E0602 note.** `use fs::File` (or another built-in type name) gets a note
  saying it needs no `use`.
- **Reference.** It now gives `read_file`'s signature and documents
  `std::bytes_starts_with_str`.
- ADR 0131. Test: `use_of_builtin_type_gets_a_note`.

## JSON diagnostic order documented (A1, 2026-12-08)

- `check --json` lists diagnostics in report order, and INTERFACE.md now
  documents it. Parse errors come first, so the root cause is
  `diagnostics[0]` (ADR 0130).
- Sorting by position was tried and rejected: it put cascades first.
- Test: `json_diagnostics_are_in_report_order`.

## Literal operands take the other operand's type (A2, 2026-12-08)

- **Fixed:** a literal that fits `i64` but not `i32` next to an `i64`
  operand (`d - 9223372036854775807`) is no longer E0302.
- **Fixed:** `-5 + d` type-checks.
- **Unchanged:** `u8` with a negated literal stays an error.
- **Reference:** documents `MIN / -1` and the reassignment drop.
- Recorded in ADR 0129. Test: `literal_operand_takes_the_other_operands_type`.

## Reordering owning elements: messages and recipe (A2, 2026-12-08)

- E0315 for an owning element no longer suggests `s[i]`. The by-value
  read error names `pop`/`push`, and the reference documents the pattern
  (ADR 0128).
- There is no swap or indexed removal: recorded as an owner question.
- Test: `owning_element_messages_point_to_borrow_and_pop_push`.

## Borrow note on E0300; builtin table (A2, 2026-12-08)

- A place of type `T` passed where `&T` is expected gets a note to borrow
  it (ADR 0127).
- The reference gains a Builtin functions section, and the `args` recipe
  comment now says `&path`.
- Test: `reference_argument_gets_a_borrow_note`.

## Borrow and move notes name the reordering fix (A1, 2026-12-08)

- ADR 0126 changes three texts:
  - `explain E0402` mentions growing and moving;
  - the lexical-borrow note shows `{ ... }` and suggests doing the operation
    before the borrow;
  - E0500 notes doing the uses before the move, or passing `&v`.
- Test: `borrow_and_move_notes_name_the_reordering_fix`.

## `std::bytes_eq_ignore_ascii_case` (2026-12-08)

- An ASCII-case-insensitive byte comparison in `std`, written in Cave
  (ADR 0125). It was prompted by the email-dedup evaluation, whose agent
  had to write its own.
- Test: `std_bytes_eq_ignore_ascii_case`.

## E0505 points at the move and names the fixes (A2, 2026-12-08)

- E0505 (conditional ownership) labels the first move of the value. A note
  names the two checked fixes (ADR 0124).
- The reference also states that an index may be any integer type, and
  shows a `[bytes]` sequence.
- Test: `conditional_ownership_points_at_the_move_and_names_fixes`.

## Qualified `match` pattern: one error and a note (A2, 2026-12-08)

- `Option::Some(v) =>` gives one E0100 with a note naming the bare variant,
  and the parser recovers (ADR 0123). Before, two such arms gave six
  cascading errors.
- The reference states that patterns name the variant alone. It also
  clarifies that `&[T]` works for any element type; only sub-range slices
  are limited to `u8`.
- Test: `qualified_match_pattern_gets_one_error_and_a_note`.

## Fixed: no `<error>` type-parameter conflict (2026-12-08)

- `two(3000000000, x)` with `x: i64` gave E0302, then "E0706: type
  parameter `T` is used as both `<error>` and `i64`".
- An earlier argument that failed to type no longer counts as a binding:
  the next argument's type replaces it. The argument's own error is still
  reported.
- This also applies inside an enum instance's type argument, such as
  `Option<<error>>` (review AA1).
- Test: `failed_generic_argument_does_not_report_an_error_type_conflict`.
- Known limitation, documented in the reference: a borrow written directly
  as a generic function's argument is E0409, plus E0705 when it is the only
  source for `T`. It applies to every parameter. A bound shared reference
  works (`let r = &x`, then `f(r)`); an exclusive one cannot be passed (E0405). There
  is no ADR or test for generic reference parameters, so this is an owner
  question, not an overnight change.

## Fixed: an error in a generic argument is reported once (2026-12-08)

- A generic call or a generic variant constructor checks each argument once
  to infer type parameters, then again against the concrete type. Both
  checks reported the argument's errors, so `id(nope)` gave two E0200s, and
  `id(id(nope))` gave four.
- After a generic call or generic variant constructor is checked, exact
  repeats (same code, primary span and message) among the diagnostics it
  produced are removed (`Diagnostics::drop_repeats_since`). Nothing else is
  removed, so the same programs are rejected as before.
- A first version dropped the inference check's diagnostics instead (review
  Z1). That lost an error raised while building an enum instance: such a
  program checked clean and then panicked in codegen. It also began
  accepting programs rejected only by that check.
- Test: `errors_in_generic_arguments_are_reported_once`.

## Fixed: defining a builtin's name is E0203 again (2026-12-08)

- `fn print(...)`, `fn len<T>(...)` and the other builtin names checked
  clean, and calls silently went to the builtin. The E0203 check in
  `collect_signatures` compared the module-qualified name (`main::print`),
  so it never matched.
- It now compares the last segment, as grammar.md specifies. The same fix
  applies to `extern "C" fn` declarations (review Y1).
- `pop` is not reserved: a user `fn pop` keeps working. The reference said
  it was reserved and is now corrected.
- No Cave source in the repository defines a builtin name.
- Test: `defining_a_builtin_name_is_rejected`.

## Known limitation: an unused generic is not checked (2026-12-08)

- Found in review. `fn bad<T>(v: T) -> i32 { return undefined_name + true }`
  with no call checks clean, builds and runs.
- The same holds for unknown types in a generic's signature, for an unused
  generic enum's payload types, and for a generic used only from another
  unchecked generic.
- This is ADR 0019's documented, demand-driven design. ADR 0019 defers an
  abstract well-formedness pass.
- It conflicts with the owner's ruling that an invalid program must never
  report zero errors. It is recorded as an owner question, and the
  reference now warns about it.

## Variant note and `fix` condition (A1, 2026-12-08)

- `Ok(...)` in a function returning a non-`Result` type notes to return the
  plain value (ADR 0122).
- `capabilities --json` states when a `fix` is kept.
- Test: `variant_note_names_a_non_result_return_and_caps_state_fix_condition`.

## Binary `&` gets the bitwise note (A2, 2026-12-08)

- `a & 3` is E0100 with the ADR 0121 note, instead of a misleading E0409.
- Two statements on one line remain allowed, so `let b = a 3` checks as
  `let b = a` followed by `3`. That is recorded as an owner question.

## "Printing text" recipe (A2, 2026-12-08)

- An executed recipe for writing text to stdout with `append_str`,
  `append_i64_decimal` and `fs::write_all`.
- Linked from the "Start here" map.
- Test: `reference_printing_text_example_runs`.

## Bitwise-operator note (A2, 2026-12-08)

- `|`, `^`, `~`, `<<` and `>>` say Cave has no bitwise or shift operators
  (ADR 0121).
- The reference documents the rule.
- Test: `bitwise_operators_get_a_note`.

## `--help` layout (A1, 2026-12-08)

- Eight `--help` lines were printed in the description column instead of
  starting their own lines:
  - `--inspect`, `--export`, `--context`, `--workspace` and `--from`;
  - two `search` forms;
  - `api-diff --structs`.
- They now start in the left columns. No text changed.
- Test: `help_lines_start_in_the_left_columns` (`--help` prints to
  stderr).
- Follow-up from review:
  - The `--inspect` entry is now `alias[::name]`, and its description is
    corrected. It used to say "declared dependency" and "read-only JSON",
    but the module can also be a sibling file or a built-in (ADR 0114),
    and the output is text unless `--json` is given (checked).
  - Five option descriptions that started one column early are aligned.

## One `push` conflict; match-arm note (A2, 2026-12-08)

- A `push` on a borrowed sequence is one E0402, not two (ADR 0120).
- E0701 shows the arms to add.
- Test: `push_conflict_reported_once_and_match_arm_note`.

## `std` function note and recovery arguments (A2, 2026-12-08)

- An unimported `std` function call names `use std::f` (ADR 0119).
- `&x` arguments to a failed call get no false E0409.
- Test: `std_function_note_and_no_e0409_in_failed_calls`.

## Private-item and `to_bytes` literal notes (A2, 2026-12-08)

- E0602 notes when the item exists but is not `pub` (ADR 0118).
- `to_bytes("…")` names the bind-first idiom.
- The Modules section states the visibility rules.
- Test: `private_item_and_to_bytes_literal_notes`.

## Call-result note and no `&<error>` cascade (A2, 2026-12-08)

- E0315 on a call result names the bind-first idiom, and the follow-on
  `found &<error>` mismatch is gone (ADR 0117).
- The stale `crypto` "no hashing yet" line is corrected.
- Test: `call_result_as_place_gets_a_note_and_no_cascade`.

## `explain E0200` and SQLite runtime errors (A2, 2026-12-08)

- `cave explain E0200` names the common causes: a misspelling, a missing
  module path or `use`, `break`/`continue`, or a bare `Ok(..)`.
- The SQLite recipe says which call can stop the program (`column_int` on
  a lost row).

## Executed SQLite recipe (A2, 2026-12-08)

- The language reference gains "Using SQLite": a complete program that
  reuses a prepared statement, reads rows in a step loop, and checks every
  call.
- `reference_sqlite_example_runs` executes it.
- From the `sqlite` evaluations, including a Haiku rerun with no compile
  errors.

## Reference navigation (A2, 2026-12-08)

- The language reference opens with a "Start here" map. Its links are
  checked against the headings. It states `main`'s exit-status rule and
  links `args` to `std::parse_i64_decimal`.
- From the `minmax` evaluation.

## Executed reference example: structs in a sequence (A2, 2026-12-08)

- The language reference gains "Parsing lines into a sequence of structs",
  which `reference_struct_sequence_example_runs` extracts and runs (ADR
  0113 follow-up).
- Two reference examples are now executed by the suite.

## Module listings in linear time (A2, 2026-12-08)

- `--inspect <module>`, `--context` and `--workspace` no longer rescan the
  file for each declaration (ADR 0116).
  - 6000 declarations: 0.34 s / 1.16 s → 0.046 s / 0.048 s (human / JSON,
    release).
  - The output is byte-identical to the previous build.
- Test: `line_index_matches_whole_file_scans`, an oracle test against the
  old scans.

## Closed output pipe (CLI, 2026-12-08)

- `cave … | head` no longer panics. A closed stdout or stderr is a quiet
  exit 141 (ADR 0115).
- Test: `closed_stdout_is_a_quiet_sigpipe_exit`.

## `--inspect` names the built-in modules (A2, 2026-12-08)

- `--inspect` with no value, and an unknown module's out-of-scope detail,
  list the built-in modules (ADR 0114).
- Test: `inspect_names_builtin_modules`.

## Struct-element note and E0315 explanation (A2, 2026-12-08)

- E0315 for a field of a sequence element names the element borrow (ADR
  0113), and `explain E0315` covers every use of the code.
- Test: `struct_element_projection_gets_a_note`.

## `break`/`continue` note and a checked read loop (A2, 2026-12-08)

- E0200 for `break`/`continue` names the flag idiom (ADR 0112).
- The reference's "Reading a whole file" example is extracted and run by
  `reference_read_whole_file_example_runs`.
- Test: `break_and_continue_get_a_note`.

## Bare variant-call note (A2, 2026-12-08)

- E0200 for a bare `Ok(..)`, `Err(..)` or `Some(..)` call carries a note
  naming the enum path (ADR 0111).
- Test: `bare_std_variant_call_gets_a_note`. The language reference states
  when `use std::Result` is needed.

## String-literal note (A2, 2026-12-07)

- E0300 for a string literal where `&str` is wanted, and E0315 for `&"…"`,
  carry a note giving the bind-then-borrow idiom (ADR 0110).
- Test: `string_literal_for_str_ref_gets_a_note`. The language reference's
  cross-language table has the row.

## Context bundles list other-module types (A2, 2026-12-07)

- `--context` bundles carry `external_types` (sorted qualified type paths
  the public API uses) and `external_how_to` (ADR 0109). `complete` no
  longer reads as covering them.
- Test: `context_lists_external_types`.

## Doc comments in `--inspect` (A2, 2026-12-07)

- `--inspect` JSON (one symbol, or each declaration of a module listing)
  carries `doc`: the `///` lines directly above the declaration, or `null`.
  Human output prints them escaped (ADR 0108).
- Export, context and search manifests are unchanged.
- Test: `inspect_reports_doc_comments`.

## Notes for modules loaded elsewhere (A2, 2026-12-07)

- E0600 and E0601 carry a note when exactly one file of the missing module's
  name was loaded through another module (ADR 0107). The note names the file,
  its workspace id and the `--dep` binding that would reach it (under
  `--dep-edge`, "declare it as a dependency"). It is not a fix.
- `cave check|build|ir|analyze|capabilities --help` prints the help.
- The entry is never offered in the note, since binding to it would be a
  cycle. A path that needs escaping gets the hint without a command.
- A non-UTF-8 argument to these commands is a usage error (exit 2). It used
  to panic.
- Tests: `unseen_module_loaded_elsewhere_gets_a_note` and
  `command_help_flag_prints_help`.
- Origin: the A2 multi-module evaluation (`docs/ai/evaluations.md`).

## Module-scoped queries from any module (A2, 2026-12-07)

- `cave analyze … --from <id>` (also through `quarry analyze`) resolves the
  `--inspect`, `--export` or `--context` alias in the scope of the
  workspace-graph module `<id>` (ADR 0106). It reuses the loader (for the
  module's file) and the loader-ordered resolver (ADR 0095). Output schemas
  are unchanged.
- The query is listed in `cave --help`, `capabilities` (the invoke strings),
  INTERFACE.md and quarry usage.
- Test `module_scoped_queries_from_another_module`:
  - every recorded import agrees with the query, by source fingerprint;
  - two packages' `fx` are kept apart;
  - a scoped edge to a library's directory is honoured;
  - six usage errors;
  - Quarry forwarding.

## Records release packaging (A3, 2026-12-07)

- `packages/records/package.sh <dir>` stages a relocatable release (ADR 0105):
  `bin/records`, `smoke.sh`, an example `records.service`, DEPLOY.md, the
  runtime library list, BUILD-INFO and `MANIFEST.sha256`.
- `records backup <db> <dest>`: `VACUUM INTO` into an exclusively created
  file, with the copy checked. `records` with no arguments lists every
  command.
- Test `records_package_stages_relocates_and_operates`:
  - staging, refusal of an existing destination, and byte-identical
    rebuilds;
  - relocation and `smoke.sh`, and tamper detection;
  - serving from the moved stage, backup while serving, restart (records and
    sessions kept), and restore;
  - backup refusals.
- Rehearsed on the clean Debian 13 box:
  - **Build:** the compiler and stage built in 14.7 s.
  - **`smoke.sh`:** OK after the stage was moved.
  - **Unit checks:** `systemd-analyze verify` was clean, and
    `systemd-analyze security` rated exposure 1.5. The unit was not run (that
    needs root).
- **Observed limit:** a stage built on this Gentoo host fails on Debian with
  "CPU ISA level is lower than required", so build on the target.
  `smoke.sh` now reports this.
- Also, `5482b17`: the SMTP e2e test servers write their capture before
  replying. Under load, `tls_smtp_starttls_upgrades_and_delivers` failed once
  in the clean-clone gate of 0fc4f52, and passed on rerun.

## Records ownership (A3, 2026-12-07)

- Records owned by users (ADR 0104; ADR 0098 slice 6):
  - `records.owner_id`, bound in every query;
  - deny by default: a GET or POST under `/records` without a signed-in user
    is 303 to `/login`, a JSON 401, or a 401;
  - another user's record is the same 404 as a missing one, audited as
    `authz_denied`;
  - a pre-0104 table is migrated with unowned rows, and
    `records claim <db> <user>` assigns them.
- Tests: `records_owners_are_isolated` and
  `records_migrates_and_claims_unowned_records`. Every Records test now signs
  in through the real routes, and all 47 pass. 10 mutants of the ownership
  code are killed.
- Not yet: multi-member tenants and roles (A4), and TLS.

## Records users, sign-in and sign-out (A3, 2026-12-07)

- Records has users (ADR 0103; second half of ADR 0098 slice 5):
  - `records adduser <db> <user>` reads the password from stdin;
  - `GET /login`, `POST /login` and `POST /logout`;
  - rotation on sign-in, and at most 10 sessions per user;
  - per-username backoff after 5 failures (1 s doubling to 900 s, 429), with
    unknown names verified against a dummy hash;
  - a bounded `audit` table without secrets.

  At the cap, anonymous sessions are now evicted (least recently seen
  first), so a crawler can no longer lock out the sign-in form. An ADR 0101
  `sessions` table is migrated at startup.
- Tests in records_app.rs:
  - `records_login_logout_throttling_and_audit`;
  - `records_migrates_adr_0101_sessions_table`;
  - `records_sessions_and_csrf` updated for eviction.

  All 45 Records tests pass.
- Not yet: per-user records (slice 6), per-client limits (no peer address
  yet), password change and reset.

## `password` built-in: Argon2id (A3, 2026-12-07)

- New built-in `password` (ADR 0102; first half of ADR 0098 slice 5).
  `hash`, `verify` and `needs_rehash` use Argon2id through OpenSSL 3.2+
  `EVP_KDF`, with canonical PHC strings and the defaults m = 19,456 KiB, t = 2
  and p = 1. The PHC format, bounds and comparison are written in Cave, and
  the C shim is one KDF call. Using `password` links `-lcrypto`.
- Tests (e2e):
  - `password_hashes_verifies_and_refuses_malformed_hashes`: the reference
    PHC vector, round trips, length bounds and 27 malformed strings;
  - `password_unsupported_and_failure_are_errors`: test doubles;
  - `password_program_is_sanitizer_clean_and_links_libcrypto`;
  - the inventory now lists `password`.
- Next: users, login, logout and rotation in Records, with attempt limits and
  audit events.

## E0505 at a block end points at the closing brace (diagnostics, 2026-12-07)

- E0505 (an owner moved on some paths but not others) at the end of a block
  scope used to carry an empty span, so it pointed at line 1, column 1. It
  was found while writing ADR 0101. The scope-end `StorageDead` now carries
  the span of the block's closing `}` (`TBlock::close_span`), for block locals
  and match-arm binders. Match-arm binder slots now carry their source names,
  so the message names `payload` rather than `_4`. Code generation does not
  use slot names.
- Test: `conditional_cleanup_at_block_end_points_at_the_closing_brace` (e2e).
- Visible effect on facts: `cave ir`, `cave analyze` and `analyze --json`
  (still schema 7) now give named match-arm binders their source name in
  `slots[].name`, where it was `null`, and in loan referents, where it was
  `_N`. A `_` binder stays unnamed. Generated C is unchanged.

## Records sessions and CSRF (A3, 2026-12-07)

- The Records app has anonymous server-side sessions and CSRF protection on
  every POST (ADR 0101; slice 4 of ADR 0098):
  - a `sessions` table that stores `sha256(id)` and a CSRF token;
  - 30-minute idle and 12-hour absolute expiry;
  - an expired-row sweep on creation and a 10,000 live-session cap (503).

  Create, update and delete return 403 without a live session, a matching
  `csrf` field and an own or absent `Origin`.
- Follow-ups from the review of e31ced8:
  - Granite classifies the session cookie from the raw `Cookie` field
    (`session_cookie_in_header`), so a repeat cannot hide past the 64-pair
    parse cap or behind malformed pairs;
  - `Origin: null` is always refused;
  - token-alphabet boundary tests;
  - the digest sanitizer test skips only when the toolchain cannot sanitize a
    libcrypto program.
- Tests:
  - `records_sessions_and_csrf` (crates/cave-cli/tests/records_app.rs);
  - all 42 existing Records tests, now through a session-aware client;
  - new cases 50–57 in `session_helpers_classify_compare_and_serialize`.
- Known limit: the global cap can be held by a crawler (ADR 0101). Audit
  events start in slice 5.
- Next: passwords (Argon2id via OpenSSL `EVP_KDF`), login, logout and
  rotation (ADR 0098 slice 5).

## Granite session-cookie and CSRF helpers (A3, 2026-12-07)

- Granite gains session-cookie and CSRF helpers (ADR 0100; slice 3 of
  ADR 0098):
  - `request_session_cookie`;
  - `set_session_cookie` / `clear_session_cookie` with
    `Path=/; Secure; HttpOnly; SameSite=Lax`;
  - `csrf_matches`;
  - `origin_allowed`.

  The helpers store nothing.
- Tests in `crates/cave-cli/tests/granite_session.rs`:
  - `session_helpers_classify_compare_and_serialize` (30 pure cases; a
    mutant in which `csrf_matches` always returns true fails it);
  - `session_helpers_on_real_requests` (the loopback wire format, and
    distinct ids).
- Next: sessions and CSRF in the Records app (ADR 0098 slice 4).

## `digest` built-in: SHA-256 and HMAC-SHA-256 (A3, 2026-12-07)

- `digest::sha256`, `digest::hmac_sha256` and `digest::to_hex` come from
  OpenSSL libcrypto through a header-checked shim (ADR 0099; slice 2 of
  ADR 0098).
  - `-lcrypto` is linked only when the program uses `digest`.
  - An OpenSSL failure is returned as `Err(Failed)`.
- Tests:
  - `digest_sha256_and_hmac_match_published_vectors` (FIPS 180-4, RFC 4231
    cases 2 and 6, empty key);
  - `digest_failure_is_an_error_not_a_partial_digest`;
  - `digest_program_is_sanitizer_clean_and_only_digest_users_get_openssl`.
- Next: Granite session and CSRF helpers (ADR 0098 slice 3).

## `crypto` built-in: OS randomness and constant-time equality (A3, 2026-12-07)

- `crypto::random_bytes(n)`, `crypto::token_hex(n)` and `crypto::equal(a, b)`
  are the first prerequisites for sessions and CSRF (ADR 0097).
  - Randomness comes from `getrandom(2)`, retried on short reads and `EINTR`.
  - Bad lengths are rejected before any system call.
  - A kernel failure is reported as `Os(errno)`, never replaced by a weaker
    source.
  - `equal` does not exit early. Its constant time is best effort at the C
    level, not formally verified.
- Tests:
  - `crypto_random_bytes_tokens_and_equality`;
  - `crypto_random_failure_is_reported_not_replaced` (a shim double that
    returns `-ENOSYS`);
  - `crypto_shim_retries_and_reports_getrandom_errors` (a scripted
    `getrandom`: EINTR, a short read, known bytes, EIO);
  - `crypto_random_bytes_accepts_exactly_the_maximum`;
  - `crypto_program_is_sanitizer_clean` (ASan/UBSan);
  - `capabilities_builtin_inventory_and_inspection`, which now lists `crypto`.
- The A3 security design is ADR 0098, and the living threat model and slice
  plan are in `docs/ai/SECURITY.md`.
- Next: the `digest` built-in (SHA-256 and HMAC-SHA-256 through OpenSSL
  libcrypto).

## Workspace graph (A2, 2026-12-07)

- `cave analyze <entry> --workspace` and `quarry analyze --workspace` (ADR 0096)
  report every module one load reaches, in load order.
  - For each module: `id`, `name`, and `resolved_by` (entry, built-in,
    scoped-edge, global-dep or same-package).
  - Also its file, its `fnv1a64` source fingerprint, and the names of its public
    functions, structs and enums.
  - It also lists every `(from, alias, to)` import binding.
- The loader records these facts while it loads, so they match a build. The graph
  is reported even when the program has errors, with their count.
- Also from slice 1's approval nits:
  - a keyword is no longer accepted as a module alias in read-only queries
    (`cave_syntax::lexer::is_identifier`);
  - the path-alias test now checks for `out-of-scope` and exit 0;
  - the INTERFACE `module-source-unreadable` row covers siblings.
- Tests:
  - `workspace_graph_reports_loaded_modules_and_bindings`;
  - `identifier_predicate_matches_the_lexer` (unit);
  - the extended `readonly_queries_resolve_sibling_modules_in_loader_order`.
- Per-module queries resolve from the entry's scope only. A dependency's own sibling appears in the graph but is `out-of-scope` by name (first review; documented).
- Next: a byte budget for the workspace graph, or the A3 security design.

## Module-scoped read-only queries (A2, 2026-12-07)

- `--inspect`, `--export` and `--context` now resolve an alias in the build loader's
  order (ADR 0095): built-in, scoped `--dep-edge`, global `--dep`, then a sibling
  `<alias>.cave` in the entry's directory.
- The app's own modules can be inspected, exported and bundled as context.
- A declared dependency named like a built-in no longer makes inspection describe
  a module the build never loads.
- Tests:
  - new: `readonly_queries_resolve_sibling_modules_in_loader_order`;
  - updated: `capabilities_builtin_inventory_and_inspection`,
    `readonly_entry_path_spellings_share_scoped_binding`,
    `inspect_fingerprints_parsed_source_snapshots`.
- Only an identifier names a module: path-shaped aliases are `out-of-scope` (first review finding).
- Verified on a clean clone: fmt and clippy clean, full workspace tests pass (counts in `~/handoffs/cave-2026-12-07/autonomous/`).
- Next: a workspace graph query (every loaded module and its import edges).

## Compatibility corrections before promotion (A1, 2026-12-07)

On top of the audited checkpoint `60dfcc8`, programs valid under the documented
grammar and module rules keep their meaning again:

- **Foreign-syntax diagnostics from one documented reading (ADR 0094).**
  - Each source file is read once (one snapshot, including `/dev/stdin`) and parsed once under the documented grammar. A block is a sequence of statements, and two statements may share a line (`docs/spec/grammar.md`), so with a local `or`, `let c = a or true` is `let c = a`, `or`, `true` and compiles with that meaning.
  - The parser keeps only rules for forms the documented grammar never accepts: `let mut` (with its `var` fix), `name++` and `name :=` at the start of a statement.
  - `cave_syntax::refine` rewrites a diagnostic the documented check already produced *at* a foreign construct into the clearer E0100 message:
    - E0200 for `and`/`or`/`not` between operands on one line, or a parse error on that word;
    - E0200 for `elif` right after the `}` of an `if` block;
    - E0200 for `for` followed by `x in`;
    - E0200 for `name` followed by `!(` or `![`;
    - a parse error at `.f(` or `.f()`, or E0316/E0317 on `recv.f` followed by `(`.
  - It never adds an error. It removes only the construct's own cascades:
    - a `for` loop's undefined `in` and loop variable at its header;
    - a macro's parse error at a top-level comma of its argument group, and its `!`-operand type error. Errors nested inside the arguments, as in `m!(f(1))` or `m!(print(1 + ))`, stay.
  - These diagnostics carry **no** repair edit, whether the construct is `and`/`or`/`not`, `elif`, `for`, a macro or a method call (ADR 0094 §4).
    - A word the documented check rejects can always also be removed: `let c = true or hit()` without `or` is two statements that run `hit()`. So which repair was meant is never certain.
    - Six independent reviews found a counterexample to each syntactic certainty test in turn.
    - `let mut` keeps its `var` edit. Delimiter edits are kept when the edited file parses.
  - A qualified reference records its module edge even when the item is missing, so a misspelled item cannot hide an E0604 cycle.
  - `a::X` in an expression, naming a variant of the file's own `enum a` with no `use a`, does not load a module `a`. A qualified type such as `&a::T`, or a struct literal such as `a::T { … }`, always does.
  - The missing `use std::Option`/`use std::Result` repair is offered only when the path names a real variant (`Some`/`None`, `Ok`/`Err`) outside a struct literal.
  - The documented parser stops at the first `and` of `a and b and c`. The second is reported once the first is repaired.
  - Invalid programs get the documented parser's recovery, so a `for` loop over a name can also show the struct-literal parse errors that recovery produces.
  - Read-only tools (inspect, manifest, context) use the same single parse.
  - Tests:
    - `documented_grammar_programs_keep_their_meaning`;
    - `single_reading_never_advises_on_valid_statements` (third-review programs: piped stdin, `p.x (5) missing`, `flag!(true) missing`, same-line propagation, `true or` at a line end, a macro beside an import cycle);
    - `refinement_keeps_independent_errors_and_withholds_uncertain_edits` (fourth-review programs);
    - `certainty_considers_the_whole_line_and_local_enums_are_not_modules` (fifth-review programs);
    - `qualified_types_load_modules_and_word_diagnostics_carry_no_edit` (sixth-review programs);
    - `struct_literals_load_modules_and_macro_groups_keep_nested_errors` (seventh-review programs);
    - `std_repairs_need_a_variant_position_and_macro_commas_need_an_operand` (eighth-review programs);
    - `refinement_follows_the_parsers_reading_of_comments_names_and_receivers` (ninth-review programs);
    - `refinement_respects_declarations_fields_conditions_and_whole_names` (tenth-review programs);
    - `receivers_operands_and_repairs_follow_the_parsers_reading` (eleventh-review programs);
    - `edits_check_bindings_and_arity_and_names_stay_names` (twelfth-review programs);
    - `edits_are_validated_by_rechecking_and_local_enums_load_no_module` (thirteenth-review programs; every machine-applicable edit is now validated by re-checking the edited snapshot);
    - `edits_need_a_clean_recheck_and_generics_are_not_certified` (fourteenth-review programs; an edit is certified only when the re-checked program is error-free, alone or with all offered edits; none inside generics);
    - `repaired_generics_array_lengths_and_macro_spellings_are_respected` (fifteenth-review programs);
    - `words_after_types_patterns_and_at_not_keep_the_parser_message` (sixteenth-review programs);
    - `rechecks_never_abort_the_check_and_every_arm_pattern_is_a_pattern` (seventeenth-review programs);
    - `deep_programs_and_their_rechecks_do_not_overflow_and_elif_lines` (eighteenth-review programs);
    - `address_space_limits_do_not_abort_the_check` (nineteenth- and twentieth-review programs; re-checks run in a child process);
    - `nesting_depth_reaches_the_base_compilers_on_an_8_mib_stack` (twentieth-review depths for ten nesting kinds, valid and with an edit-bearing error);
    - `process_limits_do_not_abort_the_check` (twenty-first-review program; skipped without unprivileged user namespaces);
    - the review-round tests listed below;
    - the `refine` unit tests.
  - Whether these forms should become errors needs a grammar ADR. That decision is the owner's.
- **Repair edits only when certain (ADR 0086).** `elif_repair_is_offered_only_when_certain` pins `fix: null` for `elif`. `boolean_word_repairs_and_controls` applies the operator each message names, one round at a time, until the program runs. It also covers `if not not` with a local `not`, and a local `or` beside an unrelated E0300: only E0300 is reported, and fixing it alone prints the old result.
- **Struct literal evaluation order (owner ruling, 2026-12-07).** Struct field initializers now run in the order written, as specified. Earlier compiler versions evaluated them in field declaration order. Programs with side effects in initializers may observe a different execution order. (`de4dcc3`; `docs/spec/semantics.md` already specified written order at `176e4e4`.)
- **Self-qualified references are not import cycles.**
  - `a::f()` inside `a`, and `foo::count()` inside entry `foo.cave`, compile again: 6 and 99.
  - An entry named like an embedded module (`args.cave`) resolves its own `args::count()` to its own declaration (99), as before `2323ce0`. Items it does not declare still reach the embedded module, so `std.cave` with `use std::Option` still runs (42).
  - `use main::f` inside `main` is a duplicate declaration (E0603), as before.
  - Cycles between distinct modules, through `use` or qualified references, stay E0604. ADR 0017 loads every module named by a `use` or qualified reference "with cycle detection". The `qualified-call` case of `modules_explicit_import_cycles_are_deterministic_and_block_build` is the executable example; the base compiler ran it and printed 20. Whether cross-module function recursion should be allowed without an import cycle is an owner decision.
  - A private item is visible to its own module by qualified name too (private `count` in `args.cave` → 99).
  - When every `tls::item` (or other embedded-module name) in such an entry names its own declaration or a variant of its own `enum tls`, and it has no `use tls`, the embedded module is not loaded, so no native library (`-lssl`, `-lcrypto`, curl, sqlite) is linked for it.
  - Tests: `self_qualified_references_resolve_to_the_module_itself`, `private_self_qualified_items_and_native_modules_stay_local`.
- **Length boundary.**
  - `len` traps with `length exceeds i32::MAX` (exit 134) for a sequence or slice longer than 2147483647, and returns 2147483647 exactly.
  - `push` does not check the bound.
  - `checked_len_c_boundary_without_allocation` compiles the emitted C check against synthetic lengths (no 2 GiB allocation). It skips only when `cc` is absent; generated C that fails to compile fails the test. `checked_len_boundary_never_truncates` pins the interpreter.
  - Whether `push` should trap as soon as the length passes `i32::MAX`, or `len` should become `i64`, is an owner decision.

`docs/ai/language-reference.md` records the grammar compatibility and length rules. It also replaces the stale `and`/`or`/`not` and `println!` rows in the cross-language table.

Three independent reviews (OpenAI Codex) rejected the earlier two-reading
compatibility layer (`14814c3`–`85353cc`), which checked each program with and
without the foreign rules and merged the reports. ADR 0094 replaces it. Each
finding from those reviews keeps a regression test:
`valid_juxtaposition_beside_an_error_in_the_same_line_is_left_alone`,
`qualified_use_of_a_foreign_word_never_gets_an_operator_edit`,
`delimiter_repairs_are_validated_under_the_documented_grammar_too`,
`symbol_inspection_reads_modules_valid_under_the_documented_grammar`,
`private_self_qualified_items_and_native_modules_stay_local`,
`documented_report_names_the_right_file_and_keeps_cycles`,
`valid_multiline_field_read_is_not_reported_as_a_method_call`,
`word_and_elif_edits_are_withheld_when_they_would_not_repair`,
`single_reading_never_advises_on_valid_statements`,
`refinement_keeps_independent_errors_and_withholds_uncertain_edits`,
`certainty_considers_the_whole_line_and_local_enums_are_not_modules`,
`qualified_types_load_modules_and_word_diagnostics_carry_no_edit`,
`struct_literals_load_modules_and_macro_groups_keep_nested_errors`,
`std_repairs_need_a_variant_position_and_macro_commas_need_an_operand`,
`refinement_follows_the_parsers_reading_of_comments_names_and_receivers`,
`refinement_respects_declarations_fields_conditions_and_whole_names`,
`receivers_operands_and_repairs_follow_the_parsers_reading`,
`edits_check_bindings_and_arity_and_names_stay_names`,
`edits_are_validated_by_rechecking_and_local_enums_load_no_module`,
`edits_need_a_clean_recheck_and_generics_are_not_certified`,
`repaired_generics_array_lengths_and_macro_spellings_are_respected`,
`words_after_types_patterns_and_at_not_keep_the_parser_message`,
`rechecks_never_abort_the_check_and_every_arm_pattern_is_a_pattern`,
`deep_programs_and_their_rechecks_do_not_overflow_and_elif_lines`,
`address_space_limits_do_not_abort_the_check`,
`nesting_depth_reaches_the_base_compilers_on_an_8_mib_stack`,
`process_limits_do_not_abort_the_check`, and the C boundary test.

Verification results for this commit are recorded in its commit message and the
handoff, from a clean clone outside any sandbox. The saved overnight baselines
pass against this compiler except cases whose expectations encoded the audited
range's parser rules:
- two `words` cases that rejected `a or true` with a local `or` (they now match
  the documented grammar: no diagnostics);
- `and_twice`, which now reports one `and` per check;
- the `and`/`or`/`not`/`elif` cases that expected a repair edit: they now report
  the same message with `fix: null` (`evalrep2`'s `repair-elif` grades as a
  build failure because its harness applies the compiler's edit);
- `for_seq`, which also shows the documented recovery's parse errors, and
  `repair-method-call`/`repair-for-loop`, which differ in diagnostic order or
  recovery cascades.

The handoff lists each superseded expectation.

## Single diagnostics for common foreign syntax (A1, 2026-12-07)

*Superseded in part by ADR 0094 (above): only `let mut` keeps a repair edit;
`and`/`or`/`not` and `elif` diagnostics now have `fix: null`.*

`cave check --json` recognizes common foreign syntax and emits E0100 diagnostics.
Adjacent `let mut` is identified as a likely `var` declaration and `elif` as
`else if`; `and`, `or`, and `not` suggest `&&`, `||`, and `!`. These cases have
fixes when the tokens are unambiguous. If a comment separates `let` and `mut`,
the mutable-binding suggestion has `fix: null`. Method calls, macro calls,
`for ... in`, `++`, and `:=` receive diagnostics without fixes. Each occurrence
can produce its own diagnostic; malformed input such as an unclosed block can
also produce a closing-delimiter diagnostic.

`eval_foreign_syntax_repairs_match_compiler` checks the `repair-let-mut`,
`repair-elif`, `repair-method-call`, and `repair-for-loop` evaluation fixtures.
Applying the compiler edit repairs the first two; the method-call and for-loop
fixtures use reference rewrites. The language subset and repair suggestions are
limited to these tested cases.

`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` failed in
`comparison_rejects_incomplete_client_samples`: sandbox socket creation returned
`PermissionError: Operation not permitted`; subsequent workspace tests did not
run. The `request_header_values` loopback assertions were not reached because
the workspace run stopped earlier.

## Short-circuit operands in calls and places (A3, 2026-12-07)

Short-circuit expressions used in call arguments and place operands preserve
evaluation order and skip the right operand when `&&` or `||` determines the
result. Scalar call arguments are saved across control-flow branches for both
value-returning and unit calls. Place indices and slice bounds, assignment
values, compound-assignment values, and call operands continue to evaluate in
source order. The focused tests cover interpreter behavior and native default
and release execution.

`operand_borrow_controls` keeps legal shared borrowing around short-circuit
arguments and verifies that overlapping mutable/shared-mutable borrows remain
rejected with E0401, and access during a mutable borrow remains rejected with
E0403. `place_operands_preserve_borrow_rejections` retains E0403 and E0402
rejections for conflicting place and slice borrows. No borrow rule is relaxed.

Granite's `request_header` performs whole-name ASCII case-insensitive lookup.
It returns `Absent`, `One`, or `Repeated`; an empty or non-token name returns
`Absent`, and `One` contains an owned value trimmed of surrounding spaces and
tabs. The `request_header_values` test exercises case folding, empty and repeated
values, trimming, and absent names over loopback sockets, but its assertions did
not run in this workspace invocation because the earlier test failure stopped
the suite.

`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` failed at
`comparison_rejects_incomplete_client_samples` because sandbox socket creation
was denied (`PermissionError: Operation not permitted`); later tests did not run.

## Immutable local assignment repair (A3, 2026-12-06)

E0202 now offers a fingerprinted `let`-to-`var` edit for an assigned local
binding in the same file. Parameters, match bindings and immutable sequence
element writes retain `fix: null`; human diagnostics and automatic application
are unchanged. Offline repair-preview validates and previews the replacement as
well as the existing delimiter insertion.

`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D
warnings`, and the focused `immutable_local_repair_candidates` and
`repair_preview_end_to_end_and_validation` e2e tests passed. `cargo test
--workspace` stopped at `bench_magma_failures` because the sandbox denied socket
creation (EPERM); subsequent workspace tests did not run. Git status is
unavailable because the worktree gitfile points to a missing repository.

## Generic function instance name collisions (A3, 2026-12-06)

A requested generic function instance whose resolved name matches an ordinary
function in the same module now reports E0201 at the request, with related spans
for both declarations and a rename suggestion. Names in distinct modules and
unrequested spellings remain legal. Repeated requests still reuse one instance;
checking continues after a collision so nested requests and independent body
diagnostics are retained. The diagnostic prevents lowering and native builds.

`cargo test -p cave-cli --test e2e generic_function_ -- --nocapture` passed all
three tests: both declaration orders in human and JSON check output, build with
an unavailable compiler and no output artifact, native controls for distinct
names and modules, repeated calls, an uninstantiated i32 spelling, and nested
collision recovery. `cargo fmt --all -- --check` and `cargo clippy --workspace
--all-targets -- -D warnings` passed. `cargo test --workspace` stopped in
`bench_magma_failures`: the sandbox denied socket creation (`PermissionError:
Operation not permitted`), so subsequent tests did not run. Independent review
and compiler specialist assessment found no remaining scoped issue after the
recovery adjustment. Git status and complete diff were unavailable because the
worktree gitfile points to a missing repository.

## Scalar array elements across short-circuit control flow (A3, 2026-12-06)

Fixed-array element lists now save scalar elements in temporary slots and reload
them after evaluating the list, so later short-circuit branches do not carry
block-local values across blocks. Evaluation remains left to right and repeat
expressions still evaluate their operand once. Non-scalar elements and call
argument lowering are outside this slice; the IR verifier and diagnostics are
unchanged.

`cargo test -p cave-cli --test e2e scalar_array_elements_survive_short_circuit
-- --nocapture` passed the interpreter and native default and release traces,
covering evaluated and skipped `&&` and `||` operands, first-element branching,
straight-line evaluation and repetition. The existing
`fixed_array_repeat_and_aggregate_copies` regression passed unchanged in verified
IR and both native modes. `cargo fmt --all -- --check` and `cargo clippy
--workspace --all-targets -- -D warnings` passed. `cargo test --workspace`
stopped at `bench_magma_failures` because socket creation was denied
(`PermissionError: Operation not permitted`); subsequent tests did not run.
The saved baseline script was not found in the accessible workspace or Bedrock
state, so its `--expect fixed` run remains unverified. Git status and history
were unavailable because the worktree gitfile points to an unavailable repository.

## Borrowed byte-prefix comparison (A3, 2026-12-06)

Added `std::bytes_starts_with_str(input: &bytes, prefix: &str) -> bool` for
comparing a borrowed string's UTF-8 bytes with the start of arbitrary borrowed
bytes. It guards the length before indexing, allocates nothing and exits on the
first mismatch; it is not constant-time and is unsuitable for secrets. Records
uses this helper in place of its private prefix comparison; exact equality and
route, filter and pagination logic are unchanged.

`cargo test -p cave-cli --test e2e borrowed_bytes_starts_with_str_execution_and_inspection -- --nocapture`
passed interpreter and native execution and both public inspection queries. The
first fixture run failed its borrow check after moving a string; the fixture was
corrected. `cargo fmt --all -- --check` and `cargo clippy --workspace
--all-targets -- -D warnings` passed. `cargo test --workspace` failed in
`bench_magma_failures` when the sandbox denied socket creation; later tests did
not run. `cargo test -p cave-cli --test records_app records_ -- --nocapture`
ran with the C compiler and SQLite available: 5 passed and 34 failed when the
app exited before publishing a port, including the route, filter and pagination
regressions. A direct socket probe returned `PermissionError: Operation not
permitted`; those behavior checks remain unverified in this environment. No
native prerequisite was skipped. Git status, checkpoint and diff could not be
verified because the worktree gitfile points to an unavailable repository.

## File-local diagnostic byte ranges (A3, 2026-12-06)

`check --json` primary and related locations include `byte_range`: zero-based,
file-local UTF-8 byte offsets with an exclusive end; EOF points have equal
start and end. Reversed, out-of-bounds, cross-source and non-character-boundary
spans report null. Ranges describe the retained checked snapshot, not necessarily
the current file; compare the fix fingerprint where available. Schema version 2,
repair coordinates and fingerprints, clean output, human output and exit behavior
are unchanged.

The focused serializer test, four `check_json_` end-to-end tests and the Quarry
forwarding regression passed. `cargo fmt --all -- --check` and `cargo clippy
--workspace --all-targets -- -D warnings` passed. `cargo test --workspace` stopped
at `bench_magma_failures` because the sandbox denied socket creation
(`PermissionError: Operation not permitted`); subsequent tests did not run. Git
status and diff were unavailable because the worktree gitfile points to a missing
repository.

## Rejection evaluation fixture revision (A3, 2026-12-06)

The three participant-visible rejection sources now have real line breaks and
are checked by a corpus-wide CLI regression against structured error codes E0321,
E0302 and E0506. The historical `reject-seq-in-struct` task had E0506 as its
oracle; it was retired because owning sequence fields in structs are supported.
The distinct `reject-owning-array-element` task replaces it, and the old struct
program is a positive check control. Checking alone does not prove program safety.
Concept grading and generation/repair scoring remain separate and unchanged.

`cargo test -p cave-cli --test e2e eval_rejection -- --nocapture` passed both
focused tests, including fail-closed validation and the positive control.
`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` stopped in `bench_magma_failures`
because sandbox socket creation returned `PermissionError: Operation not permitted`.
A second workspace run skipping `comparison_rejects_incomplete_client_samples`
stopped in `bench_magma_response` for the same socket denial; later tests did not
run. Git status and diff were unavailable because the worktree gitfile points to a
missing repository. No fixture programs were executed.

## Generic enum duplicate recovery (A3, 2026-12-06)

Generic enum collection retains the first variant of each name after reporting
E0314 at each repeated name. Match coverage therefore does not report a covered
spelling as missing, while a distinct unhandled variant still produces E0701.
Concrete enum recovery and valid exhaustive matching remain unchanged.

`cargo test -p cave-cli --test e2e generic_enum_ -- --nocapture` passed all
three tests, covering human and JSON diagnostics, unused and repeated
instantiations, the matched and concrete controls, a distinct missing variant,
and native execution for two types. The early implementation-environment
`cargo test --workspace` stopped in `bench_magma_failures` because sandbox
socket creation returned `PermissionError: Operation not permitted`; subsequent
tests did not run. Later Bedrock verification at `93fa958` passed
`cargo test --workspace` (795 passed, 0 failed, 1 ignored),
`cargo fmt --all -- --check`, and `cargo clippy --workspace --all-targets -- -D
warnings`; independent implementation review and compiler specialist assessment
passed. The earlier independent matched case at `34a05af` found an extra E0701,
corrected at `93fa958`; the five-case and eight-case public CLI runners passed
at `93fa958`. Git status was unavailable because the worktree gitfile points to
a missing repository.

## Lexical binding identity regression (A3, 2026-12-06)

Added end-to-end coverage for parameter shadowing across nested blocks, loop
iterations and match arms, plus public JSON diagnostics for an assignment to
the restored immutable parameter and uses of block-local and match-bound names
outside their scopes.

`cargo test -p cave-cli --test e2e lexical_binding_identity -- --nocapture`
passed both tests: checked and drop-elaborated verified IR, default and release
native execution with cc, and all three JSON diagnostic locations.
`CC=/nonexistent cargo test -p cave-cli --test e2e lexical_binding_identity --
--nocapture` passed both tests, executing the IR and diagnostic assertions and
explicitly skipping both native modes. The early implementation-environment
`cargo test --workspace` failed at `bench_magma_failures` because sandbox socket
creation returned `PermissionError: Operation not permitted`; subsequent
workspace tests did not run. Later Bedrock verification at `4b823d1` passed
`cargo test --workspace` (794 passed, 0 failed, 1 ignored),
`cargo fmt --all -- --check`, and `cargo clippy --workspace --all-targets -- -D
warnings`; independent implementation review passed. Git status and diff were
unavailable because the worktree gitfile points to a missing repository.

## Generic enum duplicate variants (A3, 2026-12-06)

Generic enum collection now reports E0314 on each repeated variant name at
its declaration, even when the template is unused, without repeating the
diagnostic for each concrete instance. Concrete enum diagnostics are unchanged.
The existing behavior of other errors arising from an invalid declaration is
unchanged.

`cargo test -p cave-cli --test e2e generic_enum_ -- --nocapture` passed both
tests: human and JSON diagnostics for unused, multiply instantiated, matched,
and concrete declarations, and check, native build and execution of exhaustive
`i32` and `bool` instances. The early implementation-environment
`cargo test --workspace` stopped in `bench_magma_failures` because sandbox
socket creation returned `PermissionError: Operation not permitted`; subsequent
tests in that gate did not run. Later Bedrock verification at `34a05af` passed
`cargo test --workspace` (792 passed, 0 failed, 1 ignored),
`cargo fmt --all -- --check`, and `cargo clippy --workspace --all-targets -- -D
warnings`; independent implementation review and compiler specialist assessment
passed. An independent matched case found an extra E0701 at `34a05af`; it was
corrected in the later recovery change. Git status and history were unavailable
because the worktree gitfile points to a missing repository.

## Recoverable UTF-8 conversion (A3, 2026-12-06)

`std::try_to_str` consumes a byte buffer and returns validated owned text or
its original unchanged bytes, without copying or allocating the payload. Valid
input can be scanned twice. Granite's required and optional text accessors use
it after their existing lookup and owned field copy; their error precedence and
empty and missing behavior remain unchanged.

`cargo test -p cave-cli --test e2e try_to_str_recovers_owned_bytes -- --nocapture`
passed checked and verified IR interpretation, default and release native runs
with cc, and the E0500 location check. `cargo test -p cave-cli --test e2e
granite_text_accessors_preserve_form_behavior -- --nocapture` passed default and
release native runs with cc. `cargo test -p cave-cli --test granite_form` passed
all 22 regressions. The early implementation-environment `cargo test --workspace`
stopped at `bench_magma_failures`: sandbox socket creation failed with
`PermissionError: Operation not permitted`; later tests did not run in that
gate. Later Bedrock verification at `3ba5b10` passed `cargo test --workspace`
(790 passed, 0 failed, 1 ignored), `cargo fmt --all -- --check`, and
`cargo clippy --workspace --all-targets -- -D warnings`; independent
implementation review passed. Git status, history, and diff are unavailable
because this worktree's gitfile points to a missing repository; the authorized
files were inspected directly. Quarry source was unchanged.

## Embedded module entry names (A3, 2026-12-06)

The shared frontend reserves an embedded module's canonical qualifier when the
entry has the same name, assigning the entry a distinct qualifier while retaining
its package-root/source-name identity. Built-in resolution and shim loading retain
their existing paths.

`cargo test -p cave-cli --test e2e embedded_entry_names -- --nocapture` passed
both check/diagnostic and native tests with cc: the same Option program as
`main.cave` and `std.cave` printed 42, and `args.cave` printed 3 for two
arguments; all exited 0. The check test also verified the entry location of an
error and a local function. With `CC=/nonexistent` the same command passed the
check test and skipped native execution. `cargo test -p cave-cli --test e2e
modules_ -- --nocapture` passed 16 tests, including human and JSON cycle
reporting, import diagnostics, visibility and package identities. The focused
`quarry_alias_reuse_across_packages_is_not_a_cycle` and
`quarry_cycle_detected_under_different_alias` e2e tests passed.

`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` failed at the existing
`bench_magma_failures` test because sandbox socket creation returned
`PermissionError: Operation not permitted`; later workspace tests did not run.
Git checkpoint, status, history and diff could not be verified: this checkout's
Git metadata points to a missing repository. The three authorized files were
reviewed directly; no dependency, unsafe code, public interface, resolution
precedence or built-in loader changes were introduced. Quarry source was unchanged.

## Borrowed byte-slice append (A3, 2026-12-06)

`std::append_byte_slice` appends directly from a shared byte-slice view into an
exclusively borrowed destination, without a temporary source buffer. Maillog
uses it for both carried chunk ranges; its 65536-byte carry limit and existing
classification and oversized-line handling remain unchanged.

`cargo test -p cave-cli --test e2e borrowed_byte_slice_append_execution --
--nocapture` passed borrow and initialization checks, drop elaboration, IR
verification, interpretation, and native default and release comparisons with
cc. Its independent expected output covers a nonempty destination, NUL and
255, a proper subrange, a full slice, both empty endpoints, and subsequent
source reads. The same command with `CC=/nonexistent` passed the IR/interpreter
path and reported native coverage skipped in that run; native coverage was
completed in the normal run. `cargo test -p cave-cli --test e2e
borrowed_append_execution_and_inspection -- --nocapture` passed, including
signature inspection. `cargo test -p cave-cli --test e2e maillog_ --
--nocapture` passed all 10 tests with cc and Python available, including the
reference comparisons across chunk sizes, oversized lines and final lines.

`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` failed in the existing
`bench_magma_failures` test when the sandbox denied socket creation
(`PermissionError: Operation not permitted`); subsequent workspace tests did
not run through that gate. Git status and diff inspection were unavailable:
the worktree gitfile points to a missing repository. No Quarry source changed,
so its release rebuild was not required.

## Struct initializer evaluation order (A3, 2026-12-06)

Typed struct initializers retain source order and declaration field indices;
lowering stages each result in a slot before assembling declaration-order
operands. Slots preserve earlier results across branches and allow drop
elaboration to clean up owning values on propagated early return.

`cargo test -p cave-cli --test e2e struct_initializer -- --nocapture` passed
the field diagnostic code/span cases and independent expected traces for
reordered, declaration-order, mixed-type, owning success and owning early-return
cases in checked, drop-elaborated, verified IR and both native modes. With
`CC=/nonexistent`, the source-order test passed the interpreter cases and
skipped native execution. `cargo test -p cave-cli --test e2e
owning_struct_moves_and_drops_runs` passed the move and replacement regression.
`cargo test -p cave-cli --test e2e struct -- --nocapture` passed 20 tests but
two sanitizer tests failed because LeakSanitizer could not run under the
environment's tracing restriction. `cargo test --workspace --exclude cave-cli`
passed. `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets
-- -D warnings` passed. `cargo test --workspace` stopped in
`bench_magma_failures` because socket creation was denied by the sandbox.
Git status and history were unavailable because the worktree gitfile points to
a missing repository. Independent implementation and compiler-specialist
assessments remain pending separately approved execution.

## Nested generic inference and nominal identity (A3, 2026-12-06)

A single-argument `Option<Result<T, i32>>` to `Option<T>` function infers
`T` from explicitly typed nested arguments. The fixture compares inferred and
explicit turbofish calls for i32 and bool Ok payloads, inner Err, and outer
None, using literal stdout and exit expectations. The verified IR path runs
borrow and initialization checks, drop elaboration and IR verification before
interpretation. JSON checker cases reject a generic `Maybe` lookalike with
E0300 at the argument and contradictory nested bindings with E0706 at the
second argument. No compiler behavior discrepancy was found.

`cargo test -p cave-cli --test e2e nested_generic_inference_and_nominal_identity
-- --nocapture` passed verified IR, both JSON cases, and native default and
`--release` with cc (Gentoo 16.2.1_p20260926 p1) 16.2.1 20260926. Initial
fixture runs failed on author-specified diagnostic expectations: E0308 was
corrected to the existing TYPE_MISMATCH code E0300, and the E0706 location was
corrected from the callee to the conflicting second argument. The expected
rejections themselves were observed in both runs.

`CC=/nonexistent cargo test -p cave-cli --test e2e
nested_generic_inference_and_nominal_identity -- --nocapture` passed the IR and
checker cases and visibly skipped both native modes. Separately,
`CC=/nonexistent target/debug/cave run /tmp/cave-no-cc-probe.cave` (a minimal
`fn main() -> i32 { return 0 }` fixture) exited 2 and reported failure to invoke
`/nonexistent`, confirming no compiler fallback.

`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` failed at
`comparison_rejects_incomplete_client_samples` in `bench_magma_failures` because
socket creation returned `PermissionError: [Errno 1] Operation not permitted`;
subsequent targets did not run. Git status, branch, history and diff were
unavailable because the worktree gitfile does not point to a valid repository;
the isolated checkout and branch identity could not be independently verified.

## Borrowed signed decimal parsing (A3, 2026-12-06)

`std::parse_i64_decimal` reads an unchanged shared byte buffer without allocation,
accepting an optional minus and ASCII digits within the i64 bounds. It checks the
negative accumulator before each multiply and subtract, including the distinct
last-digit limits, and returns `None` for malformed or out-of-range input.
The end-to-end fixture checks both extrema and adjacent overflow, leading and
negative zeroes, malformed and non-ASCII bytes, unchanged input, the existing
nonnegative parser's rejection of `-0`, and writer round trips with independent
expected strings.

`cargo test -p cave-cli --test e2e signed_decimal_parser_execution -- --nocapture`
passed with checked and verified IR interpretation (no trap) and default and
`--release` native execution. `cargo fmt --all -- --check` and
`cargo clippy --workspace --all-targets -- -D warnings` passed.
`cargo test -p cave-cli --test e2e decimal -- --nocapture` passed the signed
parser, existing nonnegative parser, and existing writer tests, but the Echo
argument policy test failed because its server could not report a port in this
socket-restricted environment. `cargo test --workspace` failed at
`comparison_rejects_incomplete_client_samples` in `bench_magma_failures`:
socket creation returned `PermissionError: [Errno 1] Operation not permitted`,
so subsequent targets did not run. Git status, history and diff were unavailable:
the worktree gitfile does not point to a valid repository.

## Checked narrowing boundaries (A3, 2026-12-06)

The AI language reference now distinguishes literal typing from runtime narrowing:
`2147483648 as i32` defaults its unannotated operand to i32 and fails with E0302
at the literal, while an explicitly i64-typed `v` passes checking and traps when
converted to i32. The focused CLI regression asserts the JSON diagnostic code and
literal span, successful JSON checking of the typed case, and native exit 134,
the conversion error, and no output after the trap. The native path ran with the
available C compiler; it was not skipped.

Owner follow-up: the matching normative examples in `docs/spec/semantics.md`
(lines 58 and 63) and `docs/adr/0029-explicit-integer-conversions.md` (lines
57–63) still list the unannotated cast as a runtime trap and need correction.

For this follow-up, `cargo test -p cave-cli --test e2e
check_json_checked_narrowing_literal_typing -- --nocapture` passed, including the
native execution. `cargo fmt --all -- --check` and `cargo clippy --workspace
--all-targets -- -D warnings` passed. `cargo test --workspace` failed at
`comparison_rejects_incomplete_client_samples` in `bench_magma_failures` because
the environment denied socket creation (`PermissionError: [Errno 1] Operation not
permitted`); subsequent test targets did not run. The failure is environmental
and is not reported as a pass.

The eight-case matrix covers i64 to i32 at -2147483648, 2147483647,
-2147483649 and 2147483648, and i64 to u8 at 0, 255, -1 and 256. Each
program prints before the cast and inside its operand, then prints the value and
success marker after the cast. Exact output checks establish one operand execution
and exclude post-trap output. Borrow and initialization checks, drop elaboration,
and IR verification precede interpretation. Accepted cases check output and exit;
invalid cases check output, exit 134 and the conversion trap, with exact native
stderr. No compiler discrepancy was observed.

`cargo test -p cave-cli --test e2e checked_narrowing_boundary_matrix --
--nocapture` passed all eight cases in verified IR, native default and native
`--release`, using cc (Gentoo 16.2.1_p20260926 p1) 16.2.1 20260926.
`CC=/nonexistent cargo test -p cave-cli --test e2e
checked_narrowing_boundary_matrix -- --nocapture` passed all eight verified IR
cases and reported both native modes skipped for each case.

For this task, `cargo fmt --all -- --check` and `cargo clippy --workspace
--all-targets -- -D warnings` passed. `cargo test --workspace` failed at
`comparison_rejects_incomplete_client_samples` in `bench_magma_failures`:
socket creation returned `PermissionError: [Errno 1] Operation not permitted`,
followed by `RuntimeError: worker: server did not report a port`. Subsequent test
targets did not run. Git status, history and diff were unavailable because the
worktree gitfile does not point to a valid repository. The following entries are
historical results from other work.

## Importer-specific explicit imports (A3, 2026-12-06)

The CLI loader classifies each referenced alias using the importing module's first
explicit `use` span. Missing explicit imports report E0600 at that use; bare
qualified references remain available to linker resolution. The regression covers
both package import orders, repeated uses, scoped hints, human and JSON locations,
and native output 7.

Worker-local verification: `cargo test -p cave-cli --test e2e
modules_explicit_import_is_scoped_to_importer -- --nocapture` passed with native
execution; `cargo test -p cave-cli --test e2e modules_ -- --nocapture` passed
16 tests, including the new bare E0601 case, shadowing, diamond and cycle controls.
`cargo test -p cave-cli --test e2e scoped -- --nocapture` passed 3 tests and
`cargo test -p cave-cli --test e2e quarry_alias_reuse_across_packages_is_not_a_cycle
-- --nocapture` passed. `cargo fmt --all -- --check`, `cargo clippy --workspace
--all-targets -- -D warnings`, and `cargo test --workspace --exclude cave-cli`
passed. `cargo test --workspace` failed at `bench_magma_failures`: socket creation
was denied (PermissionError), so subsequent targets did not run.

Independent verification: not performed. Git status, checkout identity and the
diff against checkpoint `d34101d0fb0b31576b11343f771ffce056a9d1ef` could not be
verified: the worktree gitfile points to an unavailable repository. Only the three
authorized paths were intentionally edited in this worker session.

## Fixed-array repetition and aggregate copies (A3)

The bounded CLI fixture checks that `[make(10); 3]` evaluates `make` once,
and `[make(30), make(20), make(40)]` evaluates in that order. Its fixed output
also distinguishes mutated array elements from untouched siblings and a modified
returned struct from the original argument. Borrow and initialization checks,
drop elaboration and IR verification all succeed before interpreting that IR;
the interpreter has no trap. The fixture uses only copyable scalar fields.

`cargo test -p cave-cli --test e2e fixed_array_repeat_and_aggregate_copies --
--nocapture` passed with `cc (Gentoo 16.2.1_p20260926 p1) 16.2.1 20260926`,
executing verified IR and both default and `--release` native modes.
`CC=/nonexistent cargo test -p cave-cli --test e2e
fixed_array_repeat_and_aggregate_copies -- --nocapture` passed the interpreter
assertions and explicitly reported both native modes skipped. The interpreter
and native backend share lowering, so agreement does not independently prove
lowering correct.

`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` failed in
`comparison_rejects_incomplete_client_samples`: socket creation returned
`PermissionError: [Errno 1] Operation not permitted`, and the server did not
report a port; later test targets did not run. Git status and history could not
be inspected because the worktree's gitfile points to an unavailable repository.

## Signed division and remainder boundaries (A3)

### Qualified module-cycle candidate (2026-12-06)

The linker records resolved qualified function, type and struct-literal edges alongside explicit imports, and reports E0604 with source aliases and spans using one deterministic traversal. Enum constructors retain the existing linker classification.

Verification in this environment: `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` passed. `cargo test -p cave-cli --test e2e modules_` passed 14 tests, covering the cycle fixtures, check/build rejection, module diagnostics, nominal identity, diamond and enum native controls. `cargo test -p cave-cli --test e2e scoped` passed 2 tests; `cargo test -p cave-cli --test e2e quarry_alias_reuse_across_packages_is_not_a_cycle` passed. `cargo test --workspace --exclude cave-cli` passed. `cargo test --workspace` stopped at `bench_magma_failures`: the sandbox denied socket creation (PermissionError). Independent diff review and checkpoint-bound specialist assessment remain outstanding; Git metadata points to an unavailable worktree directory, and no specialist assessment tool is available in this session.


The CLI end-to-end matrix exercises i32 and i64 minima constructed as
`-MAX - 1`: division by -1 yields the minimum, and remainder yields zero.
Four separate zero-divisor programs cover division and remainder at each width,
checking the pre-trap output, exit 134, and independent interpreter trap and
native stderr literals; exact stdout also excludes the post-trap marker. No
semantic disagreement was observed, and compiler behavior was not changed.

`cargo test -p cave-cli --test e2e signed_division_remainder_boundary_matrix --
--nocapture` passed all six cases through the IR interpreter, native default,
and native `--release` using `cc (Gentoo 16.2.1_p20260926 p1) 16.2.1
20260926`. `CC=/nonexistent cargo test -p cave-cli --test e2e
signed_division_remainder_boundary_matrix -- --nocapture` passed: it printed
`interpreter passed:` for each of `i32_min`, `i64_min`, `i32_div_zero`,
`i32_rem_zero`, `i64_div_zero`, and `i64_rem_zero`, and logged `skipping native
default and --release: <case>: no C compiler available` for each. Those native
checks were skipped only in the no-compiler run.

`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` failed in
`comparison_rejects_incomplete_client_samples`: socket creation returned
`PermissionError: [Errno 1] Operation not permitted`, followed by `RuntimeError:
worker: server did not report a port`; subsequent test targets did not run.
Git status, checkpoint and diff could not be inspected: `fatal: gitfile does not
point to a valid repository: /home/matt/.local/state/bedrock/cave/worktrees/w0/.git`.
Independent diff review therefore remains outstanding.

## Native `cave run` argument forwarding (A3)

`cave run ENTRY [options] [-- args...]` forwards the tail as OS-native
arguments to the native child. Compiler operands retain their existing arity;
non-UTF-8 compiler arguments receive a controlled diagnostic. The child gets
the original argument bytes and continues to inherit streams and working directory.

Verification here: `cargo fmt --all -- --check` and `cargo clippy --workspace
--all-targets -- -D warnings` passed. The focused delimiter parser, diagnostics,
help and failure tests passed. The native direct-versus-run comparison executed
with a C compiler and passed, including the Unix non-UTF-8 case, stderr, working
directory and nonzero status. Frontend, missing-main and C compiler failure paths
were exercised; an IR verification failure was not induced by the fixture. The
workspace test gate failed in `comparison_rejects_incomplete_client_samples`:
socket creation returned `PermissionError: [Errno 1] Operation not permitted`;
later test targets did not run in that invocation. Git metadata is inaccessible
in this worktree, so git status and diff could not be independently inspected.

## Exact manifest versions in direct search (A3)

Direct offline search now uses the strict reader and validates `schema_version` as
exactly the unsigned decimal token `1`, with no sign, fraction, exponent or leading
zero. Duplicate decoded keys, nesting beyond 64 and nonstandard JSON such as
leading-plus numbers are rejected per file. Present source coordinates must be exact
one-based integers; a bad coordinate rejects the file before collecting its hits.
Other files continue to contribute hits. Search remains read-only and makes no
freshness or authenticity claim. The historical statement below that search uses the
lenient reader was stale and is corrected. The `json.rs` module description still
says search uses that reader and that its accepted set must not change; correcting
that description is an out-of-scope follow-up. The lenient reader remains for tests.

Verification in this environment: `cargo fmt --all -- --check` and `cargo clippy
--workspace --all-targets -- -D warnings` passed. The focused direct and Quarry
acceptance test passed, as did `cargo test -p cave-cli --test e2e search_` (8 tests),
`cargo test -p cave-cli --test e2e index_` (9 tests), and
`cargo test -p cave-cli --test search_prefix` (9 tests).
`cargo test --workspace` failed in `comparison_rejects_incomplete_client_samples`:
socket creation returned `PermissionError: [Errno 1] Operation not permitted`;
subsequent targets were not run in that invocation. `git status --short` could not
inspect the worktree: `fatal: gitfile does not point to a valid repository:
/home/matt/.local/state/bedrock/cave/worktrees/w0/.git`.

## Collection capability references (A3)

The inventory and compact reference now describe checked read-only byte slices,
sequence element loans, owning fields and supported owning elements, `pop`, and
indexed replacement. `owning_field_transfers_are_rejected_at_the_field` checks
E0503 and the field span for ordinary, nested and intrinsic transfers;
`owning_fields_can_be_borrowed_read_and_copyable_fields_copied` and
`owning_struct_moves_and_drops_runs` cover legal behavior. The references cite
focused tests for E0402, E0315 and E0506, and name
`seq_elem_replace_out_of_bounds_traps` for replacement bounds. The added
`rejects_move_only_enum_sequence_element` checks E0506 for a direct enum element.
No checker behavior changed.

The supplied Bedrock prerequisite evidence identifies checker checkpoint
`829f54cec2a3d21d56ae52f1ef821a267762ac1a` and reports fmt, clippy and test
passed, with review and specialist APPROVED. This is the orchestrator's reported
result, separate from the earlier local checker run below. Git metadata is
inaccessible here, so the checkout and diff could not be independently verified.

For this documentation change, JSON parsing, schema version and top-level feature
and unsupported identifiers passed validation. The 23 named focused CLI e2e
tests cited in these references passed, including the new enum rejection test;
C compiler-dependent tests ran with `cc` available. `cargo fmt --all -- --check`
and `cargo clippy --workspace --all-targets -- -D warnings` passed. `cargo test
--workspace` failed in `comparison_rejects_incomplete_client_samples` because
socket creation returned `Operation not permitted`; subsequent test targets were
not run in that invocation. Independent review of this change is pending.

## In-place byte prefix removal (A3)

`std::discard_prefix(input: &mut bytes, count: i32) -> bool` retains the
caller-owned buffer, rejects invalid counts without mutation, and shifts opaque
bytes forward before popping the prefix length. It uses constant auxiliary space
and no second buffer. After validating `0 <= count <= n`, each copy iteration has
`0 <= d < n - count`, hence `d < n` and `d + count < n`; at zero the copy is
self-assignment, and at full length there are no copies. Exactly `count` pops
follow. Granite's private wrapper delegates to the helper. All header removal
counts come from a found four-byte delimiter (`hdr_end + 4 <= len(carry)`);
body removal follows nonnegative i32-bounded Content-Length validation and waits
until at least that many bytes are in carry. Thus none relies on the old helper's
oversized-count clearing behavior, and existing request failure paths remain.

`cargo test -p cave-cli --test e2e discard_prefix_execution_and_inspection --
--nocapture` passed with cc 16.2.1: interpreter and native output cover empty,
zero, partial, repeated and full removals, embedded NUL and non-UTF-8 bytes,
and unchanged contents for negative and oversized counts; both module and symbol
inspection expose the signature. `cargo fmt --all -- --check` and `cargo clippy
--workspace --all-targets -- -D warnings` passed.

`cargo test -p cave-cli --test granite_routing
body_delivery_and_keep_alive_carry -- --nocapture` executed with cc available but
failed waiting for the fixture server port. A separate loopback socket creation
probe failed with `Operation not permitted`; socket-dependent request/carry
behavior therefore remains unverified. `cargo test --workspace` stopped at
`comparison_rejects_incomplete_client_samples` because socket creation was
denied; later test targets did not run. Git status and diff are unavailable
because the worktree gitfile points to an inaccessible repository; independent
diff review remains outstanding.

## Function type parameters in API JSON (A3)

Single-symbol and module inspection, portable export, and context bundles now
include the additive `type_params` array for public functions in declaration
order; non-generic functions and externs have empty arrays. Existing signatures,
schema versions, visibility, paging and offline artifact compatibility are retained.
The focused `function_type_parameters_discovery_and_compatibility` regression
passed, including legacy offline consumers, callable diff, pagination and exact
context budget boundaries. `api_diff_validation_and_capabilities`,
`context_budget_minimum_is_exact_and_unresolved_is_capped`, and
`enum_type_parameters_discovery_and_compatibility` also passed.

`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` stopped at
`comparison_rejects_incomplete_client_samples`: the sandbox denied socket creation
(`Operation not permitted`), so later targets were not run in that invocation.
The gitfile points to an inaccessible repository, so the checkpoint, branch, and
Git diff could not be verified in this environment.

## Independent borrowed byte copies (A3)

`std::clone_bytes` returns an independently owned binary copy using
`append_bytes`; Granite's method, target and body request accessors use it.
The focused `clone_bytes_execution_and_inspection` test passed: empty and
binary inputs, independent mutations of a copied owning field and its owner,
borrow and initialization checks, drop elaboration and IR verification, explicit
interpreter and native output, and module and symbol inspection. Native execution
required an available C compiler.

`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test -p cave-cli --test granite_routing` built the
fixtures but had one passing test and nine failures waiting for a server port;
a separate socket creation probe failed with `Operation not permitted`, so routing
behavior is not verified in this environment. `cargo test --workspace` stopped at
`comparison_rejects_incomplete_client_samples` when socket creation was denied;
subsequent test targets did not run in that invocation. Git status and diff are
unavailable because the worktree gitfile points to an inaccessible repository;
independent diff review remains outstanding.

## Collection ownership explanations (A3)

The E0506 catalog explanation now describes existing restricted ownership
positions and supported owning fields and sequence elements. E0507 remains a
historical lookup entry with no current compiler emitter. This changes no
compiler behavior or CLI schema. The focused
`diagnostic_explanation_json_and_compatibility` test passed, comparing both
codes across plain, single-code JSON and catalog JSON output. The focused
`bytes_in_struct_is_allowed`, `rejects_owning_seq_in_array`,
`rejects_file_sequence_element`, `move_only_enum_in_struct_rejected` and
`owning_seq_push_borrow_grow_drop_runs` tests passed. The last executed with
cc 16.2.1 available.

`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` stopped at
`comparison_rejects_incomplete_client_samples`: socket creation was denied
(`Operation not permitted`); subsequent test targets did not run in that
workspace invocation. Git status and diff were unavailable because the
worktree gitfile points to an inaccessible repository. Independent review of
the actual diff remains outstanding.

## Whole-struct ownership transfers (A3)

The checker reports E0503 at a move-only struct field used in a by-value
transfer, including nested fields, construction, assignment, return, calls and
sequence insertion/replacement. Ownership-taking conversions reject fields with
E0503 as well. Copyable fields, reads and explicit borrows remain available;
whole-struct moves continue to transfer ownership. Compiler-only regression tests
check diagnostic spans, and a legal borrow/read/copy/whole-move program passed
both `cave check` and native `cave run`. The existing whole-struct native move and
replacement test passed.

`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` stopped in
`comparison_rejects_incomplete_client_samples` because socket creation was
denied (`Operation not permitted`); later targets did not run. `cargo test
--workspace --exclude cave-cli` passed. The existing whole-struct sanitizer test
could not complete: LeakSanitizer reported a fatal error in this environment
and indicated it does not work under ptrace. Independent compiler review of the
candidate diff and its diagnostic and legal behavior remains outstanding. Git
status and diff are unavailable because the worktree gitfile points to an
inaccessible repository.

## Shared signed decimal append (A3)

`std::append_i64_decimal` appends canonical signed decimal bytes to a caller-owned
exclusive destination; Quartz's public integer writer delegates to it, retaining
the bounded writer's preflight and unchanged-on-refusal behavior. The focused
`signed_decimal_append_execution_and_inspection` test passed for interpreter and
native execution against explicit bytes, including binary prefix, repeated
appends, boundaries and both inspection forms. With cc 16.2.1 available,
`cargo test -p cave-cli --test quartz_output` passed all 27 tests, including
bounded scalar fit and refusal. `cargo fmt --all -- --check` and `cargo clippy
--workspace --all-targets -- -D warnings` passed. `cargo test --workspace` failed
in `comparison_rejects_incomplete_client_samples` because socket creation was
denied (`Operation not permitted`); subsequent targets did not run. Git status
and diff are unavailable because the worktree gitfile points to an inaccessible
repository. Independent review remains outstanding.

## Shared borrowed byte-to-text comparison (A3)

`std::bytes_eq_str` compares borrowed raw bytes with a string's UTF-8 bytes
without copying or allocation; Echo and Granite starter use the shared helper.
The focused `borrowed_bytes_eq_str_execution_and_inspection` test passed with
explicit interpreter and native results, operand reuse, and symbol and module
inspection. The existing `bytes_eq_compares_by_content` test passed.
`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` stopped at
`comparison_rejects_incomplete_client_samples` because socket creation was
denied (`Operation not permitted`); subsequent workspace test targets did not
run. The four `granite_echo_*` tests and `echo_decimal_argument_policy` built
Echo but failed waiting for a port. The Granite starter test target built its
fixtures: its dependency preflight passed, while both server tests and the
staged server test failed before publishing a port. A separate loopback socket
probe was denied. C compiler cc 16.2.1 and SQLite 3.53.4 were present. Server
execution remains unverified in an environment with loopback access. Git status
and diff remain unavailable because the worktree gitfile points to an
inaccessible repository.

## Inspection source fingerprints (A3)

Resolved symbol and module inspection JSON includes a fingerprint of the exact
parsed module source. It is a non-cryptographic freshness hint, not authentication;
it does not cover manifests or transitive dependencies. Unresolved output and human
output retain their existing form. Focused Cave and Quarry inspection tests passed
with a C compiler, including scoped precedence, source edits and read-only behavior.
`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` stopped in
`comparison_rejects_incomplete_client_samples` because socket creation was denied
(`Operation not permitted`); subsequent tests did not run. Git status and diff are
unavailable because the worktree gitfile points to an inaccessible repository.

## Single diagnostic explanations (A3)

`cave explain <CODE> --json` returns one versioned registry explanation, with
strict argument validation and a separate capabilities entry. The focused
`diagnostic_explanation_json_and_compatibility` and
`capabilities_lists_the_agent_queries` e2e tests passed. The latter builds Quarry;
a C compiler (`cc` 16.2.1) was available. `cargo fmt --all -- --check` and
`cargo clippy --workspace --all-targets -- -D warnings` passed. `cargo test
--workspace` stopped at `comparison_rejects_incomplete_client_samples` because
socket creation was denied; subsequent tests were not run. Git metadata is
inaccessible, so the checkpoint table bytes and diff cannot be independently
compared through Git. Independent review remains outstanding.

## Shared borrowed append helpers (A3)

`std::append_bytes` and `std::append_str` append borrowed source bytes to an
exclusive destination; Granite retains its public wrappers and forwards to std.
The focused `borrowed_append` e2e tests passed: interpreter and native output
matched explicit byte and source-reuse expectations, inspection exposed both
signatures, and self-aliasing was rejected with E0401. Existing `bytes_eq`,
builtin inventory and enum inspection tests passed. A std-type-only program,
the Granite e2e target fixture, both Granite starter/form examples, and the Echo,
Dashboard and Records package apps built. `granite_plaintext_builds_without_tls_dependency`
passed; `granite_form` passed all 22 tests. `granite_routing` built its fixtures,
but nine network tests failed waiting for a server port in this socket-restricted
environment (one test passed); Granite network behavior remains unverified.

`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` stopped at
`comparison_rejects_incomplete_client_samples` when socket creation was denied
(`PermissionError: [Errno 1] Operation not permitted`); later tests were not run.
Git status, history and diff inspection remain unavailable because the worktree's
gitfile points to an inaccessible repository. An initial manual fixture build
using a hyphenated source basename failed because generated C identifiers contain
the hyphen; the same fixture built with an identifier-compatible basename. This
pre-existing compiler issue is outside this slice.

## Checked borrowed decimal parsing (A3)

`std::parse_nonnegative_i64` reads borrowed ASCII digits with a pre-arithmetic
`i64` overflow check. Echo retains its 18-digit limit, defaults, casts and clamps,
using the parser within its existing wrapper. The focused
`checked_decimal_parser_execution_and_inspection` e2e test passed with a C compiler:
interpreter and native output matched explicit boundary, invalid-byte and reuse
expectations, and both std inspection forms exposed the signature. The existing
`bytes_eq_compares_by_content`, `capabilities_builtin_inventory_and_inspection`,
and `enum_type_parameters_discovery_and_compatibility` tests passed.

`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` stopped at the existing
`comparison_rejects_incomplete_client_samples` test because socket creation was
denied (`PermissionError: [Errno 1] Operation not permitted`); subsequent tests
were not run. The focused `echo_decimal_argument_policy` built the actual Echo
server but could not exercise it: socket creation is denied and it did not report a
port. Echo's execution acceptance therefore remains unverified in this environment.
Git status, history and diff inspection were unavailable because the worktree's
gitfile does not point to an accessible repository.

## Offline generation and repair scoring (A3)

`docs/ai/eval/grade.py` scores one supplied single-file answer with separate
check, build, native execution and byte-exact oracle results. It bounds process
runtime and captured streams and uses a temporary workspace; this is not a
sandbox and answers must be locally trusted. The repair-mutate-borrowed oracle
now includes `5\n`. No model evaluations were run.

`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test -p cave-cli --test e2e
eval_grader_offline_acceptance -- --nocapture` passed with Python and a C compiler
present, exercising real generation and repair builds, oracle mismatches and
failure/cleanup paths. `cargo test --workspace` did not complete:
`comparison_rejects_incomplete_client_samples` in `bench_magma_failures` failed
because socket creation was denied (`PermissionError: [Errno 1] Operation not
permitted`); later tests were not run. Git status and diff inspection were
unavailable because the worktree's gitfile points to an inaccessible repository.

## Enum type parameters in discovery (A3)

Public enum discovery now reports declared `type_params` in order in symbol and
module inspection, exports and context, and displays them in human declarations.
The focused `enum_type_parameters_discovery_and_compatibility` e2e test passed
without a C compiler dependency, covering visibility, old and new offline artifacts,
and the exact context budget boundary. `cargo fmt --all -- --check` and
`cargo clippy --workspace --all-targets -- -D warnings` passed. `cargo test
--workspace` did not complete: `comparison_rejects_incomplete_client_samples`
failed when socket creation was denied (`PermissionError: [Errno 1] Operation not
permitted`); later tests were not run. Git checkpoint and diff inspection were
unavailable because the worktree's gitfile points to an inaccessible or invalid
repository.

## Parsed-source repair fingerprints (A3)

Repair candidates hash the retained source segment as parsed, without reopening its
path. Edits outside one segment, across a separator, or without edits yield
`fix:null`; file-local byte coordinates and schema v2 are unchanged. Deterministic
parser/renderer tests passed for entry and dependency replacement and deletion, at
EOF with and without a final LF; invalid and cross-segment edits were rejected.
The existing repair candidate and byte-coordinate e2e tests and the scalar-column
regression passed. `cargo fmt --all -- --check` and `cargo clippy --workspace
--all-targets -- -D warnings` passed. `cargo test --workspace` did not complete:
`comparison_rejects_incomplete_client_samples` failed because socket creation was
denied (`PermissionError: [Errno 1] Operation not permitted`), leaving later tests
unrun. No separate sanitizer check was run; Git status and diff inspection were
blocked because the worktree's `.git` points to an inaccessible or invalid repository.

## Repair edit byte coordinates (A3)

`check --json` now publishes file-local byte columns for fix edit endpoints;
primary and related spans and human diagnostics retain Unicode scalar columns.
Focused e2e tests applied the actual emitted ranges and replacements to source bytes,
verified fingerprints and read-only checks, and rechecked ASCII, multibyte, CRLF,
EOF with and without a final LF, and a multibyte dependency. The scalar diagnostic
regression and existing ambiguous-fix test passed. The focused tests ran without a
C compiler skip. `cargo fmt --all -- --check` and `cargo clippy --workspace
--all-targets -- -D warnings` passed. `cargo test --workspace` failed in
`comparison_rejects_incomplete_client_samples`: socket creation was denied
(`PermissionError: [Errno 1] Operation not permitted`); the workspace gate did not
complete. Git status and the diff against checkpoint
`337798e46fc88f9b37ba9e33f1596d13d204e1e2` could not be checked because the
worktree's `.git` file points to an inaccessible or invalid repository.

## Quartz top-level literal lookup (A3)

Quartz exposes `get_literal` with `True`, `False`, `Null`, `Missing`, and `Other`
outcomes for literal top-level member names. The existing integer lookup and parser
contracts remain in place. Strings are neither decoded nor strictly validated, and
parse success does not establish valid escapes or UTF-8. A compiled Cave consumer
in `quartz_output.rs` exercises lookup, ordering, nesting, and parser regressions.
Verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets
-- -D warnings`, and `cargo test -p cave-cli --test quartz_output` passed.
`cargo test --workspace` failed in the environment: loopback sockets are denied
and LeakSanitizer reports a fatal error under tracing; the structural TUI reader
test passed in that run.

# Cave — Project Status

- A3 starter SQLite update failure: added
  `starter_recovers_from_sqlite_update_failure` in `granite_starter.rs`. With a
  `RAISE(ABORT)` UPDATE trigger installed it expects HTTP 500, `Update rejected`
  and an unchanged note; after dropping the trigger it expects the update to
  succeed, checking both `/note.json` and the database through a separate C
  SQLite helper. **Unverified:** the test has not been compiled or run, and the
  formatting, Clippy and workspace test gates were not run. `cargo test` had no
  default rustup toolchain in the implementation session, and the command that
  selected one was denied approval.

- A3 staged dashboard relocation check (`task-linux-relocated-dashboard`): the
  existing `stage_build_launch_and_reproduce` test in `dashboard_stage.rs` now moves
  a completed stage to a new path, confirms the original path is gone, and runs the
  moved `run.sh` from an unrelated working directory. It expects the fixture success
  output and fails if any intercepted build-tool stand-in (`cargo`, `rustc`, `cc`,
  `gcc`, `clang`, `make`, `ld`, `cave`, `quarry`) runs. The host runtime tools and
  libraries are used, so this does not establish isolation from the source tree,
  compatibility on other hosts, or completion of the packaging gate. Verified:
  `cargo test -p cave-cli --test dashboard_stage` (2 passed, including loopback
  launch), `cargo fmt --all -- --check`, and `cargo clippy --workspace --all-targets
  -- -D warnings` passed. `cargo test --workspace` reached the e2e suite but failed
  there (290 passed, 120 failed, 1 ignored); failures included LeakSanitizer fatal
  errors under tracing and network/server cases that could not obtain ports. The
  focused relocation launch succeeded, so it was not skipped. These results do not
  establish isolation from the source tree, compatibility on other hosts, or
  completion of the packaging gate.

- A3 staged dashboard certificate diagnostic: if the launcher's unchanged
  `openssl req` command fails, it now names certificate generation, directs the
  user to check the OpenSSL installation and `req -addext` support, and exits 1.
  A Linux integration case with a failing fake `openssl` checks the diagnostic,
  suppressed key output, no `serve` invocation and temporary-directory removal.
  `cargo test -p cave-cli --test dashboard_stage` (2 passed), `cargo fmt --all --
  --check` and `cargo test --workspace --no-fail-fast` (no failures; e2e 410
  passed, 1 ignored) passed. `cargo clippy --workspace --all-targets -- -D
  warnings` failed on `clippy::useless_conversion` at
  `crates/cave-ir/src/interp.rs:121` (outside this slice, unchanged); a
  supplementary run allowing only that lint passed. The new case was not run
  against the previous launcher. This does not establish runtime or target
  compatibility or complete the Linux packaging gate.

- A3 starter Linux dependency preflight: `check-dependencies.sh` inspects a
  caller-supplied built starter with `ldd` without starting it or changing its
  application state. Controlled missing input, unavailable inspector, missing
  library, and inspection failure tests passed; the invocation marker fixture
  is verified to work with the isolated PATH. The host inspection of the built
  starter passed from a temporary working directory; the existing staged restart
  test then failed because the server exited before publishing a port in this
  sandbox; the other server test also exited before publishing a port. `cargo fmt
  --all -- --check` and workspace Clippy passed. `cargo test --workspace` failed in e2e (290 passed, 120 failed, 1 ignored), including
  loopback and LeakSanitizer failures under tracing. Loader, library version,
  target compatibility, and the complete Linux packaging gate remain unverified.

- A3 staged dashboard binary diagnostic: before dependency inspection, the
  launcher identifies a missing or non-executable `bin/maillog`, `bin/dashboard`,
  or `bin/counts-tui` and directs the user to restore it from a fresh stage.
  The Linux staging integration test covers both failures for all three paths and
  checks that neither `ldd` nor the dashboard pipeline ran. The focused test,
  workspace formatting check, and workspace Clippy passed. The successful loopback
  launch was skipped because this sandbox denies socket creation. `cargo test --workspace` failed in e2e (290 passed, 120 failed, 1 ignored), including network
  and sanitizer cases; the workspace gate remains unverified. The check does not
  prove binary compatibility or complete the Linux packaging gate.

- A3 staged dashboard fixture diagnostic: the launcher reports a missing or
  unreadable `assets/sample-maillog.log` before invoking the dashboard. The Linux
  staging integration test passed its missing-fixture and missing-library checks;
  its successful loopback launch was skipped because socket creation was denied in
  this sandbox. `cargo fmt --all -- --check` and workspace Clippy passed.
  `cargo test --workspace` failed in e2e (290 passed, 120 failed, 1 ignored),
  including network and sanitizer cases; the workspace gate is not verified.
  This coverage does not validate all staged assets.

- A3 Granite optional boolean: `form_optional_boolean` maps an absent name to
  `Ok(None)` and otherwise preserves the required boolean accessor's values and
  errors, including duplicate detection before UTF-8 validation. Native form
  coverage passes (`cargo test -p cave-cli --test granite_form`: 22 passed), as do
  `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`.
  `cargo test --workspace` fails in the existing e2e suite (290 passed, 120 failed,
  1 ignored), including network and sanitizer cases in this environment; the
  workspace gate is not verified.

- A3 package discovery example: `examples/package-discovery/discover.py` pages the
  offline package inventory and inspects a selected installed source binding. Focused
  integration coverage passes, as do workspace fmt and clippy gates. `cargo test --workspace` failed in the existing e2e suite (290 passed, 120 failed, 1 ignored),
  including network and sanitizer cases in this environment; the workspace gate is
  not verified. The index alone does not identify an installation path or establish
  source freshness.

Last updated: 2026-12-01

## Current milestone

- **A3 — records failed-delete rollback coverage:** an HTTP + SQLite integration test
  uses a `BEFORE DELETE` trigger that modifies a second row and then `RAISE(FAIL)`s.
  It checks the `500` storage-error response, both rows unchanged through JSON detail,
  and a successful retry once the trigger is dropped. Test only; no application change.
  The focused test, `records_app` (35 passed), `cargo fmt --all -- --check` and
  `cargo test --workspace` passed. `cargo clippy --workspace --all-targets -- -D
  warnings` failed on `clippy::useless_conversion` in
  `crates/cave-ir/src/interp.rs:121` (outside this slice, unchanged); a supplementary
  run allowing only that lint passed.

- **A3 — Quartz HTML page framing:** `page_open` and `page_close` append the records document framing, escaping the heading in both title and h1; records uses these helpers. Quartz documents the exact output, contexts and size bounds. `cargo test -p cave-cli --test quartz_output --test records_app` passed all 22 Quartz tests; records had 5 passes and 28 failures, mostly after the server exited early. A direct local TCP socket attempt failed with `Operation not permitted`, so records HTTP behavior remains unverified in this sandbox. `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` passed. `cargo test --workspace` failed in e2e (290 passed, 120 failed, 1 ignored), including network-dependent and sanitizer tests; it did not reach all test targets. Independent cross-provider review remains outstanding. Git metadata points to an unavailable repository, preventing status and history inspection here.

- **A2 — native source path verification regression:** Unix integration coverage verifies
  an existing source filename containing invalid UTF-8 bytes against its matching fingerprint.
  The focused test, `cargo fmt --all -- --check`, and workspace Clippy pass. `cargo test --workspace` fails in this sandbox (e2e: 287 passed, 120 failed, 1 ignored), including
  LeakSanitizer failures under ptrace and tests requiring unavailable local servers.

- **A3 — minimal SQLite-backed web app example** (`packages/records`, experimental):
  `GET /records` (escaped HTML list), `POST /records` (strict urlencoded form →
  `303` to `/records/<id>`; `400` malformed / `422` invalid, nothing stored),
  `GET /records/<id>` (`404` absent/non-canonical), `405` + `Allow`. Composes std
  `sqlite` (parameterized SQL, transaction per insert, `column_text`), Granite typed
  routes/`send_response`/`listen` (127.0.0.1 only) and Quartz `append_html_text`;
  no new std/Granite API. The form decoder lives in the app. (A3 follow-up:
  Granite now has `parse_form`/`request_form` + `form_*` accessors over an
  accepted body — percent-decoding, field count/size limits, malformed and
  duplicate-name rejection as stable codes 1–6, duplicates found by an
  O(B log n) merge sort; `form_optional` → `Result<Option<bytes>, i32>`, and both
  named accessors reject a repeated name in a hand-built `Form`. Tests
  `crates/cave-cli/tests/granite_form.rs`; the app is not migrated to it. Found,
  not fixed: std `args::get` is O(n²) in argument length — `cave_args_byte`
  re-runs `strlen` per byte.)
  No auth/CSRF/TLS; single connection at a time; `Content-Type` not checked
  (typed requests expose no headers). Found (not fixed, out of scope): std
  (A3 follow-up: `sqlite::bind_bytes(&Stmt, idx, &bytes) -> i32` /
  `cave_sqlite_bind_blob` adds a checked BLOB bind: arbitrary bytes preserved,
  empty → empty BLOB (not NULL, via `bind_zeroblob(0)`), longer than
  `SQLITE_LIMIT_LENGTH` → `SQLITE_TOOBIG` (18) before SQLite sees it, bytes
  copied (`SQLITE_TRANSIENT`); tests `crates/cave-cli/tests/sqlite_bind_blob.rs`
  cover UTF-8/UTF-16le/UTF-16be and the boundary, plain + ASan/UBSan. `bind_text` now binds empty strings as empty TEXT, preserves embedded NULs,
  and respects the connection length limit without narrowing; focused tests cover
  the wrapper and shim, including copy semantics. Verification in the restricted
  worktree: `cargo fmt --all -- --check` and workspace clippy passed; focused
  non-sanitized tests passed. LeakSanitizer failed under ptrace, and the workspace
  suite failed with sanitizer and network-dependent tests in this environment.) The app inserts an empty note
  as literal `''` and checks every bind result (a failed bind is a `500`, nothing stored). Review
  fixes: ids accepted up to `i64::MAX` (19 digits, overflow-checked), so every
  SQLite-assigned id is retrievable at its `Location`; non-UTF-8 databases are
  refused at startup (schema `CHECK`s count bytes in the DB encoding); the port
  file is `<port>\n`, fully written or the server exits 1. Second review fixes:
  an existing `records` table is accepted only if its `sqlite_master.sql` is
  exactly the app's definition (e.g. `id INT PRIMARY KEY`, not a rowid alias, is
  refused at startup), and each insert reads its row back by `id` inside the
  transaction before committing (else `500`, nothing stored); the app calls std
  `fs::ignore_write_signals` at startup, so an exceeded file-size limit is exit 1
  (port file) or `500` (DB write) rather than death by SIGXFSZ. Third review
  fixes: an insert is acknowledged only if std `sqlite::changes` is exactly 1
  and the row at `last_insert_rowid()` holds the submitted title and note (a
  `RAISE(IGNORE)` trigger previously yielded a `303` to the older row); a
  database whose `main` file in `PRAGMA database_list` is empty (`:memory:`,
  empty `<db>`) is refused at startup, since it would lose acknowledged records
  on restart. **Verified**:
  `crates/cave-cli/tests/records_app.rs` (12 tests: list/create/show over loopback
  HTTP against a temp DB, escaping, persistence across restart, listener on
  127.0.0.1 via `/proc/net/tcp`, 18 rejected forms + boundaries, 404/405/413/400,
  usage exits, 19-digit/`i64::MAX` ids, UTF-16 DB refusal, 3 incompatible tables
  refused, table swapped while serving → `500` nothing committed, ignored
  (`RAISE(IGNORE)`) and trigger-rewritten inserts → `500`, `:memory:`/empty DB
  path refused at startup, port-file write
  failure via `ulimit -f 0` and DB write via `ulimit -f 1` → `500` with the
  server surviving — both launched with SIGXFSZ reset to default); each new test
  was confirmed to fail against the corresponding unfixed code. The
  bind-failure path has no test (not reachable under the app's own limits).

- **A2 — context stdout budgets:** The context budget and reported minimum include the
  trailing stdout newline for resolved pages and unresolved responses. Exact-boundary CLI
  coverage checks the first page, continuations, and unresolved responses. Verification:
  the implementer's targeted context CLI test, `cargo fmt --all -- --check`, and
  workspace Clippy pass. The implementer's `cargo test --workspace` fails in its
  sandbox: e2e reports 286 passed, 120 failed, 1 ignored; failures include unavailable
  test servers and LeakSanitizer under ptrace. Separately, the task specification
  reports that the recorded Bedrock result for `20261201-103246-c3feb-w0-0a07` shows
  independent fmt, Clippy, and workspace verification passing; the underlying record
  was not accessible for direct inspection.

- **A2 — exact context payload sizing** (`cave analyze --context … --budget`): one
  `ContextShape::render` produces the payload and drives every size decision.
  `ContextShape::plan` scans each contiguous prefix at the requested offset (a completed
  page, which drops `how_to_request`, may be smaller than a shorter incomplete one) using
  cumulative declaration bytes + separators + the real page metadata, and picks the longest
  that fits; linear in remaining declarations, and only the selected page is assembled.
  An empty completed page at/after the end is returned when it fits; a page with
  declarations remaining always returns at least one (cursor advances). When nothing fits,
  the usage error (exit 2, empty stdout) reports the smallest budget that succeeds,
  accounting for the decimal width of the echoed retry budget and the completed page. The
  same cap now applies to unresolved aliases / unreadable declared dependency sources
  (shape unchanged when it fits or is unbounded; minimum = stdout length, as that shape
  does not echo the budget). Alias/path text in budget and parse diagnostics goes through
  `render_untrusted`. Schema version and JSON shape unchanged. Out of scope (unchanged):
  Quarry forwarding. **Verified**: new unit tests in
  `crates/cave-cli/src/main.rs` (calculated size == rendered bytes across width changes,
  brute-force oracle for longest prefix and exact minimum, complete-smaller-than-incomplete,
  empty completed page, escaped alias) and e2e
  `context_budget_minimum_is_exact_and_unresolved_is_capped`; `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` pass
  (e2e 404/404, cave bin 10/10).

- **A2 — indexed literal substring search**: `cave search --index <index.json>
  --symbol-contains <text>` (also forwarded by Quarry) returns all case-sensitive
  name matches with provenance, optionally filtered by exact package and declaration
  kind. Results sort by package/name/kind/manifest and use bounded pagination (default
  50, maximum 200), with response kind `api-symbol-contains-search` schema 1. Reads
  only the validated index; no freshness or authenticity claim. Focused tests cover
  offline use, forwarding, ordering, pagination, filters and errors. Verification:
  `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  focused search and index regression tests pass. `cargo test --workspace` fails in
  unrelated e2e tests in this environment: LeakSanitizer reports it cannot run under
  ptrace, and networking fixtures fail to obtain server ports (290 passed, 120 failed,
  1 ignored in e2e).

- **A2 — ranked, paginated symbol-prefix search over the saved index**:
  `cave search --index <index.json> --symbol-prefix <prefix> [--package n] [--limit n]
  [--offset n]` (also via `quarry search --compiler <cave> …`, unchanged forwarding).
  Case-sensitive nonempty prefix; conflicts with `--symbol`; exact-name hits first, then
  longer matches, each ranked by package/name/kind/manifest. `--limit` default 50, max 200;
  `--offset` nonnegative, overflow-checked. Response kind `api-symbol-prefix-search`
  (schema 1: total, offset, limit, count, `next_offset` or null), advertised in
  `capabilities` (`forms`, `prefix_search`). Index artifact and exact-search schema-v1
  output unchanged. No source-freshness claim. In prefix mode a spaced value (including
  `--package` and the `--index` operand) that is a search option or `--compiler` is a
  usage error, so a swallowed `--limit=0` cannot yield a success page and direct Cave
  agrees with Quarry (which consumes `--compiler`); equals forms pass such literals.
  Not covered: prefix search over loose
  manifests, fuzzy matching. **Verified**: `crates/cave-cli/tests/search_prefix.rs` (5 tests:
  ranking/filter/provenance, reversed-input byte identity, page walk + caps + no-match,
  usage errors, offline with inputs removed, Quarry == Cave), plus `cargo fmt --all --
  --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
  all passing (2026-12-01 rerun: e2e 399/399, search_prefix 5/5). Test-harness fix in
  this slice: the e2e toolchain probes (`have_libcurl`/`have_sqlite`/ssl) shared one
  per-process temp dir, so a parallel probe's cleanup could delete another's source
  (`tui_counts_screen_renders_resizes_and_restores` failed with ENOENT); each probe now
  gets a unique `probe_dir`.

- **Checked `len` (A3, string-length contract)**: `len(x)` (`SeqLen`/`SliceLen`;
  `str`, `bytes`, `[T]`, byte slices) now traps with "length exceeds i32::MAX"
  (C inline checked `len`; interpreter `checked_len`) instead of silently narrowing
  the 64-bit length to `i32`. Sequences are NOT capped and representation is
  unchanged. No lossless i64 length builtin added (would need owner review).
  Tests: `checked_len_boundary_never_truncates`, `len_is_checked_not_truncating`;
  no native >2 GiB execution test was run.

**M0 (bootstrap + specification): complete.**
**M1 (minimal compiler): complete.** Tagged `v0.1.0-m1`.
**M2 (safe fixed-size data + references): complete.** Tagged `v0.2.0-m2`.

**A-series (AI-native adoption program, CLAUDE.md §§17–18): started.** A0 inventory
adopted (ADR 0082); the living per-gate status is `docs/ai/ROADMAP.md`. Runs in
parallel with the M-roadmap below.

- **M2.1 (compiler IR)**: typed CFG IR, verifier, textual dump; the C backend
  compiles *from* the IR.
- **M2.2 (aggregate types)**: nominal structs and fixed arrays with field
  access, bounds-checked indexing, mutation, value-copy semantics, nesting.
- **M2.3 (references)**: shared `&T` / exclusive `&mut T` with a conservative,
  lexical, non-escaping CFG borrow checker (ADR 0007). **Mutable reborrowing**
  (`&mut *r` / `&*r`, ADR 0036) is supported: a helper holding `&mut T` can pass
  a shorter borrow to another Cave function and reuse the value after the call.
  A reborrow is modeled as a whole-slot loan on the reference slot, so the
  original is unusable while it is live (E0403/E0401) and usable again once it
  ends; `&mut` through `&` is rejected (E0408) and reborrows cannot escape
  (E0412). Quarry's `push_arg` helper (over `proc::arg_append`) uses it.
- **M2.4 (adversarial verification)**: the IR verifier has three documented
  validity layers (structural, type, storage/provenance) and is proven by an
  adversarial malformed-IR test suite plus property tests; storage-liveness and
  reference-provenance invariants are mechanically enforced (ADR 0008).
- **M2.5 (analysis + DX)**: `cave analyze` exposes IR/memory/borrow facts
  (human + JSON); borrow diagnostics explain conflicts and distinguish inherent
  from conservative rejections; a reference interpreter provides differential
  testing against the C backend (ADR 0009).

The compiler lexes, parses, type-checks, lowers to a verified typed CFG IR,
borrow-checks it, and compiles that to a native executable via a portable C
backend, runs it, and can interpret the IR directly for differential testing.

**M3 (Goose-inspired data stacks): complete.** Tagged `v0.3.0-m3`. Plan in
`docs/adr/0010-m3-plan.md`; data-stack ADRs 0012–0016.

**M4 (adaptive memory): closed** (at `ea798ea`). Placement has a measured
default (M4.0 decision framework, M4.1 cost model, M4.2 generalization +
unbounded-growth fallback), per-site `cave analyze` explanations, and
reproducible benchmarks in `bench/`. Explicit regions deferred.

- **M4 wrapper-eligibility finding (measurement slice)**: the `bench/cases/`
  trio `wrap_bare`/`wrap_option`/`wrap_identity` runs the identical
  genuinely-used bounded loop temporary behind no wrapper, an `Option` (built +
  `match`ed in-frame), and a monomorphized `identity<[i32]>`. Measured: the bare
  form is data-stack eligible and wins (~1.7× faster, 4 vs 4,000,000 allocator
  calls); both wrappers originally forfeited the entire win (heap under every
  strategy). The `Option` loss was a recoverable artifact (in-frame
  `Move`/`MakeEnum`/`EnumField` chain) — now resolved by ADR 0035 below; the
  `identity` loss is **correct conservatism** (a genuine cross-frame move),
  deferred to an interprocedural analysis. Details in `bench/README.md`
  "Wrappers and placement eligibility".

- **M4 local enum round-trip eligibility (ADR 0035)**: the placement analysis
  now recognizes a **local enum round-trip** — a sequence moved into a
  locally-constructed enum, carried only through in-frame enum slots, consumed by
  a `match` (never dropped), and moved back out into a local sequence slot — and
  makes that sequence data-stack eligible. A move is a header copy, so the origin
  and the extracted binder alias one buffer and are joined into one placement
  component; the escape is cleared **only** when the carrier enum provably does
  not escape (never returned, passed to a call, `&mut`-borrowed, nested in
  another aggregate, dropped, or reached by an ambiguous join). Any failure keeps
  the pre-ADR heap behavior — a pure relaxation on the existing IR (no IR or
  backend change), with current behavior as the fallback. The cost model is
  unchanged: the recovered `Option` round-trip is selected for the data stack
  only as a reclaimed loop temporary, where the measured win repeats (`wrap_option`
  31 ms → 21 ms, 4,000,000 → 4 allocator calls — matching the bare control).
  Verified: placement unit tests for the positive round-trip (eligible; adaptive
  data-stack in a loop, cost-model-heap outside one) and every bail case
  (returned, call-takes-ownership, dropped-unmatched, nested); interpreter/native
  parity under both placements; ASan/UBSan/LeakSanitizer clean under both
  (`data_stack_enum_roundtrip.cave` in the sweep, plus the e2e sanitizer tests).
  Directory discovery stays deferred.

- **M4 benchmark closeout + cross-language comparison**: the `Option` round-trip
  win was measured for peak RSS and run-to-run spread (15 runs) — ~1.5× faster
  with **flat RSS** and tighter time spread (a bounded reclaimed temporary never
  over-allocates). Added `bench/cross/` (Cave vs C vs Rust on a tight integer
  loop, a short-lived sequence, interleaved growth, and a manifest parser;
  identical inputs/outputs, documented versions/flags, median time + peak RSS
  with spread, sequence cases under both Cave backings). Findings (honest, no
  superiority claim): Cave tracks its **C backend** (Cave ≈ C within noise on the
  loop and parser); Rust/LLVM wins where it schedules a serial recurrence or
  scans bytes better — a host-toolchain effect, so an LLVM/Cranelift backend (M6)
  is the lever; adaptive placement matched C/Rust on genuine allocation workloads
  and correctly declined the data stack on both cross-language sequence shapes,
  with the placement win (~1.8×, flat RSS) shown on a bounded reclaimed temporary.
  Details in `bench/cross/README.md`. `identity<T>` stays on heap (deferred).

- **M4 backend isolation (GCC vs Clang on identical C)**: to separate the
  optimizer from frontend/flags, the recurrence and manifest workloads were
  compiled — both handwritten and Cave's emitted C — through GCC and Clang at
  `-O2`/`-O3`, matching target settings (`bench/cross/backend_compare.sh`).
  Findings: the recurrence's 5.7× Rust lead was **entirely the optimizer**
  (handwritten C under Clang = 34.3 ms = Rust; under GCC 196.6); Clang on
  *unchanged* Cave output recovers 3.9× (196.8 → 50.6 ms); the ~1.5× residual is
  Cave's **`goto`/slot control-flow shape** (a clean goto/slot C loop reproduces
  Clang's 50.6; the wrapping-arith helpers were ruled out), which inhibits
  Clang's loop-recurrence pass. For the parser, Cave's output under `gcc -O3`
  (245.9 ms) is fastest and beats Rust (271.4). Separate result: a fixed-size
  allocation is eliminated for handwritten C by both compilers (~2 ms) and for
  Cave's **heap** sequence by Clang (2.2 ms) but not GCC (32.9 ms), while neither
  elides Cave's **data-stack** frame calls (19.0 / 26.7 ms). Conclusion: for these
  workloads a new backend is **not** the near-term lever — a compiler/flag choice
  plus two codegen refinements (emit structured loops, emit optimizer-visible
  sequence ops) recover most of the gap. Cross-function placement stays deferred.

- **M4 C-toolchain controls (`cave build`)**: the native build now exposes the
  compiler and optimization choice on the command line (keeping defaults): `--cc
  <program>` selects the C compiler (overrides `$CC`, else `cc`) and `--copt
  <arg>` (repeatable) appends flags after the base `-O` (so `--copt -O3` /
  `-march=native` / `-flto` override `--release`'s `-O2`). Verified end-to-end
  with a logging wrapper compiler and behaviorally (`--cc clang --release`
  reproduces the 50.6 ms recurrence vs gcc's 196.9). Documented in `--help` and
  the language reference; regressions `build_passes_cc_and_copt_through` /
  `build_bad_cc_reports_clear_error`.

- **M4 structured-loop emission (experiment, opt-in)**: added
  `--experimental-structured-loops` — the C backend recognizes a canonical
  single-`while` function (`as_simple_while`) and emits a C `while` instead of
  the `goto`/label form; any other shape falls back byte-for-byte, and the
  default path is unchanged. Behavior-preserving (regression
  `structured_loops_match_default_emission`). **Measurement result**: it does
  *not* recover the recurrence gap (still 50.6 ms under Clang). A controlled
  contrast pinned the cause to Cave's **slot + per-operation temporary value
  representation**, not control flow (direct-local `while` 34.4 ms vs slot-style
  50.7 ms, loop form held fixed). Resolved by the direct-local experiment below.
  Details in `bench/cross/README.md`.

- **M4 direct-local value inlining (experiment, opt-in)**: added
  `--experimental-direct-locals` — the C backend inlines single-use, pure,
  non-trapping scalar values (a `Const`/`Unary`/`Binary`, or a `Load` of a bare
  non-address-taken scalar slot) into their one consumer instead of a named
  temporary each, and **does not declare** the inlined values. A per-block
  fixpoint confirms a value is inlinable only when every instruction between its
  definition and use emits no C statement (so no side effect or store intervenes),
  making it a pure rendering change; place operands and address-taken slots are
  never inlined, and the default path is byte-for-byte unchanged. **Result**: the
  recurrence reaches **34.4 ms under Clang** (from 50.6), matching handwritten C
  and Rust, with no GCC or manifest regression — and the two experiments do not
  interact (inlining alone recovers it; structured loops are neither necessary
  nor sufficient). A surprising enabler: a single *unused* C local was enough to
  flip Clang 34→50 ms. Correctness: output parity with the default emitter across
  every example and bench case under both placements, the sanitizer sweep,
  interpreter/native parity, and e2e regressions
  (`direct_locals_match_default_emission`,
  `direct_locals_sanitizer_clean_under_data_stack`). A reason to broaden the
  optimization past the opt-in flag. Details in `bench/cross/README.md`.
- **M4 direct-local correctness hardening + placement re-measurement (still
  opt-in)**: targeted the one risk in folding a slot load through several
  expressions — that the folded read materializes at the wrong point when the
  slot is overwritten, a call intervenes, or short-circuit control flow changes
  what runs. It does not: the fixpoint materializes a folded read at or before the
  first C-emitting instruction after its definition (confirmed on emitted C — an
  overwrite between two folds reads the pre-store value then the post-store
  value). New oracle suite `direct_locals_folding_matches_interpreter_across_compilers`
  and `direct_locals_folding_under_data_stack_matches_interpreter` run nine
  folding-shaped programs (overwrite, intervening call, `&&`/`||` guarded side
  effect, wrapping overflow, `Div` ordering, a real div-by-zero trap, the deep
  recurrence fold, cast barriers, a folded branch condition) through the reference
  **interpreter as oracle**, compared under **gcc and clang** at `-O2` with and
  without the flag, including heap and data-stack for the sequence case — all
  identical. Re-measuring the cross suite as default-vs-direct under both
  placements and both compilers: recurrence gain retained (clang `50.8 → 34.6 ms`),
  **no repeatable regression** (`seq_temporary` ~65 ms, `seq_interleaved` ~20 ms /
  RSS ~24.7 MB, `manifest_parse` ~317 ms — flat within spread under heap and
  data-stack). The owner's criterion for defaulting direct-local emission (gain
  retained, no repeatable regressions) is **met**; kept opt-in this slice pending
  that decision. Structured-loop emission remains separate (did not contribute).
- **M4 direct-local emission is now the default**: `cave build`/`run` use the
  direct-local emitter by default (`emit_program_with` likewise). `--no-direct-locals`
  selects the previous named-temporary emitter; `--experimental-direct-locals` is
  a compatibility alias for the default. Verified: an ordinary `--emit-c` build
  emits the folded form and declares no inlined temporaries, `--no-direct-locals`
  restores the previous form byte-for-byte, and the alias equals the default;
  observable output is identical across all three selections and across debug and
  `--release` builds (`default_emitter_is_direct_locals_with_opt_out`). The whole
  `docs/ai/examples` corpus is ASan/UBSan/LSan-clean through the new default under
  both placements (`bench/sanitizer_sweep.sh` — ALL CLEAN). Reproduce the
  default-vs-previous emitter contrast with `bench/cross/direct_compare.sh`.
  Structured-loop emission stays opt-in; compiler/optimization defaults unchanged.

**M5 (modules + language generality): in progress.**

- **M5 local module workflow (ADR 0017)**: one file = one module; `pub` exports;
  `use m::item` imports; `m::item` direct paths; private-by-default; a `use` of a
  missing module file (E0600), an otherwise-unavailable module (E0601), a
  non-`pub`/non-existent item (E0602), an import collision (E0603) and a
  resolved explicit `use` cycle (E0604) are errors; qualified expressions alone
  do not add cycle edges; **type identity includes the defining module**. The
  compiler loads the entry module and every transitively-referenced module from
  the entry's source root or an explicit `--dep name=dir` root, links them into
  one qualified-name program, and compiles. C symbol encoding is length-prefixed
  and injective, so `a::b__c` and `a__b::c` cannot collide (`45e67a2`). Verified:
  a two-file single-package program and a two-package `--dep` program both build
  and run; diagnostics carry per-file name/line via a multi-segment `SourceMap`
  and base-offset lexing. The package manager (Quarry) stays Cave-native in M8.
  Glob imports/re-exports deferred.
  Explicit-import cycle verification in this worktree: `cargo fmt --all -- --check`
  and `cargo clippy --workspace --all-targets -- -D warnings` passed;
  `cargo test -p cave-cli --test e2e modules_explicit -- --nocapture` passed (2),
  and `cargo test -p cave-cli --test e2e modules_ -- --nocapture` passed (13).
  `cargo test -p cave-cli --test e2e quarry_ -- --nocapture` passed 43 of 44;
  LeakSanitizer failed under the environment's tracing restrictions. `cargo test --workspace` stopped at `bench_magma_failures` because socket creation was
  denied (EPERM). A standalone `cave check` scan of 58 `.cave` files under
  `examples/`, `packages/`, and `docs/ai/examples/` found no E0604; 12 standalone
  checks failed for other reasons, so this is not a package-build verification.
  The worktree's Git metadata points to an unavailable repository, preventing
  checkpoint, status, and Git diff verification.

- **M5 tagged unions (ADR 0018)**: `enum` types whose variants carry zero or
  more positional, copyable payload fields; `pub enum` exports the type and all
  variants. Construction is always enum-qualified (`Shape::Circle(5)`,
  `Shape::Unit`); consumption is an exhaustive `match` **statement** (every
  variant exactly once, no wildcard, positional arm binders), with E0700–E0704
  diagnostics and definite-return through a fully-returning match. Type identity
  includes the defining module. IR gains `MakeEnum`/`EnumTag`/`EnumField`
  (verified); the C backend lowers to a `{ int32_t tag; union {...} }` struct.
  The loader stays silent on a missing *expression* qualifier so `Enum::Variant`
  is not mistaken for a module (a `use` of a missing module is still E0600).
  Verified: a public enum defined in one module and consumed in another runs
  identically through both the **interpreter** and the **C backend** (ASan/UBSan
  clean), plus construction/match, exhaustiveness/arity/unknown-variant
  negatives. Deferred: match expressions, wildcard/nested patterns, owning
  payloads.

- **M5 generics (ADR 0019)**: generic `enum`/`fn` declarations
  (`enum Option<T>`, `fn choose<T>`), applied types (`Option<i32>`,
  `Result<i32, bool>`), explicit type arguments via turbofish
  (`choose::<bool>(...)`), and inference — function type arguments from argument
  types, enum type arguments from payload arguments or (for payload-free
  variants like `Option::None`) the expected type. Resolved entirely in the
  checker by **monomorphization**: each `(generic, concrete types)` pair becomes
  a concrete enum/function with a length-prefixed, injective instance name, so
  the IR, C backend, and interpreter are unchanged. Diagnostics E0705
  (ambiguous), E0706 (conflicting), E0707 (arity / non-generic); type arguments
  and payloads must be copyable. Verified: a library exporting `Option`,
  `Result`, and a generic `choose<T>`, consumed by a module that instantiates
  `choose` at `i32` and `bool` and constructs and exhaustively matches both
  enums, produces identical output through the **interpreter** and the **C
  backend** (ASan/UBSan clean), plus ambiguity/arity/conflict negatives.
  `Option<T>`/`Result<T, E>` are now ordinary library enums. Deferred: turbofish
  on construction, generic structs, trait/where bounds.

- **M5 standard library + `?` (ADR 0020)**: `Option<T>` and `Result<T, E>` ship
  as `pub` generic enums in a **built-in `std` module** — its source
  (`std/std.cave`) is embedded via `include_str!` and injected by the loader
  whenever a program references module `std`, so `use std::Option` resolves with
  no source root or `--dep`. Explicit imports only (no automatic prelude yet);
  type identity includes the module, so the same `std` type passes across a
  module boundary. Postfix **`?`** (ADR 0020 for `std::Result`, ADR 0021 for
  `std::Option`) evaluates its operand once and yields the success payload, else
  returns early: `result?` returns `Result::Err(e)` from a function returning
  `std::Result<_, E>` (same `E`); `option?` returns `Option::None` from a
  function returning `std::Option<_>` (no error type, so operand and return
  payload types may differ, e.g. `Option<i32>?` in a function returning
  `Option<bool>`). It lowers entirely to existing enum/branch/return IR (backends
  unchanged, early-return arm carries a payload only for `Result::Err`), and
  because the early exit is a real `Return`, **drop elaboration drops every live
  owning local exactly once** on both the error and `None` paths. A generic
  function's type arguments are inferred from value arguments only — the return
  type never drives them, so a return-only type parameter needs turbofish
  (regression pinned down). Diagnostics E0708 (`result?` outside a `Result`
  function), E0709 (error-type mismatch), E0710 (operand not a canonical
  `Result`/`Option` — e.g. a user enum named `Option`), E0711 (`option?` outside
  an `Option` function). Verified: a two-module program sharing a `std` type
  across its boundary; `?` success/early paths for both `Result` and `Option`
  (incl. `Option<i32>?` → `Option<bool>`) producing identical output through the
  **interpreter** and the **C backend**, with the operand evaluated once and
  post-`?` code skipped on the early path; a live `[i32]` local dropped exactly
  once on both the `Err` and `None` early returns (ASan/UBSan clean, both
  placements). Deferred (separate decisions): automatic prelude, `From`-style
  error conversion.

- **M5 move-only enum payloads (ADR 0022)**: an enum variant may carry an
  **owning** payload (`Option<str>`, `Option<[i32]>`, `Result<str, i32>`).
  Construction moves the payload into the enum; a by-value `match` consumes the
  enum and moves the active payload to the arm binder; `?` follows the same move
  and cleanup rules; an unmatched owning enum drops only its **active** payload
  at scope end, exactly once on every path. Type properties are now enum-aware
  (`EnumTable::{is_copyable, is_move_only, needs_drop}` recurse through the
  table, cycle-guarded) and used by the checker's move/copy choice, the IR
  verifier, drop elaboration, and `cave analyze`. `match`/`?` lowering reuses the
  existing `Move`/`Drop`/`EnumField` IR — a move-only subject/operand is read
  with `Move` (consuming its slot so drop elaboration doesn't double-drop it), a
  copyable one with `Load` — and the C backend emits a per-enum `cave_drop_*`
  that switches on the tag and drops the active variant's owning fields; the
  interpreter is unchanged. References are rejected as payloads (E0407), and an
  owning enum may not sit in a struct/array/sequence (E0506/E0507), keeping drop
  confined to enums and sequences. Verified: construction/`match`/drop and `?`
  with owning `str`/`[i32]` payloads produce identical output through the
  **interpreter** and the **C backend**, ASan/UBSan/LeakSanitizer clean under
  both placements (incl. the `owning_enums.cave` example); use-after-move
  (E0500) for a consumed enum and a moved payload, plus the aggregate/reference
  negatives. As a close-out, `?` is verified to *transfer* an owning payload
  across both the success continuation (`Option<str>?` on `Some`) and the early
  return (`Result<i32, str>?` on `Err`, the owning error string moved out), with
  the caller consuming the propagated owner — interpreter + native, sanitizer-
  clean under both placements. Deferred: owning enums inside aggregates.

- **M5 move-only generic function type arguments (ADR 0023)**: a generic
  *function*'s type arguments may now be move-only (owning) — `str`, `[i32]`,
  `Option<str>` — not only copyable ones (generic *enum* type args were already
  freed in ADR 0022). No new ownership rule: after monomorphization (ADR 0019)
  each instance is an ordinary concrete function, so the existing copy/move/drop
  rules apply to the substituted type directly; the only change is removing the
  copyability gate on a generic function's type arguments in the checker (the IR,
  C backend, and interpreter are unchanged, and no diagnostic code is added).
  Verified with `fn identity<T>(value: T) -> T` at `i32`, `str`, and
  `Option<str>`: the copyable argument is retained by the caller, a move-only
  argument is moved (reuse is E0500), and the returned owner (including an
  unmatched owning return) is consumed and dropped exactly once — identical
  output through the **interpreter** and the **C backend**, ASan/UBSan/LSan clean
  under both placements (the `generic_move_only.cave` example). Deferred:
  owning enums inside aggregates, trait/where bounds, implicit error conversion.

- **M5 C FFI, first slice (ADR 0024)**: `extern "C" fn name(...) [-> ty]`
  declares a foreign function with no Cave body. Only the fixed-width integers
  `i32`/`i64`/`u8` (and a `void` return) cross the boundary — the mapping to
  `int32_t`/`int64_t`/`uint8_t` is identity, so nothing is marshalled. The
  declared (unqualified) name is the raw C link symbol; the Cave name is
  module-qualified like any item (`pub` exports it). A call type-checks against
  the declared signature and lowers to the existing `Call` IR with a new
  `CallTarget::Foreign(symbol)`; the C backend emits an `extern` prototype and a
  direct call, and `cave build`/`run` take a repeatable `--link <file|flag>`
  passed to the C toolchain (libc links automatically). The reference
  interpreter has no FFI and **traps clearly** on a foreign call
  (`ExecResult::trap`) rather than fabricating a result. Diagnostics: E0712
  (unsupported ABI), E0713 (unsupported type), a clear link-failure message for
  a missing symbol, and the interpreter trap. **Verified**: a fixture taking and
  returning `i32`/`i64`/`u8` links via `--link` and runs natively
  (ASan/UBSan clean); the three diagnostics fire; the interpreter refuses a
  foreign call (naming the symbol) while an uncalled extern still interprets.
  The first stdlib wrapper built on it is a **built-in `fs` module** (ordinary
  Cave over libc descriptor calls: `close_fd`, `dup_fd`, `sync_fd`,
  `truncate_fd`, `seek_fd`+`seek_*`, `is_terminal`), injected like `std`, linking
  libc with no `--link`; verified (`dup_fd(1)` then `close_fd` twice → `0`, `-1`)
  and swept sanitizer-clean under both placements (the `ffi_fs.cave` example).
  Deferred: pointers and borrowed buffers (and their lifetime rules), foreign
  ownership, `bool`/enum/struct marshalling, callbacks, varargs, symbol
  renaming, errno, and path/buffer filesystem ops (open/read/write).

- **M5 C FFI, borrowed-buffer slice (ADR 0025)**: an `extern "C"` **parameter**
  may now be a borrowed byte buffer — `&bytes`/`&str` (read-only) or
  `&mut bytes` (writable) — which the C backend expands to a
  `(const uint8_t */uint8_t *, size_t)` pointer+length pair read off the buffer
  header (no copy/marshalling). `&mut str`, non-`u8` buffers, and buffer
  *returns* are rejected (`E0713`/`E0412`). Safety is **entirely the existing
  borrow checker**: a buffer argument is an ordinary `&`/`&mut` borrow, so
  `f(&buf, &mut buf)` conflicts (`E0401`), the owner stays live for the call,
  and the reference cannot escape; the foreign side's documented obligations are
  to respect the length and never retain the pointer. An empty buffer crosses as
  `(NULL, 0)`. The IR, verifier, drop elaboration, and interpreter (still traps
  on any foreign call, including buffer calls) are unchanged — only the C
  backend's prototype/argument emission differs. A **target guarantee** makes
  the `i64`↔`off_t`/`ssize_t` and length↔`size_t` assumption explicit: a program
  with any `extern "C"` includes `<sys/types.h>` and statically asserts those
  types are 8 bytes, so a non-LP64 target fails to compile rather than
  miscompiling the boundary. Built on this, the `fs` module gains
  `pub extern "C" fn read(fd: i32, buf: &mut bytes) -> i64` and
  `write(fd: i32, buf: &bytes) -> i64` (i.e. `fs::read`/`fs::write`) over
  existing descriptors, with documented **partial-transfer / EOF(`0`) /
  error(`-1`)** semantics. **Verified**: a C fixture reading `&bytes` and writing
  `&mut bytes` links, runs, and is ASan/UBSan clean — including empty source and
  destination buffers — under both placements; the conflicting-borrow (`E0401`)
  and `&mut str` (`E0713`) rejections fire; `fs::write` to stdout is observable,
  to a bad fd returns `-1`, and `fs::read` at EOF returns `0`; a write→seek→read
  round-trip over a scratch descriptor returns the bytes then `0` (partial/EOF);
  the `ffi_buf.cave` example (libc `write` over a borrowed buffer, incl. an empty
  one) is swept sanitizer-clean under both placements. Deferred: foreign
  ownership and allocator pairing, open-by-path (NUL-termination / interior-NUL
  rules), non-`u8` buffers, slice views, callbacks, varargs, symbol renaming,
  and errno.

- **M5 C FFI, open-by-path + header-checked shims (ADR 0026)**: Cave no longer
  emits its own prototype for a libc symbol — the `fs` module routes every libc
  call through a C shim (`std/fs_shim.c`) that `#include`s the real headers and
  calls libc through its **actual** declaration (crucially `open`, which is
  variadic), exposing fixed-width `cave_fs_*` symbols Cave binds to. (Equal type
  width — ADR 0025's assertions — did not prove a hand-written prototype matched
  libc's declaration; the shim makes each call compiler-checked against the real
  headers.) The shim is embedded in the compiler and **appended to the generated
  C** whenever a program uses `fs`, so the single translation unit links
  standalone (`run`/`build`/`--emit-c`/sweep, no `--link`); a program with any
  `extern "C"` emits `#define _POSIX_C_SOURCE 200809L` as its first line so the
  shim's POSIX declarations are in scope. An `extern` declaration may carry a
  **link-name clause** `= "symbol"` (ADR 0026) decoupling the C link symbol from
  the Cave name (reusing the `symbol` field from ADR 0024); it is used so the
  public buffer bindings `fs::read`/`fs::write` — which cannot be Cave wrappers
  because an exclusive `&mut` is not reborrowable — link to the shim's
  `cave_fs_read`/`cave_fs_write`. **`fs::open(path: &str) -> i32`** does
  read-only open (creation flags/modes deferred) with path validation in
  ordinary Cave: it rejects an interior NUL (returns `-2`, **before any
  syscall**), appends a trailing NUL in a fresh owned buffer, and borrows that
  buffer for the shim call; it returns a descriptor `>= 0` (closed with
  `close_fd`), `-1` on an OS error (e.g. a missing file), or `-2` on an
  interior-NUL path. **Verified**: opening and reading a real fixture file (then
  EOF), a missing path (`-1`), and an interior-NUL path (`-2`) through `cave run`
  — the native cases ASan/UBSan clean under **both** placements; the emitted C
  declares `cave_fs_*` and embeds the shim (never a bare libc prototype); the
  link-name clause parses (and a non-string after `=` is a parse error); the
  `fs_open.cave` example (open `/dev/null`, read EOF, close) is swept
  sanitizer-clean under both placements. Deferred: foreign ownership, `open`
  creation flags/modes, non-`u8` buffers, errno/`Result` error reporting.

- **M5 C FFI, typed fs errors + exclusive create (ADR 0027)**: a copyable
  `pub enum FsError { InteriorNul, Os(i32) }` in the `fs` module (`Os` carries
  the libc `errno`). The shim captures `errno` **immediately** after a failed
  `open` and encodes it in the single `i32` return — a descriptor is `>= 0`, a
  failure is `-errno` (`< 0`) — so one call carries both with **no cast on the
  Cave side** (Cave has no integer conversions; the wrapper builds `Os(0 - r)`,
  all in `i32`). **`fs::try_open(path) -> Result<i32, FsError>`** (read-only) and
  **`fs::create_new(path) -> Result<i32, FsError>`** (`O_WRONLY|O_CREAT|O_EXCL`,
  mode 0644) share the type; `Result::Ok(fd)` infers `E = FsError` from the
  return type (no turbofish). `create_new` fails with `Err(Os(EEXIST))` if the
  destination exists, **leaving its contents intact**. The existing `fs::open`
  is unchanged (OS errors collapse to `-1`, interior NUL to `-2`). **Descriptor
  ownership** is documented: every call returning a descriptor (`open`,
  `try_open`, `create_new`, `dup_fd`) transfers it to the caller to `close_fd`;
  the descriptor ops (`read`/`write`/`seek_fd`/…) do not. **Verified**: a native
  **create → write → close → reopen → read** round trip returns the written
  bytes; a second `create_new` fails with `EEXIST` and the contents survive; a
  missing path gives `Err(Os(ENOENT))` and an interior-NUL path
  `Err(InteriorNul)` (before any syscall) — through `cave run` and ASan/UBSan
  clean under **both** placements; the `fs_error.cave` example (typed
  missing/NUL/`/dev/null` paths) is swept sanitizer-clean under both placements.
  Deferred: foreign ownership / an owning file-handle type, creation flags/modes
  beyond this pair, symbolic `errno` constants.

- **M5 C FFI, owning file handles (ADR 0028)**: a built-in **move-only,
  needs-drop** type **`File`** (`Ty::File`) whose runtime representation is its
  `i32` descriptor, which it **closes exactly once on scope exit**. Being
  move-only + needs-drop, it reuses the *existing* ownership machinery with no
  special cases: move checking (`E0500` on reuse after a move or an explicit
  close), drop elaboration (close on ordinary **and** early returns), owning
  enums (`Result<File, FsError>` is an owning enum — `Ok(File)` drops if
  unmatched, and `?` moves the handle out), and the owning-in-aggregate ban
  (`E0506`). Three low-level intrinsics (`file_adopt(i32) -> File`,
  `file_fd(&File) -> i32`, `file_release(File) -> i32`) bridge `File` and its
  descriptor (`File` never crosses the FFI boundary); the C backend emits a
  `cave_drop_file` destructor that makes **one** `cave_fs_close` attempt and
  **never retries** (the descriptor is released even on `EINTR`, so a reused
  number could be closed by mistake) — exactly-once is a compile-time guarantee
  (a handle is dropped **or** explicitly closed, never both). The `fs` module
  gains **`open_file`/`create_file(path) -> Result<File, FsError>`** (owning; no
  explicit close needed — the handle drops). The **normal I/O path borrows the
  handle**: **`read_file(&f, &mut buf)`**/**`write_file(&f, &buf)`** are direct
  foreign bindings where `&File` crosses as a *pointer to the descriptor*, so no
  raw `i32` is ever exposed. **`close(f) -> i32`** consumes the handle, closes
  once, and reports; **`into_fd(f) -> i32`** is the explicit *consuming*
  ownership transfer (hand the descriptor and the close duty to the caller); and
  **`fd(&f) -> i32`** remains a documented **escape hatch** (borrow only — do not
  `close_fd` its result, since the handle still owns it). The low-level
  intrinsics (`file_adopt`/`file_fd`/`file_release`) are **gated to the `fs`
  module** (`E0200` elsewhere), so ordinary code cannot fabricate a handle or
  pull a live handle's descriptor out. The raw descriptor APIs
  (`open`/`try_open`/`create_new`/`read`/`write`/`close_fd`/…) are unchanged for
  callers who manage their own descriptors. The shim functions are now **weak**
  default
  definitions, so a program may override one — a test fixture overrides
  `cave_fs_close` to **count close calls**, directly checking exactly-once
  cleanup. **Verified**: a native **create → write → close → reopen → read**
  round trip over owning handles returns the written bytes with **exactly one**
  close per handle (explicit close and scope-exit drop counted); `?` moves a
  `File` out of a `Result` and it drops once while an error path opens no handle
  (count unchanged); `E0500` after a move and after an explicit close; `E0506`
  for `File` in a struct — all ASan/UBSan clean under **both** placements (the
  `fs_file.cave` example swept clean). The boundary close-out is verified too:
  `read_file`/`write_file` round-trip, `into_fd` ownership transfer (the handle
  does not drop-close; the caller's `close_fd` is the one close), and the gated
  intrinsics (`E0200` when `file_adopt`/`file_fd`/`file_release` are called
  outside `fs`). Deferred: foreign *buffer* ownership / allocator pairing, extra
  `open` flags/modes, symbolic `errno`.

- **Manifest checkpoint (Quarry workload)**: `docs/ai/examples/manifest.cave` is
  a realistic early-Quarry program — it opens a manifest with `fs::open_file`,
  **reads it in 4-byte chunks** with `fs::read_file` (so fields are assembled
  across read boundaries), accumulates into an owning `bytes` buffer, and
  **parses a package `name` and one local dependency `path`**. Keys are matched
  **exactly by content** with `std::bytes_eq` (a shared prefix like `nam`/`named`
  or an empty key is no longer mistaken for `name`, unlike the earlier
  first-byte classification). A missing `name` is **malformed**: the program
  writes a diagnostic to **stderr** with `fs::write_all` (short-write-safe) and
  exits non-zero. The read loop narrows a successful `read_file` count (`i64`)
  to an `i32` index with `n as i32` and handles a read error (`n < 0`) before
  that conversion; the name's bytes are summed by widening each `u8` with
  `byte as i32`. Verified end to end (valid parse; missing manifest → `-1`;
  shared-prefix/empty/ split-across-reads key cases; a no-`name` manifest →
  stderr diagnostic + non-zero exit; ASan/UBSan clean on both the valid and the
  malformed/`write_all` paths).
  - **Identified blocker — process execution — now resolved (ADR 0030).**
    Dependency *resolution* was already expressible (a probe built
    `<dir>/<dep>/Quarry.toml` by byte concatenation, `to_str`'d it, and
    `fs::open_file`'d the dependency's own manifest). *Building* needed to run
    the compiler; `proc::spawn_wait` (below) now provides that, and the
    acceptance test builds an app with a local `--dep` and runs the result from
    a Cave driver. Companion gap for a fuller build driver: **directory
    enumeration** (`opendir`/`readdir`) for source discovery (side-steppable by
    listing files in the manifest). Ergonomic friction still open: path/string
    building is byte-by-byte, and an exclusive reference cannot be reborrowed, so
    a helper taking `&mut bytes` and forwarding it (e.g. an `arg_append` wrapper)
    is not yet expressible — argv is built with a fresh `&mut` borrow per append.

- **M5 byte-comparison + descriptor-write helpers**: two ordinary-Cave library
  helpers added for the manifest workload (no language change). `std::bytes_eq(a:
  &bytes, b: &bytes) -> bool` compares two borrowed byte buffers by length then
  content — the canonical exact match for a key/token, expressible today over
  whole-buffer borrows (`len`/indexing through `&bytes`, ADR 0015). `fs::write_all(fd:
  i32, buf: &bytes) -> bool` writes a whole buffer to a descriptor, looping over
  **short writes** and stopping on error or zero progress (`false`); it is the
  correct way to emit a complete message (e.g. a diagnostic to stderr, fd 2).
  Lacking a sub-buffer slice, it copies the unwritten remainder each pass (fine
  for small buffers; a future slice view makes it zero-copy). Verified: `bytes_eq`
  across equal/shared-prefix/empty cases, and `write_all` end to end via the
  manifest's stderr diagnostic (sanitizer-clean).

- **M5 process execution (ADR 0030)**: a built-in **`proc`** module (injected and
  shim-linked like `fs`, ADR 0026) with one synchronous operation
  `proc::spawn_wait(path: &str, argv: &bytes) -> ProcResult`. It runs the
  executable at `path` with an argument vector, **inherits** stdin/stdout/stderr,
  and **waits** for the child, built on a header-checked **`posix_spawn` +
  `waitpid`** shim (`std/proc_shim.c`). Execution is `execv`-style: `path` is used
  literally (no `PATH` search), and there is **no shell**, so arguments reach the
  child verbatim (spaces/metacharacters literal). `argv` is a caller-owned
  **packed byte buffer** — each argument (possibly empty) followed by a NUL;
  `argv[i]` points into it in place — since Cave has no list-of-buffers type. It
  is the whole argv **including `argv[0]`** (so `argv[0]` and the executed `path`
  may differ). `proc::arg_append(buf: &mut bytes, arg: &bytes) -> bool` builds it
  with validation in ordinary Cave (rejects an interior NUL, preserves an empty
  argument); the shim also validates the buffer before constructing `argv`.
  Outcomes are kept separate in `enum ProcResult { Exited(i32), Signaled(i32),
  SpawnError(i32), WaitError(i32) }` — a launch failure (errno) distinct from the
  child's exit code and from a terminating signal. The shim encodes its outcome
  as one non-negative `i64` (`tag*1000 + payload`; the wrapper decodes with `/`
  and `%`, no bit ops, no FFI extension). The interpreter traps on the foreign
  call (native-only, like all FFI). **Verified**: a Cave driver builds a small app
  with one explicit local `--dep` (output and dep paths containing **spaces**,
  passed as single literal arguments) and runs the result, which exits **nonzero**
  (7) — the acceptance test; `spawn_wait` reports `Exited(0)`/`Exited(3)` and a
  missing path as `SpawnError(ENOENT)`; and the shim's `malloc`/`argv` path is
  ASan/UBSan clean. The `spawn.cave` example is swept clean under both placements.

- **M5 command-line arguments (ADR 0031)**: a built-in **`args`** module —
  `args::count() -> i32` (argc, including the program name) and `args::get(i: i32,
  out: &mut bytes) -> bool` which **copies** argument `i`'s bytes into a
  caller-owned buffer (false if out of range). Ownership is deliberately simple:
  the program owns the copy; nothing borrows across the FFI boundary. Arguments
  are **raw bytes** (argv is not guaranteed UTF-8); `get` is ordinary Cave over
  three header-checked shim primitives, copying a byte at a time (an `i32` byte
  widened with `as u8`). When a program uses `args`, the C backend emits
  `int main(int argc, char **argv)` and publishes them into globals the shim
  reads (non-`args` programs stay `int main(void)`); the interpreter traps on the
  foreign call (native-only). **UTF-8 policy**: a program needing a `str` path
  from an argument validates it with `is_utf8` first and reports an error rather
  than letting `to_str` trap. **Verified**: an `args` program prints argc and each
  argument's bytes (a space preserved literally); Quarry uses it as a CLI (below).

- **Quarry vertical slice (first Cave-native local build, now a CLI)**:
  `quarry/quarry.cave` is the first Quarry written in Cave — a real
  local-dependency build driver assembled from the shipping pieces (`args` for
  the CLI, `fs::open_file`/`read_file` for I/O, `std::bytes_eq` for exact key
  matching, `fs::write_all` for stderr diagnostics, `proc::spawn_wait` to run the
  compiler). It is invoked **`quarry build --compiler <path> --manifest
  <path>`** (replacing the earlier `quarry.in` bootstrap file): the compiler path
  is explicit, it reads a manifest declaring an optional app `entry` file and
  **one or more** dependencies (repeatable `dep:alias=root`), **resolves those
  relative paths against the manifest's own directory**, rejects a **duplicate
  alias** before invoking the compiler, and runs `cave build <entry>` with **one
  `--dep <alias>=<root>` per entry** and `-o <manifestdir>/quarry-out`, reporting
  the compiler's outcome
  (exit 0, or a nonzero exit with a diagnostic on a build failure, a missing
  dependency root, or a failure to launch the compiler). **Conventional layout**:
  a manifest that omits `entry` uses **`src/main.cave`** (Cave resolves the
  package's other modules from that file's directory, so no directory scan is
  needed); an explicit `entry` overrides it. If the **resolved entry file is
  missing**, Quarry reports that resolved path before invoking the compiler, so
  the user knows exactly what to fix. **Output preservation**: `cave build -o`
  **publishes atomically** (builds to a unique temp beside the target, renames
  over it only on success — below), so a **failed rebuild anywhere, including the
  linker, leaves the previous `quarry-out` byte-for-byte intact**, and a failed
  first build publishes nothing. Quarry relies on that guarantee. Missing/unknown/valueless arguments print a
  usage line to stderr with a nonzero exit; a non-UTF-8 path argument is reported
  (not trapped). Committed examples live in `quarry/example/` (one dependency,
  default entry) and `quarry/example-multi/` (an app calling **two**
  dependencies, one dep root path containing a space). **Verified** (launched
  from a working directory **different** from the project, with **spaces** in the
  project/dep/output paths passed as single literal arguments): the one-dep
  example builds via the default entry and prints `42`; the two-dep example
  builds and prints `42` (40 + 2); an explicit `entry` override builds; a missing
  entry reports its resolved path; a **duplicate dependency alias** is rejected
  with a diagnostic and no build attempted; a failed rebuild after a successful
  one (frontend **or linker** failure) leaves the previous executable
  byte-for-byte; a missing dependency root (incl. a missing *second* root) and an
  app compiler error each exit nonzero with `quarry: build failed`; usage on bad
  args; a non-UTF-8 path is reported not trapped; and the **actual build path**
  (arg parsing, byte copies, manifest read, argv packing, `posix_spawn`) runs
  **ASan/UBSan-clean**. Directory enumeration (`opendir`/`readdir`) is deferred
  until a concrete feature — e.g. discovering multiple build targets — needs it.

- **M5 transitive local dependencies + package-scoped bindings (ADR 0032)**:
  Quarry now resolves a **transitive** local-dependency graph and the compiler
  **enforces the dependency boundary**. The compiler gains a package-scoped
  binding flag `--dep-edge <importer-src-dir> <alias> <dep-src-root>` (three
  separate args, so paths may contain spaces/`=`/`:`): module resolution is
  scoped to the importing module's **source directory** (built-in → scoped edge →
  global `--dep` → same-dir sibling). An alias that resolves to no file in the
  importer's scope — an undeclared dependency — is caught as **E0600** (missing
  `use`, with the "not a declared dependency" hint) or **E0601** for a bare
  qualified reference. The global `--dep` stays for direct single-level builds.
  Quarry (ordinary Cave) reads each package's manifest
  transitively (a dependency's manifest sits at `<package>/quarry.manifest` beside
  its `<package>/src` root; a non-`src` or manifest-less root is a leaf),
  resolves every relative path against the declaring manifest's directory, and
  emits one edge per graph edge. It reports graph errors **before** the compiler
  runs: a **missing dependency source** names the declaring manifest and resolved
  path; a **cycle** is detected by **canonical package identity** — each package's
  **filesystem-resolved** source directory (`fs::realpath`, ADR 0033), so two
  paths that reach the same dir **including through a symlink** are one identity —
  not by alias, so a cycle that returns to the same package under a *different*
  alias (or through a symlink) is caught, while the reported chain keeps the
  **aliases** for readability (`pa -> qmod -> pb`); a realpath failure reports the
  declaring manifest and the path tried. The traversal is a recursive collector
  that pushes each resolved edge into a shared owning `[Edge]` accumulator and
  recurses into the *same* sequence through a reborrow (`&mut *edges`, ADR 0036);
  the ancestor id/alias chains pass down by shared reference. The graph is an
  owning `[Edge]` (ADR 0039) — no packed edge buffer — packed into argv only at
  the `proc::spawn_wait` boundary. **Verified** with a committed three-package chain
  `quarry/example-chain/` (app → greet → format), launched from a different
  working directory: it builds and prints `42`; `app` **cannot import `format`**
  without declaring it (build fails, no executable); a missing transitive root
  reports the declaring (`greet`) manifest and the resolved path; a same-alias
  cycle, a **different-alias** cycle (app → P via `pa` → Q → P via `pb`), and a
  **symlink** cycle all report the alias chain; a chain that reuses an alias for
  two **different** packages is not a false cycle; and the recursive build path is
  ASan/UBSan-clean. A package reached by more than one importer (a diamond) has
  its **outgoing dependencies walked once**: `collect` tracks completed packages
  by **canonical source root** in a `completed` set threaded alongside `edges`,
  distinct from the active cycle-detection chain (the chain shrinks as recursion
  unwinds; `completed` only grows). Each importer still gets its binding edge to
  the shared package, but the shared package's own manifest is read once and its
  outgoing edges emitted once, in deterministic depth-first order. **Verified**
  with a deeper diamond `app → {libx, liby} → shared → leaf`: the build is
  correct (the one `shared → leaf` edge resolves for `shared` reached via both
  branches, prints `322`) and a recorder standing in for the compiler confirms
  the `leaf` edge is emitted once while both `shared` bindings are present, in a
  fixed order; sanitized (ASan+UBSan+LSan) over the deeper diamond stays clean.
  This also made the compiler's **scoped dep-edge lookup key by the canonical
  importer directory** (symlinks and `..` resolved), the same identity it already
  uses for module identity (ADR 0034) — previously it keyed by the textual path.
  When one diamond branch reaches the shared package by its real path and the
  other through a symlink, Quarry's canonical de-dup emits the shared package's
  single outgoing edge with the `from` of whichever branch was declared first,
  while the compiler loads the shared package via the other branch's path; a
  textual key missed that edge when the **symlink branch was declared first**, so
  the shared module's own `use` failed to resolve. Canonical keys fix it in
  either order. **Verified** with a symlinked deeper diamond built in both
  declaration orders: each prints `322`, emits `shared → leaf` once, and keeps
  both `shared` bindings. Deferred: directory discovery, version solving, and
  registries.
- **Quarry native-link requirements (ADR 0043)**: a manifest may declare `link:`
  entries — a linker flag passed as-is (`link:-lcurl`, `link:-L/opt/lib`) or a
  link-input file (`.c`/`.o`/`.a`) resolved against the declaring manifest's
  directory (`link:adapter.c`). They are collected **transitively** across the
  graph (a dependency's native requirement reaches any app that uses it) and
  de-duplicated, then passed to the compiler as `--link <value>`. A **missing
  system dependency** (a `-l<lib>` the linker cannot find) now produces an
  **actionable error** naming the library and telling the user to install it — the
  compiler recognizes the "cannot find -l…" linker failure across GNU ld / lld /
  macOS ld — instead of the generic "C compiler failed on generated code" message.
  **Verified** (the package-with-a-native-library readiness test): a package that
  ships a C adapter and declares `link:adapter.c` is consumed by a **separate
  app** from a **clean workspace**, built from a **different working directory**,
  and runs (a value computed through the adapter); a missing system dependency
  fails with the actionable error and produces no executable; a failed native-link
  rebuild preserves the last working executable; the Quarry build path is
  sanitizer-clean. A package's native link inputs (`adapter.c`, `-l<lib>`) are
  **part of the code a consumer trusts** when building the dependency — compiled
  into its executable and run with its privileges, forwarded by Quarry without
  sandboxing (ADR 0044 trust note). Deferred: registry, network fetch, version
  solving, and automatic system-library discovery.
- **Built-in `http` transport + Cave Fetch (ADR 0044)**: a synchronous HTTP/HTTPS
  client as Cave's first standalone package, over a narrow libcurl transport in
  `std` (per the constitution: a package is native Cave; foreign bindings live in
  `std`). `std/http` is a built-in module (like `fs`/`proc`) — `perform`/`take_body`
  with the libcurl handles/callbacks in `std/http_shim.c`; the body is buffered on
  the C side (bounded 8 MiB) and taken into a Cave buffer sized to the actual length
  (no pre-sizing), every allocation paired, global state cleaned via `atexit`.
  `packages/fetch` is **pure Cave** over `http` (no C, no `link:`): `get`/`post`,
  request headers and a byte body, `Response { status, body }` (a non-2xx like 404
  is a normal `Ok`; body owned), `Options { timeout_ms, ca, insecure }`, typed
  `FetchError { Transport, Timeout, TooLarge, BadRequest }`. **libcurl is linked
  only when `http` is used** (the driver adds `-lcurl` just then), so an ordinary
  program builds with no libcurl while a Fetch consumer links it transitively.
  **Verified** end to end through Quarry against a local server: GET, POST with a
  binary body (NUL/high bytes round-trip), a header echoed, a 404 normal, a
  `Timeout`, the 8 MiB `TooLarge` limit, and TLS trusted (CA pinned → 200) vs.
  untrusted (default store → `Transport`); the shim is ASan+UBSan+Leak clean (GET
  and POST); an ordinary program builds without libcurl and an http build on a
  libcurl-less toolchain names `curl` (both via a `cc` wrapper). **Transport
  invariant** — each request owns its own response bytes — is pinned: in one
  process, a held successful response stays intact while a second request fails
  (size limit) and a third succeeds, the error path leaves no stale body, and the
  third request gets only its own bytes, all leak-clean under ASan+UBSan+Leak. The
  package ships a `README.md` (GET + binary POST, the Quarry command, the libcurl
  prerequisite) — a documented path from checkout to a working request. The
  README's own `cave` blocks are **built through Quarry from a fresh package copy
  and a different working directory and run against the local server**: the GET
  example returns the expected body and the binary POST preserves the exact bytes
  (the server accepts only the README's precise payload). **Response headers** are
  a separate OPT-IN API (`get_with_headers`/`post_with_headers` → `Exchange`), so
  the preview `get`/`post`/`Response` stay as shipped and no `FetchError` variant
  is added (the header limit reuses `TooLarge`). The transport captures the final
  response's headers in received order with repeated fields preserved
  (`Set-Cookie`); lookup is case-insensitive, values are bytes; interim `1xx`
  headers **and** chunked-transfer **trailers** are excluded (the shim resets on
  each status line and marks the initial block done at its blank line), so
  `Exchange` is the final response's initial header block; header storage is
  bounded separately from the body (64 KiB), via a `want_headers` flag and a
  `take_headers` call paired with `take_body`. Verified through the Quarry test:
  mixed-case lookup, duplicate `Set-Cookie` in order, `1xx` exclusion, a chunked
  trailer with an already-present field not changing the lookup (body intact), the
  header limit as `TooLarge`, and the response-ownership invariant rerun with
  headers under leak detection. **Opt-in GET redirects (ADR 0045)**:
  `get_redirecting(url, headers, opts, max_hops)` follows up to `max_hops`
  **same-origin** HTTP(S) redirects (resolving relative `Location`) under one
  whole-chain timeout budget, returning the final response's `Exchange`;
  `get`/`get_with_headers` are unchanged (a 3xx is returned as-is). The policy
  (hop count, same-origin, budget) is in Cave; URL resolution
  (`url_resolve`/`url_origin`) and a monotonic `now_ms` clock are narrow
  `std/http` primitives (libcurl's URL API). A cross-origin, missing, or
  unresolvable `Location`, or the hop limit, stops the chain and returns the 3xx;
  exhausting the budget is `Timeout`. Verified through the Quarry test: a relative
  redirect followed to the final 200 (result is the final response, no
  `Location`), a loop stopping at the hop limit, a cross-origin redirect blocked
  with **no request to the destination**, a chain exhausting the budget →
  `Timeout`, and plain `get` not following. **Scheme boundary (transport-enforced)**:
  the shared `std/http` transport rejects any non-HTTP(S)/unparseable URL with
  `BadRequest` **before any I/O**, so *every* entry point (`get`, `post`,
  `get_with_headers`, `post_with_headers`, `get_redirecting`) has the same
  allowlist (all four plain/header paths verified). An invalid starting URL
  (`BadRequest`, nothing sent) is distinct from a declined redirect (returns the
  3xx); a scheme change on a `Location` (incl. an HTTPS→HTTP downgrade) is a
  different origin and is declined, with the downgrade target receiving no request.
  **Opt-in POST redirects (ADR 0046)**: `post_redirecting(url, headers, body, opts,
  max_hops)` follows per status — `301`/`302` returned (not followed), `303`
  followed with GET dropping the body and body-related headers, `307`/`308`
  followed with POST replaying the exact body bytes — reusing GET's same-origin
  check, hop limit, and whole-chain budget over the shared transport; plain `post`
  is unchanged. Following `307`/`308` resends the body (documented). The `303` GET
  drops the body-related request headers — `Content-Type`, `Content-Length`,
  `Transfer-Encoding`, `Expect` (case-insensitive) — and keeps all others.
  Verified at the receiving server: `303` arrives as a bodyless GET that dropped
  those four headers (mixed-case) while keeping an unrelated one, `307`/`308`
  preserve a binary body byte for byte, a cross-origin `307` is blocked with no
  destination request, and `301`/`302` are returned without a follow-up. Non-GET/
  POST method redirects deferred.
  **AI-workflow evaluation** (`docs/ai/evaluations.md`): a fresh coding agent, from
  a clean checkout and the shipped docs, built and verified a Quarry app using
  Fetch for a binary POST and a typed timeout — zero compiler errors. It exposed
  one real gap: the Fetch README documented `Options.timeout_ms` but showed no
  example constructing a non-default `Options`, so the one-line timeout pattern had
  to be inferred from the language reference. Fixed by adding a compile-checked
  "Setting a timeout" example to the Fetch README.
  **Repair evaluation** (`docs/ai/evaluations.md`, second run): a fresh agent
  repaired a deliberately broken app (wrong dependency alias + a use-after-move)
  from CLI diagnostics alone, reading no compiler/package source, and reverified
  the exact binary bytes and the typed timeout. First reproducible diagnostic gap
  fixed: `E0500` (use-after-move) now points a secondary label at the move site
  and is emitted once per mistake (previously no move span and reported twice,
  because `SeqPush` lowers to a `MayInvalidate` plus the push). At a control-flow
  join the checker tracks the set of move sites reaching a use (a small finite
  lattice, bounded then saturating to "several paths"): one attributable site
  gets a confident `` `x` moved here `` label; several possible sites are each
  labelled with conditional wording (`` `x` may have been moved here ``); too many
  collapse to a note with no span. The site set rides along in the init/move
  dataflow but never changes which programs are accepted or which
  `must_init`/`maybe_moved` values are computed — move checking is unchanged — and
  the sets are sorted, so repeated builds are byte-identical.
  **`E0500`/`E0505` overlap** (diagnostic-only): conditionally moving an owning
  value then using it after the join reports both an invalid use (`E0500`) and
  inconsistent cleanup at scope exit (`E0505`). They are distinct problems — the
  same move with no later use yields `E0505` alone — so both are kept, and the
  messages now name their different concerns: `E0500` is the use, `E0505` leads
  with "cannot schedule cleanup … its destructor cannot run exactly once" plus a
  note that it is separate from any use. No suppression; acceptance/rejection of
  both the overlap and standalone programs is unchanged.
  **Capability boundary**: a capability a package needs that
  `std` lacks is added to `std` behind a narrow interface, not implemented in
  another language in the package. Deferred: async, streaming, POST redirects,
  cookies, connection reuse, a tunable size limit.
- **Mail-log analyzer — first production pilot (ADR 0047)**: `packages/maillog`,
  a **read-only, offline** Postfix delivery-event counter, pure Cave over `std`'s
  `fs`/`args` built with Quarry. `maillog <logfile> [chunk_size]` reads the file
  in chunks (reassembling lines across read boundaries; a final newline-less line
  is still counted) and prints `sent`, `deferred`, `bounced`, `malformed`,
  `oversized` — all **events, not messages** (a delivery can defer more than once).
  The delivery status is recognized **only as the record's own field** — anchored
  on `, status=` and the ` (` that begins the reason — so a `status=` in an
  unrelated message or a free-text reason is not miscounted. A `, status=` with no
  readable value is `malformed`; an untracked status (`expired`), no `, status=`,
  and empty lines are ignored. The carry buffer is **bounded at 64 KiB**
  (`max_line()`): a longer line is reported once as `oversized`, skipped to the
  next newline, and counting resumes — so no single line grows memory without
  bound. Verified by an independent reference parser over synthetic fixtures
  (unrelated lines, a blank line, a double-deferral, a bounce, `expired`, a
  truncated `status=`, a newline-less final line, a `status=` in an unrelated
  banner and in free-text reasons, oversized lines) at chunk sizes
  1/2/3/7/64/1000000 — all agree. On the 2 GB `test/mail.log` the totals
  (`sent=1577501, deferred=8737, bounced=1131, malformed=0, oversized=0`) match
  independent `grep -c` exactly and are **unchanged** by the stricter parsing
  (every real field has the full shape; longest line 627 bytes), at a **constant
  ~11 MiB peak RSS** (~36 s); a 200 MB single-line file is `oversized=1` at the
  same ~11 MiB, verifying the bound directly. Read-only and offline: never writes,
  no network, does not touch delivery or queue state. **Cross-checked beside the
  production bucketer** (`blanketcat-mail-parser`'s `bcmp-parse -s`) on the same
  2 GB log: maillog is faster and lighter (35.9 s / 12.5 MiB vs 60.8 s / 107 MiB),
  and the counts agree **to the line on the common `postfix/smtp` scope**; maillog
  reports +11,184 `sent`/+1 `deferred` because it counts the status field on every
  transport (`postfix/discard`, `postfix/error`) while the bucketer scopes to smtp.
  A reference bracket (`wc -l` 0.28 s, `grep` 0.95 s, `cat` 3.0 s) shows the 36 s is
  the per-byte bounds-checked classification walk, not the newline scan or I/O —
  so **runtime is not the workflow's limiting factor and scanner tuning is deferred**
  (ADR 0047 Verification). An opt-in **`--transport <name>` filter** (default: all
  transports) counts only records whose Postfix program field names that transport,
  read from the first `postfix/` in the prefix (so a transport name in a free-text
  reason does not match); it selects transport events and does not change the status
  rules. On the saved 2 GB log `--transport smtp` reproduces the incumbent's totals
  to the event (`1,566,317 / 8,736 / 1,131`) — a fixture-specific match, since the
  bucketer additionally requires a correlated `to=`+`dsn=` record.
- **SQLite binding + dashboard storage connector (ADR 0048)**: a narrow built-in
  `sqlite` module (`std/sqlite.cave` + header-checked `std/sqlite_shim.c` over
  libsqlite3) — open/close, `exec`, parameterized `prepare`/`bind`/`step`/
  `column_int`/`finalize`, and transactions. Second external-library module after
  `http`: the driver links `-lsqlite3` and appends the shim exactly when `sqlite`
  is used (a plain program links neither). Handles cross the FFI as opaque i64
  tokens wrapped Cave-side in `Db`/`Stmt`; no struct crosses the boundary; close
  is explicit (no drop hook). Over it, `packages/dashboard` (native Cave, Quarry)
  persists Maillog's aggregate counts into a `counts(log PRIMARY KEY, ...)` table
  with `CHECK(>=0)`: atomic `store_counts`, multi-write `store_pair`,
  `load_counts`, each closing the database on every path. Verified end to end
  (Maillog -> SQLite -> read back), persistent across separate process runs, with
  transaction rollback of a rejected write (single and batch) and cleanup leaving
  the database usable (`PRAGMA integrity_check` ok). Deferred: an owning handle
  that closes on drop, concurrency, and the HTTP readback endpoint (needs a
  listening-socket capability).
  - **Caller-buffer TEXT/BLOB reads** (A3 follow-up): `column_text_len` /
    `column_bytes_len(&Stmt, col) -> Result<Option<i32>, SqlError>` report the exact
    payload size; `column_text_into` / `column_bytes_into(&Stmt, col, &mut bytes) ->
    Result<Option<i32>, SqlError>` copy it into a caller-owned `bytes` that must
    satisfy `len(out) >= n` (else `Sql(18)` TOOBIG). NULL is `Ok(None)`, empty is
    `Ok(Some(0))`. On every error and on NULL the destination is unchanged (size is
    validated before any write); on success exactly the first `n` bytes are
    written. TEXT is raw bytes (no UTF-8 check; embedded NUL kept). The `*_into`
    readers use dedicated shim symbols `cave_sqlite_column_{text,bytes}_into`
    (one call, no probe mode): the shim compares the payload size with the
    destination's full `size_t` logical length and returns `-SQLITE_TOOBIG`
    before any write, so a destination longer than `i32::MAX` bytes is accepted
    (review fix: the earlier Cave-side `len(out)` check trapped for such
    buffers because `len` yields `i32`). The owned-read shim symbols and their
    probe/copy protocol are unchanged except that the copy accepts
    `out_len >= n`. Tests in `crates/cave-cli/tests/e2e.rs`:
    `sqlite_column_into_reads_checked_payloads_into_caller_buffers` (column
    count 7; `column_type` before the first row, for indices -1..=7 —
    TEXT/BLOB/empty TEXT/empty BLOB/NULL/INTEGER/REAL plus both out-of-range
    ends — after the non-coercing reads, after DONE and after reset;
    multibyte+NUL TEXT, 0/255/high BLOB, empty, NULL, bad/negative index, wrong
    class incl. REAL, before-row/after-DONE/after-reset, undersized and
    zero-length destination with sentinels intact, copy kept across
    step/finalize/close, `column_int`); `sqlite_column_into_sanitizer_clean`
    (the same fixture's emitted C + shim built with `-fsanitize=address,undefined`,
    `detect_leaks=1`, `halt_on_error=1`; identical output, exit 0; skips with a
    message only if the sanitizer runtime cannot link); and
    `sqlite_column_into_huge_destination_is_accepted` (`#[ignore]`: grows a
    2 GiB + 1 byte destination and copies TEXT/BLOB into it; run explicitly with
    `--ignored`).
    Verified 2026-12-01 (Linux x86-64, system libsqlite3):
    `cargo test -p cave-cli --test e2e sqlite_column_into -- --include-ignored`
    — 3/3 pass, none skipped (sanitizer run executed; huge-destination run
    3.7 s); `cargo fmt --all -- --check` clean; `cargo clippy --workspace
    --all-targets -- -D warnings` clean; `cargo test --workspace` all pass
    (e2e: 406 passed, 1 ignored — the huge-destination test above).
  - **Owned TEXT/BLOB column reads** (A3 slice, under ADR 0048 + borrowed-buffer
    ABI ADR 0025): `column_count(&Stmt) -> i32`, `column_type(&Stmt, col) ->
    Result<ColumnType, SqlError>` (`Integer`/`Real`/`Text`/`Blob`/`Null`),
    `column_text -> Result<Option<str>, SqlError>`, `column_bytes ->
    Result<Option<bytes>, SqlError>` over new shim symbols
    `cave_sqlite_column_{count,type,text,bytes}`. SQL NULL is `None`; empty
    TEXT/BLOB are `Some` of length 0; values are copied (size probe, Cave-owned
    zero-filled buffer of exactly that size, one `memcpy` of the validated
    length; zero-byte copies skipped; no SQLite or Cave pointer retained), and
    TEXT is UTF-8-validated before `to_str`. Errors, checked before any
    per-column SQLite accessor: `Sql(7)` lost row / allocation failure,
    `Sql(25)` bad index (negative or `>= column_count`), `Sql(21)` no current
    row (before first step, after DONE, after reset), `Sql(20)` wrong storage
    class (no coercion) or invalid UTF-8. **Allocation failure**: the
    `Stmt` token now points to a shim-owned record (`sqlite3_stmt *` +
    `row_lost`, allocated at `prepare`, freed at `finalize`) so a failed
    materialization marks the row lost without allocating; reads and `step`
    then return `7` until `reset`. The legacy `column_int` (no error channel,
    `i64` signature preserved) is a deterministic runtime error on a lost row —
    `cave: runtime error: ...` on stderr, exit 134, like Cave's bounds/division
    traps — so it can never return the 0/neighbor values SQLite still yields
    for a discarded row (review finding; reproduced before the fix). An empty BLOB is recognized from the value's
    state (still BLOB, 0 bytes), not from the possibly stale connection error.
    Verified (SQLite 3.53.4, Linux x86-64): `cargo test -p cave-cli --test
    sqlite_columns` — 6/6 pass, none skipped: native round trips (bound TEXT,
    UTF-8 with embedded NUL, BLOB with 0x00/0xff, empty TEXT/BLOB, NULL, all
    five classes, `column_int`), negative/out-of-range indexes, before first
    row / after DONE / after reset, wrong classes, invalid UTF-8, copies kept
    across step/reset/finalize/close; an isolated fault-injection process
    (`sqlite3_hard_heap_limit64`, probed separately; skips only itself when not
    enforced) forcing a UTF-16→UTF-8 TEXT conversion failure and a deferred
    (bound) 1 MB zeroblob expansion failure — fresh `Sql(7)`, a valid empty BLOB
    read under the stale NOMEM, another statement stepped in between, the
    failed column never read as NULL, recovery by `reset`; both programs clean
    under ASan+UBSan with leak detection; a plain program emits no SQLite C and
    has no `libsqlite3` NEEDED entry. A mutation (not recording the lost row)
    makes the fault test fail with the column read back as `Ok(None)`/`Null`,
    confirming the hazard on this SQLite. `column_int_rejects_a_lost_row`
    loses the BLOB of `SELECT ?, 7`, steps another statement, then reads column
    0 and column 1 via `column_int` in separate processes: both exit 134 with no
    value printed; with the guard disabled (mutation) it prints `0` and the test
    fails. Also clean: `cargo fmt --all --
    --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and
    `cargo test --workspace` (e2e 393/393, including the dashboard persistence
    and rollback regressions; all other suites pass). Limits: `column_type` is undefined
    after a coercing `column_int` on a non-INTEGER value; `column_int` still
    has no error channel (bad index / no row still yield SQLite's 0, as
    before), and on a lost row it terminates rather than returning an error —
    check `column_type` first when that is possible; a function-produced `zeroblob(N)`
    is expanded during `step` on this SQLite, so the fault test uses a bound
    zeroblob via a test-only C fixture. The formerly recorded empty `bind_text` issue is fixed: an empty
    buffer binds empty TEXT instead of SQL NULL.
- **`net` TCP primitives + Granite webserver (ADR 0049)**: a built-in `net`
  module (`std/net.cave` + header-checked `std/net_shim.c`) — `listen_loopback`,
  `local_port`, `accept`, `recv`, `send` (with an `(off, n)` window for partial
  writes), `close`, `ignore_sigpipe`. Unlike `http`/`sqlite`, `net` links **no**
  external library (plain libc sockets). `packages/granite` is the webserver
  Quarry, native Cave over `net`: `read_request` accumulates across `recv`s until
  the CRLF CRLF, bounds the header at 8 KiB (`431`), and reports `400`/`200`;
  `respond` writes a complete HTTP/1.1 response with a partial-write loop. The
  dashboard's `serve` verb consumes Granite to expose `GET /counts` returning the
  five stored counts as JSON (`404` if no row). Verified over real loopback TCP
  through Quarry: byte-exact `200`, a request split across two writes, missing
  row `404`, malformed `400`, oversized header `431`. **Bounded I/O**: `net` adds
  `monotonic_millis` + `set_recv_timeout`/`set_send_timeout`, and Granite enforces
  **one absolute deadline for the whole header read** (each `recv` bounded by the
  remaining budget, so a trickle can't reset it) → `408` on timeout, plus a
  send-timeout bound; `serve` takes an optional timeout arg (default 5000 ms).
  **Response writes have the same whole-response deadline** (budget recomputed
  before each `send`, not just a per-send timeout), with `net::set_sndbuf` capping
  the send buffer so a slow reader makes the write block and hit the deadline.
  Verified: a stalled/trickling client is cut off `408` in bounded time; a client
  reading a 1 MiB `/bulk` response slowly is cut off by the write deadline while
  the next `/counts` client is served; and a disconnecting client leaves the
  server running. **Single-worker loopback baseline** (`GET /counts`, new
  connection per request): throughput saturates near **~5,600 req/s** with median
  latency tracking `clients / throughput` (1 client ~0.23 ms, 8 clients ~1.40 ms,
  16 ~2.84 ms) — a serial-worker curve for concurrency to improve.
- **Granite bounded concurrency — prefork workers (ADR 0050)**: `proc` gains
  `fork`, `set_pdeathsig_term`, `self_pid`/`parent_pid`, `wait_any`, `exit_now`,
  `sleep_ms`. Granite's `prefork(n, arm_delay)` returns a role — worker (run the
  accept loop on the shared socket) or supervisor (`supervise`, which reaps);
  `workers=1` is the single-process baseline. Workers die with the server
  (PR_SET_PDEATHSIG, even on SIGKILL); the fork/arm race is closed by a
  `parent_pid()` re-check so a worker orphaned before arming exits itself; the
  supervisor reaps a worker that dies mid-run. The dashboard `serve` takes an
  optional `workers` arg (each worker its own per-request SQLite connection) and a
  test-only `fork_delay_ms`. Verified on loopback: spare worker serves `/counts`
  in ≈0.8 ms during a stall; killing the supervisor in a widened pre-arm window
  leaves no orphans; killing one worker is reaped with 3 still serving; a 4-worker
  server reaps all 4 on shutdown. Benchmark with a headroom (multi-process) load
  generator: 2 workers ≈ double (~5.6k → ~11.2k req/s at 8 clients, p95 1.57 →
  0.80 ms), 4 workers ~14k (~2.5×), then throughput plateaus ~14k and 8-client p95
  grows (2.1–2.7 ms) — the per-request SQLite open/teardown is the next
  bottleneck, not worker count. Memory ~linear (supervisor + ~2.7 MiB/worker).
  Deferred: worker respawn, persistent per-worker SQLite handles, SO_REUSEPORT,
  keep-alive, TLS, request bodies, non-loopback binding.
- **SQLite connection reuse — "show me why" (ADR 0051)**: a differential benchmark
  isolating the per-request SQLite open cost via three byte-identical `/counts`
  routes (fixed / open-per-request / reuse-per-worker; routes share statement
  prep). Single-client decomposition: Granite path ~101 µs, +~26 µs statement
  work, **+~123 µs open/close** — the open dominates. Reuse (one connection per
  worker, opened after fork) lifts 1-worker/8-client throughput ~5.5k → ~13.1k
  req/s (~2.4×), meeting the fixed ceiling (~13.7k) — SQLite no longer the
  bottleneck. **Landed as the default serving route**; a reused connection sees
  another process's commit and closes cleanly (e2e-tested). The remaining ~14k
  plateau is the connection/accept path (keep-alive is the next lever). `perf` is
  unavailable here, so profile-shaped questions await a profiler + Cave
  source-mapping.
- **Granite bounded HTTP/1.1 keep-alive (ADR 0052)**: opt-in, bounded keep-alive
  for bodyless GETs. `read_request` works on a persistent `carry` (retaining a
  pipelined next request), applies an idle timeout between requests, and reports
  keepability (`200` keepable / `205` serve-then-close for a framed body, HTTP/1.0,
  or `Connection: close`); `respond` emits keep-alive vs close; `accept_conn` sets
  **TCP_NODELAY** (`net::set_nodelay`) — without it keep-alive hit the ~40 ms
  Nagle stall. `serve`'s `max_reqs` (default 1) and `idle_ms` (default 5000) bound
  it. Verified: two requests per socket (incl. one write), idle expiry + recovery,
  framed-body close, and `max_reqs=1` preserving prior behavior. Persistent vs new
  connection (8 clients): **1.6–6.3× throughput, ~10–50× lower p95** (fixed 15k →
  96k, counts 15k → 64k at 4 workers) — the ~14k ceiling was the connection path;
  with it removed, the counts-vs-fixed gap is again the ~26 µs SQLite statement
  work (next lever: a cached prepared statement). Deferred: cached statement,
  request bodies, SO_REUSEPORT, TLS, non-loopback.
- **Keep-alive framing boundary + per-worker cached statement (ADR 0053)**: two
  hardening steps before request bodies. (1) `read_request` classifies body framing
  from header *counts* (new `header_count`): conflicting `Content-Length` or
  `Transfer-Encoding`+`Content-Length` is **ambiguous** → `400` and the connection
  closed WITHOUT serving, so a pipelined smuggled request in `carry` is never
  parsed; a single unambiguous framed body is still `205` (serve-then-close).
  Case-insensitive names and comma-list `Connection: …, close` get adversarial
  coverage. Bodyless-GET scope. (2) `prepare_counts` compiles the `/counts` SELECT
  once per worker; `load_counts_stmt` binds/steps/reads and **always resets** (hit,
  miss, or error), so the next request sees the latest commit — another process's
  included. `serve` **mode 3 (reuse + cached statement) is the new default** (modes
  0/1/2 remain for benchmarking). Verified on loopback: the framing boundary
  (mixed-case/comma close served-then-closed; conflicting CL and TE+CL each one
  `400`, closed, smuggled second never served) and cached correctness (reset
  between reads → second read sees another process's commit; clean finalize/close).
  Benchmark (8 persistent clients, `/counts`): cached is a **repeatable +12–15%**
  throughput with lower p95 at 1/2/4 workers (19.2k→22.0k, 37.2k→42.6k,
  71.5k→79.8k), ~⅓ of the gap to the no-SQLite ceiling — landed. Deferred: request
  bodies (POST)/chunked, SO_REUSEPORT, TLS, non-loopback.
- **Granite bounded fixed-length POST bodies (ADR 0054)**: `read_request_body` reads
  a single `Content-Length` body for body-capable consumers, sharing the header
  machinery with `read_request` (recv loop → `fill_header`, request-line →
  `parse_request_line`; `read_request` unchanged). It parses the one `Content-Length`
  (`single_content_length`; invalid → `400`), **checks `max_body` before reading or
  allocating** (oversized → `413`, nothing read), reads under **one absolute
  deadline** (`read_body_exact`), consumes **exactly** the declared bytes, and
  **preserves** any pipelined next-request bytes in `carry`. Codes: `206`/`207` body
  read (keepable / close), `200`/`205` bodyless, `413`, `431`/`408`/`400`, `0` (idle,
  peer close, or truncated → close, no handler). Ambiguous framing stays `400`; a
  lone chunked `Transfer-Encoding` is `400` here (chunked decoding deferred). First
  consumer: `packages/echo` (granite-only, echoes the body). Verified on loopback: a
  binary body split across reads, a body + next request in one write, oversized →
  413 + close, invalid/conflicting/chunked → 400 (smuggled second never served), a
  truncated body (EOF) → no response + close, a stalled sender → `408` at the body
  deadline (handler never runs) + close, and next-client recovery. Deferred: chunked
  decoding, richer routing, SO_REUSEPORT, TLS, non-loopback.
- **`term` primitives and the TUI Quarry (ADR 0055)**: a built-in `term` module
  (narrow terminal syscalls, wired like `net`, no `-l`): `raw_enable`/`raw_restore`
  (`cfmakeraw`, prior termios saved in a static), `size` (`TIOCGWINSZ`, packed
  `rows*65536+cols`), `read_key(timeout_ms)` (`poll`+`read`), `write_out(&bytes)`.
  All escape sequences and layout stay in Cave. `packages/tui` is the Cave-native TUI
  library (`enter`/`leave` with raw mode + alternate screen + cursor hide/show,
  `rows`/`cols`, frame builders, atomic `render`, `poll_key`); `packages/tui/app`
  (`counts-tui <port>`) is its first consumer — fetches the dashboard's `/counts`
  (now via the Fetch Quarry, ADR 0056), renders the five counters + a live size
  footer, and loops r(efresh)/q(uit)/resize, keeping the **last good counts** on a
  failed refresh (FAILED status). Verified on a real pseudo-terminal (Python PTY
  harness, gated cc+sqlite+python3): counters render, a resize re-renders
  (80x24→100x30), `r` refreshes, `q` exits 0 leaving the alternate screen + showing
  the cursor with the slave termios restored, and a mid-session server kill shows
  FAILED while the counts persist. Deferred: richer widgets/input, SIGWINCH resize,
  color, a general HTTP client.
- **TUI viewer on Fetch, bounded refresh + Ctrl-C (ADR 0056)**: the counts viewer's
  `/counts` fetch moved from the ADR-0055 inline `net` client to the **Fetch Quarry**
  — `fetch::get` with `Options.timeout_ms` (default 2000, 3rd CLI arg), checking
  `status==200` and parsing the body's five digit runs; an `Err` (transport/timeout)
  or non-200 keeps the last good counts (FAILED). The app now links libcurl (via
  `fetch`); the `tui` library does not. The inline client and the stop-gap
  `net::connect_loopback` (ADR 0055, no other user) are **removed** — `net` is
  server-only again. The key loop treats byte `3` (**Ctrl-C**) like `q`: raw mode
  clears `ISIG`, so Ctrl-C is a byte not a signal, and `tui::leave` restores the
  terminal. Verified on a pseudo-terminal (gated cc+sqlite+libcurl+python3): the
  render/resize/refresh/restore path still passes with the Fetch fetch (libcurl →
  Granite); a stub that answers once then accepts-and-hangs makes refresh hit the
  per-fetch timeout under budget while the counts persist (FAILED) and the viewer
  still quits; Ctrl-C quits like `q` (leaves alt screen, shows cursor, restores
  termios, exits 0). Deferred: a general Cave HTTP client, SIGWINCH resize, color.
- **Reusable table + keyboard navigation; parse by field name (ADR 0057)**: the
  `tui` Quarry's first reusable widget — `Table { count, selected, top }` holding
  only navigation STATE (`table_new`/`table_set_count`, `table_up`/`table_down`
  clamping at ends, `table_scroll(viewport)` keeping the selection visible,
  `table_render(out, t, rows, start_row, viewport)` drawing the visible window with
  the selected row marked `> `). Row content is passed per frame, so selection is
  separate from rendering and survives refreshes. `read_event(timeout_ms)` returns a
  byte or `key_up`/`key_down`/`key_left`/`key_right`, reassembling `ESC [ A/B/C/D`
  with a 250 ms continuation wait so a **split-across-reads** arrow still decodes.
  The viewer holds one `Table` over the five counters, maps Up/Down, computes the
  viewport from terminal height, scrolls, and renders; and `parse_body` now reads
  each counter **by field name** (reorder can't swap labels; malformed/incomplete →
  parse fails, last good counts kept), with a `parse` diagnostic verb. Verified on a
  pseudo-terminal: split-arrow moves selection, Up/Down clamp at first/last, shrink
  to 8 rows scrolls to keep the selected last row visible (top rows scroll off),
  refresh preserves the selection; a 200 non-counts body keeps the previous counts
  (FAILED); and the `parse` verb returns fixed-order values for natural AND reversed
  JSON and rejects malformed bodies. Deferred: full-row highlight/color, more
  widgets, Left/Right/Home/End/PageUp-Down, multi-column tables, mouse.
- **Quartz — a Cave-native JSON reader (ADR 0058)**: a small JSON **reader** Quarry
  (`packages/quartz`), the viewer its first consumer, replacing the viewer's text
  scan (which could mistake a nested/string counter name for a top-level field, miss
  trailing garbage, or let duplicates/overflow through). `parse(&bytes) ->
  Result<Doc, ParseError>` consumes the whole document with a recursive-descent
  parser (top-level must be an object; strings with `\` escapes, full-grammar
  numbers, objects/arrays/`true`/`false`/`null` validated; nested keys not confused
  with top-level; duplicate top-level key → `Duplicate`, over-long top-level integer
  → `Overflow`, non-whitespace after the value → `Trailing`). `ParseError` is a
  copyable typed enum carrying the **byte offset** (`NotObject`/`Syntax`/`Overflow`/
  `Duplicate`/`Trailing`; `error_kind`/`error_offset`). `get_u63(doc, name) -> i64`
  reads a top-level member as a nonnegative integer or `-1`. `Doc` holds member
  keys/values as parallel sequences (first package to put sequences in a struct).
  The viewer's `parse_body` uses Quartz and keeps its last good counts on any error
  or missing/non-integer counter; the `parse` verb prints values or the typed error.
  Verified (parse verb + PTY): reordered OK, nested-only counter not top-level
  (exit 1), duplicate/overflow/trailing/non-object/syntax each their typed error, and
  a nested-counters refresh keeps the table's previous values (FAILED). Ordinary
  Cave, no new `std` primitive. Deferred: serialization, general value tree / string-
  array-nested access, floats, `\uXXXX`, schema, streaming.
- **Quartz: bounded depth + escaped-key policy (ADR 0059)**: hardening before reuse.
  (1) `max_depth()` = **64** (top-level object = depth 1); a `depth` threaded through
  `skip_value`/`skip_object`/`skip_array` returns **`TooDeep`** (byte offset) before
  recursing past the limit, so a small deeply-nested input can't exhaust the stack —
  a document exactly at the limit parses, one deeper fails cleanly. (2) Top-level
  member names must be literal: a key whose raw bytes contain a `\` escape is rejected
  with **`EscapedKey`** (so `"sent"` and `"sent"` can't silently coexist and
  bypass duplicate detection); nested-key/string-value escapes are still skipped.
  `ParseError` gains `TooDeep`(6)/`EscapedKey`(7). Verified (parse verb + PTY):
  at-limit parses, one-deeper → TooDeep, top-level escaped key → EscapedKey,
  literal+escaped → EscapedKey; and a too-deep refresh keeps the viewer's previous
  counts (no stack crash, FAILED). Deferred: decoding escapes in keys/values.
- **TLS for Granite (ADR 0060)**: server-side TLS over OpenSSL behind a narrow `tls`
  std module, serving the dashboard's `/counts` on loopback; HTTP stays in Granite.
  `tls` (`std/tls.cave`+shim): `server_ctx`/`accept_tls`/`close_tls`/`free_ctx`,
  opaque i64 tokens, `-lssl -lcrypto` only when referenced, no HTTP. Granite gains
  `Conn { fd, tls }` (0 = plaintext); its I/O (`read_request`/`read_request_body`/
  `respond` + the header/body/write loops) takes `&Conn` and dispatches the record
  layer — plaintext `net::recv`/`send`, TLS the C symbols `cave_tls_recv`/
  `cave_tls_send` that Granite declares `extern "C"` but does NOT import. The driver
  resolves them to the real `tls` shim (TLS used) or a no-op fallback shim
  (`uses_net && !requires_tls`), so one TU never holds both and **plaintext Granite
  links no TLS library**. Socket timeouts act on the shared `fd`, bounding a TLS read
  and the handshake like a plain read. Dashboard `serve` takes optional cert/key:
  each worker builds a TLS context after fork and runs the cached accept loop over
  TLS (handshake bounded by the socket timeout; `close_tls` before `close`; a stalled
  handshake frees the worker). Verified on loopback: Fetch reads the exact `/counts`
  body with the cert trusted (200 + byte-exact) and rejects the self-signed cert
  under the default store (Transport error); a stalled-handshake client holds one
  worker while a spare serves; the echo app (plaintext Granite) links neither libssl
  nor libcrypto. Deferred: non-loopback binding, mTLS, SNI/multi-cert, TLS for the
  other serve modes, SMTP/IMAP.
- **TLS handshake and I/O under one absolute deadline (ADR 0061)**: ADR 0060 bounded
  TLS with the socket receive timeout — a per-read timeout a trickling client resets
  every byte, so the handshake/reads had no whole-phase deadline. Now TLS connections
  are driven **non-blocking** with a poll loop against one absolute deadline (in the
  `tls` shim): `accept_tls(ctx, fd, timeout_ms)` loops `SSL_accept` polling the time
  remaining to `now+timeout_ms`; `cave_tls_recv`/`cave_tls_send` gain a `timeout_ms`
  and do the same for `SSL_read`/`SSL_write`. Granite passes its remaining per-phase
  budget into `c_recv`/`c_send`, so a TLS read/write honors the same HTTP phase
  deadline as plaintext; the dashboard uses the serve timeout as the handshake budget.
  Readiness/deadline in `std`, HTTP policy in Granite. Verified on loopback: a single
  worker whose handshake is trickled (4096-byte record header + a byte/100ms) closes
  it at its ~500ms budget (measured) then serves a trusted Fetch; a stalled TLS header
  read is cut off within budget (408/close) and a slow reader of 1 MiB `/bulk` gets a
  bounded prefix before the write deadline. Plaintext behavior unchanged. Deferred:
  public binding now unblocked; mTLS, SNI/multi-cert, TLS for non-cached modes,
  SMTP/IMAP.
- **Cave-native SMTP client, implicit TLS (ADR 0062)**: an SMTP client Quarry
  delivering one message over implicit TLS; transport in `std`, SMTP in Cave. `std`:
  `net::connect_loopback` (re-added), `tls::client_ctx(ca_path)` (client ctx with peer
  verification; empty CA = system store), `tls::connect_tls(ctx, fd, hostname,
  timeout_ms)` (handshake verifying cert chain AND hostname (+SNI) under one absolute
  deadline; `-3` hostname / `-2` cert / `-4` handshake). `packages/smtp`: `Session` +
  `connect`/`greet`/`ehlo`/`mail_from`/`rcpt_to`/`send_data`/`quit`, replies parsed
  line-by-line (multiline consumed), DATA framing in Cave (CRLF normalize, dot-stuff,
  `.CRLF`), typed `SmtpError`; first consumer `smtp-send`. Verified against an
  isolated local implicit-TLS server capturing the message: one delivery (EHLO
  multiline/MAIL/RCPT/DATA/QUIT) delivers the **exact message after framing removal**
  (un-dot-stuffed, CRLF + `.`-line byte-exact); untrusted cert → CertUntrusted;
  hostname mismatch → HostMismatch; stalled reply → Timeout (no hang). Deferred:
  AUTH, retries/queueing, multi-recipient, DNS/non-loopback, BDAT.
- **Required STARTTLS for the SMTP client (ADR 0063)**: a second TLS mode — connect
  plaintext, upgrade in-band, refuse unless the upgrade succeeds and the peer verifies.
  `Session` now `{ fd, tls, timeout, carry }` (tls==0 = plaintext) and reads/writes
  dispatch on it (plaintext over `net`, else the TLS record layer — the Granite `Conn`
  seam, flipping mid-session). `connect_plaintext` opens plaintext; `ehlo` returns the
  advertised caps and the consumer **requires** STARTTLS via `has_cap` (else
  `NoStarttls`); `starttls(s, ca, host, timeout)` sends STARTTLS (require 220; refusal →
  Protocol), discards buffered plaintext (RFC 3207), then handshakes with cert+hostname
  verification under one absolute deadline (distinct `connect_tls` code `-5` →
  `Timeout`), then re-EHLOs over TLS. Upgrade policy in Cave, transport in `std`;
  `smtp-send` gained a `<mode>` arg. Verified against a mode-driven STARTTLS server
  logging every command: upgrade+deliver exact; not-offered → NoStarttls; refused →
  Protocol; stalled handshake → Timeout (bounded); bad CA → CertUntrusted; wrong host →
  HostMismatch; and in **every failure the server receives no MAIL FROM/RCPT TO/data**.
  Deferred: opportunistic STARTTLS, AUTH, retries/queueing, multi-recipient.
- **Library-enforced TLS boundary for the SMTP envelope (ADR 0064)**: the
  TLS-before-envelope guarantee now lives in the `smtp` library, not just the CLI flow.
  `mail_from`/`rcpt_to`/`send_data` check `encrypted(s)` (`s.tls != 0`) first and return
  the new `SmtpError::NotEncrypted` **without touching the socket** on a plaintext
  session, so a caller that forgets to upgrade (or ignores a failed `starttls`) cannot
  leak the envelope/body in the clear. `err_code(NotEncrypted) == 9`. Verified by
  `tls_smtp_library_refuses_envelope_without_tls` (a `noupgrade` app mode drives the
  library directly): exit 9, and the STARTTLS-capable server sees EHLO but no MAIL
  FROM/RCPT TO/body.
- **Read-only IMAP client over implicit TLS (ADR 0065)**: a second mail-protocol Quarry
  (`packages/imap`), independent of `smtp`, reusing only `std`'s `net`/`tls` — exercises
  the shared TLS transport with a different (tagged) wire protocol. Read-only and
  preauthenticated: `connect_implicit` requires a `* PREAUTH` greeting (else
  `NotPreauth`; no AUTH this slice), then `capability`, `examine` (read-only mailbox
  open — `EXAMINE`, never `SELECT`), `logout`. Each command gets a per-session tag
  (`A1`, `A2`, …); the reply reader consumes untagged (`*`)/continuation (`+`) lines
  until the line tagged with that command's tag (tag + space match, so `A1` ≠ `A10`),
  then requires `OK`. Bounded replies (line ≤ 64 KiB, response ≤ 256 lines). `Session {
  fd, tls, timeout, carry, tagnum }` over the TLS record layer under one absolute
  deadline; implicit-TLS only (no STARTTLS/plaintext dispatch). `err_code` 1 Connect / 2
  CertUntrusted / 3 HostMismatch / 4 Timeout / 5 Transport / 6 Protocol / 7 ReplyTooLong
  / 8 NotPreauth. Verified vs an isolated preauth server: happy path (CAPABILITY/EXAMINE/
  LOGOUT, each tag-matched, past untagged responses); stalled reply → Timeout (bounded);
  non-PREAUTH greeting → NotPreauth; bad CA → CertUntrusted and wrong host →
  HostMismatch, each before any command. No compiler change (a Quarry). Deferred:
  AUTH/credentials, mailbox writes, FETCH/SEARCH/IDLE/UID, typed CAPABILITY/EXAMINE data.
- **Typed EXAMINE metadata + whole-response deadline (ADR 0066)**: `imap`'s `examine`
  now returns `Result<Mailbox, ImapError>` with typed `EXISTS`/`UIDVALIDITY`/`UIDNEXT`,
  each present-or-absent (`has_*`/value via `mailbox_*`; absent ≠ `0`). The reader scans
  each untagged `* ` line for exactly those fields (`* <n> EXISTS`, `[UIDVALIDITY <n>]`,
  `[UIDNEXT <n>]`), ignoring others, so order/interleaving don't matter; numbers are
  32-bit unsigned and a malformed/unterminated/out-of-range number → new `BadMetadata`
  (code 9). Metadata is returned only after the matching tagged `OK` (a tagged `NO`/
  `BAD` → `Protocol`, no metadata). Deadline fix: `cave_tls_now_ms` (TLS shim clock) made
  non-static + declared in Cave; a command sets **one** absolute deadline (`now +
  timeout`) and `read_line` passes the *remaining* time to each `cave_tls_recv`, so the
  budget shrinks across lines and is never renewed per line (ADR 0065 reset it per
  receive) — applies to the greeting and every response. `imap-check` emits
  `EXISTS=<n|none> UIDVALIDITY=<n|none> UIDNEXT=<n|none>` on stdout; usage exit → 10.
  Verified: all-present; missing → none; reordered+interleaved; tagged NO → Protocol/no
  metadata; malformed/overflow → BadMetadata; trickled 3×300 ms vs 600 ms budget →
  Timeout under one whole-response deadline (a per-line budget would have completed).
  Shim change rebuilds the compiler; no Cave compiler semantics change.
- **Read-only UID FETCH of a bounded header block (ADR 0067)**: `uid_fetch_header(s, uid,
  max_bytes) -> Result<bytes, ImapError>` runs `UID FETCH <uid> BODY.PEEK[HEADER]`
  (read-only, no `\Seen`). A fetched header is an IMAP literal, not line-framed: the
  untagged line ends with `{N}` and exactly `N` octets follow (CRLFs, `.`/`)` lines). The
  reader detects the trailing `{N}` (`literal_size`), rejects a declared length past
  `max_bytes` as `ReplyTooLong` before reading, then `read_exact` reads exactly `N` octets
  (draining carry first, keeping extra octets for the next line); a close before `N` →
  `Transport`, the deadline → `Timeout` (told apart by the clock). The bytes are returned
  only on the matching tagged `OK` (NO/BAD → Protocol, no bytes; OK with no literal →
  empty). One whole-response deadline. `imap-check` gained a `<uid>` arg (0 = metadata
  path, else fetch → stdout). Verified: split literal reassembled exactly; literal +
  completion in one read; oversized → ReplyTooLong; truncated → Transport; tagged NO →
  Protocol/no bytes; trickled literal vs 600 ms budget → Timeout under one deadline.
  Cross-checked against a real Dovecot server (Mail-in-a-Box): its UID FETCH
  BODY.PEEK[HEADER] reply shape (`* 1 FETCH (UID 1 BODY[HEADER] {104}` + octets + `)` +
  tagged OK) is exactly what this reader parses; EXAMINE `UIDVALIDITY 1795802070`
  exercised the 32-bit unsigned range. The real server is `* OK` (not `* PREAUTH`), so the
  preauth+loopback client cannot drive it until LOGIN and non-loopback land.
- **Attribute the fetched literal to the requested UID (ADR 0068)**: the command is now
  `UID FETCH <uid> (UID BODY.PEEK[HEADER])` and the header is returned only from the
  `FETCH` record whose `UID` equals the one requested (tagged `OK` = completed, `UID` =
  ownership). `fetch_uid(line)` reads the `UID <n>` data item; ownership is decided from
  the intro line before the literal, so a matching record's octets go into the result and
  any other record's literal is read into a throwaway (stays byte-aligned). Returned only
  on the matching `OK` and only if a record named the UID; otherwise the new `NoMatch`
  (code 10). Size/truncation/deadline checks unchanged, applied to every literal. Verified:
  an unrelated `FETCH (UID 99)` before the requested `(UID 100)` → decoy skipped, UID 100
  bytes exact; an `OK` that never names UID 100 → `NoMatch`. `imap-check` usage exit → 11.
- **Non-loopback connection support (ADR 0069)**: `net::connect_host(host, port)`
  (`cave_net_connect_host`) resolves a name/numeric address via `getaddrinfo` and connects,
  trying every resolved address until one succeeds (returns fd, `-1` resolution failure,
  `-errno` none connected; no new library). The IMAP `connect_implicit` now connects to the
  given `hostname` (the one name is both connect target and cert name) instead of a
  hardcoded `127.0.0.1`; `connect_loopback` stays for SMTP/Granite. Verified: a fixture on
  `127.0.0.1` driven via `localhost` (resolves to loopback; cert carries a `DNS:localhost`
  SAN) connects and runs; an unresolvable name → `Connect`. Loopback-first is unchanged
  (resolution is opt-in per call; shim rebuilds the compiler, no Cave semantics change).
- **Authenticated read-only IMAP access (ADR 0070)**: adds `LOGIN` for servers that greet
  `* OK`. `connect_auth` shares the TLS `dial` with `connect_implicit` but accepts an `*
  OK`/`* PREAUTH` greeting (else `Protocol`); `login(s, user, pass)` sends `LOGIN` with
  both as IMAP quoted strings (`put_quoted` backslash-escapes `"`/`\`), tagged `OK`
  succeeds, tagged `NO`/`BAD` → new `AuthFailed` (code 12). Credentials go only within the
  verified TLS channel, never logged. `imap-check` gained optional trailing `[user]
  [pass]` (non-empty user → auth path); post-login work (CAPABILITY/EXAMINE/UID FETCH) is
  unchanged and read-only. Verified against an `* OK` fixture (password with `"`/`\`):
  authenticated EXAMINE → metadata, authenticated UID FETCH → exact header, wrong password
  → AuthFailed. **Real-account compat (read-only):** ran the Cave client against
  `box.theultr.com:993` (Dovecot) — DNS resolve, implicit TLS vs the system trust store,
  `* OK`, LOGIN, EXAMINE INBOX → `EXISTS=0 UIDVALIDITY=1795802070 UIDNEXT=2`, exit 0
  (empty mailbox, so no FETCH; nothing appended). Deferred: AUTHENTICATE/SASL,
  LOGINDISABLED, mailbox writes, full-message FETCH.
- **Attribute the FETCH literal from the whole record (ADR 0071)**: IMAP FETCH data items
  may appear in any order, so a record can carry the `BODY[HEADER]` literal first and the
  `UID` after it. The reader is now record-based (`read_record`): it consumes one untagged
  FETCH record in full (a line ending in `{N}` → N octets then continue; a line with no
  trailing literal ends it), accumulates the record's structure (lines minus literal octets)
  and HOLDS the first literal as the header; the UID is read from the whole structure once
  the record is complete, so it matches before or after the literal. The held header is kept
  iff the record's UID matches, still returned only after the matching tagged `OK` (else
  `NoMatch`). Bounds unchanged per record (oversized → ReplyTooLong before reading, close →
  Transport, one deadline). Verified: UID-after-literal matched (exact bytes); unrelated
  trailing UID → NoMatch; all earlier fetch checks unchanged.
- **Password input via stdin for imap-check (ADR 0072)**: a process's arguments are
  world-readable, so passing the LOGIN password as an argument can leak it. `imap-check`
  now reads the password from stdin when `<pass>` is `-` (one line, LF-terminated, CR
  stripped), via `fs::read(0, …)`; the username stays an argument and a literal password
  still works for fixtures. Verified: a password with `"`/`\` piped on stdin authenticates
  and is never in argv (508 tests). **Real-account compat (read-only):** re-ran against
  `box.theultr.com:993` with the password on stdin (argv had only the username and `-`) →
  EXAMINE INBOX `EXISTS=0 UIDVALIDITY=1795802070 UIDNEXT=2`, exit 0 (empty mailbox, so no
  FETCH; nothing appended).
- **A2 — persistent local search index (ADR 0088/0089; A-series)**: `cave search --build-index
  <manifest.json>...` validates explicit exported manifests with the strict reader (resolved
  `api-manifest` v1, package, `source_file`, well-formed fingerprint, function kind/signature/
  `params`/`ret`, struct fields, enum variants, one-based `defined_at` whose file equals
  `source_file`) and prints ONE separately versioned `api-search-index` artifact (`schema_version`
  1, `manifest_schema_version` 1) to stdout — all-or-nothing, canonical snapshot order (operand
  order does not change the bytes), repeated operands kept per occurrence, empty exports kept.
  `cave search --index <index.json> [--symbol n] [--package n]` validates every index record and
  answers with the same schema-v1 response as direct search (shared `sort_search_hits` /
  `render_search_response`), with original operand labels, recorded fingerprints and locations.
  Both forms go through `quarry search --compiler <cave> …` unchanged (generic forwarding). Mode is
  selected by a leading flag; in index modes a recognized option is never a spaced filter value,
  the equals form strips its prefix once, filters are single-use; duplicate/conflicting modes,
  extra operands and non-UTF-8 operands (now a controlled diagnostic for all `search` forms, via
  `args_os`) exit 2 with empty stdout. Direct search parsing, schema, ordering and
  unsupported-manifest reporting are unchanged and pinned. Listed in `cave --help` and
  `capabilities` (`forms`, `index_schema_version`; every entry keeps `invoke`); documented in
  `docs/ai/INTERFACE.md`. Fingerprints are recorded snapshot identifiers only; source comparison
  stays with `cave verify`. **Verified** (e2e): `search_index_is_deterministic_and_matches_direct_search`,
  `search_index_argument_handling`, `search_index_rejects_bad_artifacts`,
  `search_index_is_discoverable`, `quarry_search_forwards_index_modes`. `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` all clean:
  **541 workspace tests pass**, 0 failed. Not changed: the `quarry` usage text still lists only the
  direct search form (out of this slice's paths).
- **A2 — offline manifest fingerprint check / freshness (ADR 0088/0089; A-series)**: `cave verify
  <manifest.json> <source.cave>` closes the one piece `search`/`export` deliberately defer — the
  comparison that needs **both** a manifest and a source. It reads **only** the two positional local
  operands (a leading `-` is a path, not a flag; a path need not be valid UTF-8 — read via
  `args_os`), builds nothing, runs nothing, and makes no network call. On success it prints one
  deterministic JSON object `{schema_version 1, kind:"manifest-verification", recorded_fingerprint,
  computed_fingerprint, matches}` and exits 0 for **both** outcomes; `matches` is exact string
  equality of the manifest's `source_fingerprint` and `fnv1a64:` + the hash of the source's **raw
  bytes**, and repeated runs on identical inputs are byte-identical. The manifest must be a resolved
  `api-manifest` at schema version 1 with a well-formed fingerprint (`fnv1a64:` + 16 lowercase hex);
  it is read by a new **strict** JSON mode (`json::parse_strict`) that rejects duplicate keys
  (compared on the *decoded* key, so `"kind"` and `"kind"` collide), unescaped control chars,
  leading-`+` numbers, malformed `\u`, and nesting past 64 levels, and keeps numbers as exact tokens
  so `schema_version` is validated as an **exact integer** (never an `f64` that would round
  `4294967297`/`1.00000000000000001` into `1`). The lenient reader remains available for test consumers; direct `search` now uses
  the strict reader (see the later A3 search entry). Every bad input (wrong arity, unreadable operand, malformed/ambiguous JSON, excessive
  nesting, wrong `kind`, `resolved:false`, unsupported/non-integer `schema_version`, missing/invalid
  fingerprint) exits 2 with **empty stdout** and a specific stderr diagnostic; caller paths and
  echoed manifest content are escaped (control / line-separator / bidi chars) so one diagnostic
  stays one line. The result is scoped to fingerprint equality — **not** authenticity, dependency
  freshness, or build validity. Listed in `capabilities` (schema 1), in `cave --help`, and in
  `docs/ai/INTERFACE.md`. **Verified**: `verify_matches_then_detects_a_stale_source` (export a real
  fixture → match → edit → mismatch, typed fields + both fingerprints + byte-identical reruns),
  `verify_rejects_bad_inputs_with_specific_diagnostics` (unresolved export, duplicate/Unicode-spelt
  keys, `4294967297` and `1.00000000000000001`, bad fingerprint, malformed JSON, deep nesting in an
  otherwise-valid manifest, arity, unreadable inputs), and `verify_handles_raw_bytes_and_awkward_paths`
  (non-UTF-8 source bytes, hyphen-prefixed and non-UTF-8 path operands, line-breaking chars escaped)
  and Unix `verify_matches_existing_non_utf8_source_path` (matching fingerprint through an existing
  source filename containing invalid UTF-8, passed as a native path)
  — e2e. `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and
  `cargo test --workspace` all clean: **532 workspace tests pass** (including the 3 new `verify`
  e2e tests; the existing export/search/context/capabilities regressions are unchanged and green).
- **A2 — context `--budget` bounds the whole response + pagination (ADR 0091; A-series)**: refines
  ADR 0090 so the context bundle's `--budget` caps the **entire JSON response**, not just the
  declarations. The unbounded `omitted` list is replaced by a fixed-size `omitted_count` + a
  deterministic `page` `{offset, returned, total, next_offset}`; `--skip <next_offset>` pages the
  next contiguous slice (stable order → the whole API walked once); `how_to_request` gives the
  next-page command and the `--inspect <alias>::<name>` path. A budget too small for the minimum
  response (or the next declaration) → clear **usage error** (non-zero exit) stating the minimum
  bytes, so paging never stalls. Unbounded + complete without `--budget`. **Verified**:
  `context_bundle_is_bounded_and_grounded` (e2e) + an acceptance eval (`docs/ai/evaluations.md`).
- **A2 — bounded, task-scoped context bundle (ADR 0090; A-series)**: `quarry analyze --context
  <alias> [--budget <bytes>]` (over `cave analyze --context`) returns, for one **declared**
  dependency, a `context-bundle`: `binding` (alias → resolved root + source_file),
  `source_fingerprint`, `declarations` (public funcs then referenced types, shared renderers with
  export) as a **deterministic prefix** up to `budget_bytes`, `used_bytes`, a `complete` flag, an
  `omitted` list (`{kind,name}`), and `how_to_request` (raise `--budget`, or `--inspect
  <alias>::<name>`). Bigger budget = strict superset; nothing dropped silently; unbounded without
  `--budget`. The binding grounds it in the app's declared dep (not a stray file). Read-only;
  listed in `capabilities`. Also fixed `--inspect alias::Type` to resolve a struct (fields) / enum
  (variants), so an omitted type's recovery path works. **Verified**:
  `context_bundle_is_bounded_and_grounded` (e2e) + an acceptance eval on the dashboard's Fetch
  integration (`docs/ai/evaluations.md`: agent saw the bundle was incomplete, requested omitted
  get/Options directly to find the GET signature + `timeout_ms`, and distinguished the app's
  declared fetch from an unrelated loose manifest by binding/fingerprint — no source read). 522
  tests.
- **A2 — offline manifest search (ADR 0089; A-series)**: `cave search [--symbol <name>]
  [--package <name>] <manifest.json>...` (forwarded by `quarry search --compiler <cave> …`) does
  exact-name search over exported API manifests, reading only the supplied files (no compiler,
  source, or network). Returns every match in deterministic order (two packages exporting `get`
  both returned), each with package/kind/signature/defined_at/source_fingerprint/manifest; no-match
  is `count:0`; a non-manifest or unsupported `schema_version` → `unsupported_manifests` with a
  reason. Each hit carries the manifest fingerprint (the snapshot) but no freshness claim (no
  source to compare). Parsed by a minimal dependency-free JSON reader
  (`crates/cave-cli/src/json.rs`); listed in `capabilities`. **Verified**:
  `search_over_exported_manifests_resolves_by_name` (e2e) + an offline acceptance eval
  (`docs/ai/evaluations.md`: an agent resolved which of two `get`s supports GET-with-timeout from
  the exported signatures/types alone — `Options.timeout_ms` + `FetchError::Timeout` — no source,
  no network). 521 tests.
- **A2 — exported API manifests (ADR 0088; A-series)**: `quarry analyze --export <alias>` (over
  `cave analyze --export`) generates a deterministic, fingerprinted API manifest for a declared
  package module from the same compiler data as `--inspect` (shared `collect_public_api`):
  `{schema_version 1, kind:"api-manifest", package, source_file, source_fingerprint, functions,
  structs, enums, unsupported}`. Artifact framing: `source_file`/`defined_at.file` are the module
  file's **basename** (not an absolute path), and `source_fingerprint` is `fnv1a64:<hex>` of the
  module source, so an offline consumer knows the snapshot and can detect staleness. Deterministic
  (byte-identical regeneration). Read-only; builds nothing; listed in `capabilities`. **Verified**:
  `quarry_export_api_manifest_is_deterministic_and_fingerprinted` (e2e) + an offline fresh-agent
  eval (`docs/ai/evaluations.md`: from the manifest file alone — no compiler/source — an agent read
  get/Options/FetchError + metadata, identical to live `--inspect`). Next A2 slice: package search
  over these manifests. 520 tests.
- **A1 — read-only capabilities query (ADR 0087; A-series)**: a self-describing index that closes
  A1. `cave capabilities [--json]`, forwarded as `quarry capabilities --compiler <cave> [--json]`
  (no manifest), lists the agent-facing queries (`inspect`/`check`/`explain`) with their schema
  versions, invocations, and `read_only:true`, plus the repair-candidate limits (supported case,
  delimiters `) ] }`, fnv1a64 fingerprint/staleness, ambiguous → `fix:null`, `auto_apply:false`).
  **Derived** from the live schema constants and the parser's `repair_insertion` allowlist, so it
  can't drift; `quarry`'s bare usage lists `capabilities` so it's reachable cold. **Verified**:
  `capabilities_lists_the_agent_queries` (e2e) + an acceptance fresh-agent eval
  (`docs/ai/evaluations.md`): with only the binaries + a manifest and no command briefing, an agent
  discovered the queries, found the dependency's GET signature via `inspect` (no source read), and
  diagnosed + applied the offered repair via `check` until the project passed. 519 tests.
- **A1 — machine-readable repair candidate (ADR 0086; A-series)**: where the compiler is certain
  of the edit — an unambiguous missing closing delimiter (`)`/`]`/`}`) — `check --json` attaches a
  `fix` to the diagnostic: `{rationale, file, fingerprint, edits:[{start_line,start_col,end_line,
  end_col,replacement}]}` (zero-width edit = insertion). `Diagnostic` gained `fix: Option<Fix>`;
  the parser's `expect` attaches it only for closing delimiters. `fingerprint` is `fnv1a64:<hex>`
  of the target file so an agent can reject a stale candidate (apply only if the file still hashes
  the same). Schema **v2**; read-only, builds nothing. **E0500 is the deliberate negative case**:
  names the use + the move but `fix:null`. **Verified**:
  `check_json_emits_repair_candidate_and_leaves_ambiguous_alone` (e2e: missing `)` → E0100 fix,
  fingerprint = FNV-1a of original, applying clears it, changed file stale, E0500 → fix:null) + a
  fresh-agent eval (`docs/ai/evaluations.md`: confirmed the fingerprint matched, applied the edit,
  re-checked green — structured output + `quarry check` only). 518 tests.
- **A1 — structured `quarry check` diagnostics (ADR 0085; A-series)**: extends A1 from
  *discovering* an API to *recovering from a mistake*. `cave check --json` (alias `--format=json`),
  forwarded by a new `quarry check --compiler --manifest [--json]`, renders the compiler's
  diagnostics as one JSON object `{schema_version, ok, errors, diagnostics:[{code, severity,
  message, primary, related, notes}]}` over the manifest's resolved package graph (0077). Each
  span is 1-based `{file,line,col,end_line,end_col}`; `related` carries the secondary labels (e.g.
  the move that invalidated a later use). Script-useful exit (0 clean / non-zero on errors); JSON
  on stdout. Builds nothing; leaves `quarry-out` untouched. **Verified**:
  `quarry_check_reports_structured_diagnostics` (e2e: use-after-move → `E0500`, primary use +
  related "moved here", exit 1, no artifact; repaired → ok exit 0; artifact untouched) + an
  acceptance fresh-agent eval (`docs/ai/evaluations.md`: from the JSON alone, found the invalid
  use + the causing move, repaired, re-checked green, and the repaired program still sent the
  exact `00 ff 2a 07` payload and hit the typed `Timeout` — verified independently). 517 tests.
- **A1 — module API listing (ADR 0084; A-series)**: extends symbol inspection — `--inspect alias`
  (no `::`) lists a module's whole public API (functions with signatures + spans, struct fields,
  enum variants) in deterministic order (sorted by name; fields/variants in declaration order),
  reusing the same package-scoped resolver, so an agent can start from just a dependency name,
  find a function, and learn the types to call it. Private helpers excluded; an unrenderable shape
  is listed in `unsupported` (never dropped); undeclared package → out-of-scope. `schema_version`
  **2**. **Verified**: the e2e test asserts `--inspect fetch` lists `get`+signature, `Options.
  timeout_ms`, `Response`, `FetchError.Timeout`, excludes private helpers, empty `unsupported`,
  deterministic order; plus an acceptance fresh-agent eval (`docs/ai/evaluations.md`) — from the
  bare `fetch` alias, no source opened, an agent discovered the whole API and wrote a
  GET-with-timeout program that compiles (passes `cave check`). 516 tests.
- **A1 — read-only package-symbol inspection through Quarry (ADR 0083; A-series)**: first
  implementation slice. `cave analyze <entry> --inspect alias::name [--json]`, forwarded by
  `quarry analyze --inspect`, resolves a **public symbol** in a declared dependency — via the same
  package-scoped `--dep-edge` graph a build uses (0077), **before** the app imports it — and returns
  its signature + defining source span (`file:line:col`) in versioned JSON (schema 2). Read-only:
  no build, no object, `quarry-out` byte-identical. Hallucination-resistant: always answers, never
  fabricates; made-up symbol → `not-found`, undeclared package → `out-of-scope`, two packages with
  the same module stay distinct (no global lookup). Reports a `pub fn`/`pub extern "C" fn`'s
  reconstructed signature (params/types as written, return type) from the resolved module's parsed
  source; built-ins always in scope. Agent-facing docs: `docs/ai/INTERFACE.md`. **Verified**:
  `quarry_inspect_resolves_a_declared_api_and_resists_hallucination` (e2e: `fetch::get` → real
  signature at `fetch.cave:148`, made-up → not-found, undeclared → out-of-scope, same-alias guard,
  quarry-out untouched) + a fresh-agent eval (`docs/ai/evaluations.md`: found Fetch's GET signature
  + definition from the query alone, no source opened). Deferred: module-wide API listing,
  structs/enums/generics, ownership/effect facts, repair/validate verbs. 516 tests.
- **A0 — AI-native adoption program inventory (ADR 0082; A-series)**: opens the owner-approved
  program (CLAUDE.md §§17–18). The living inventory `docs/ai/ROADMAP.md` reconciles every A-gate
  against the actual repo (STATUS, ADRs, the `cave`/`quarry` CLIs, `packages/`, `std`): per gate,
  what works, the evidence, blockers, and the smallest next action. **Today's agent-facing
  surface**: `cave analyze` (memory/borrow/`--explain`/`--compare`, JSON v7) + `quarry analyze`
  through a real manifest (0077); **absent**: symbol inspection, `capabilities`/`repair`/
  `validate`/`impact`, API manifests, package/symbol search, context bundles. Ecosystem
  (Granite/Magma/Fetch/Quartz/SMTP/IMAP/SQLite) is real but has no auth, migrations toolkit,
  Postgres, jobs, billing, storage, observability, or capability enforcement. **Reference founder
  app = the mail dashboard** (0074), working end-to-end **unauthenticated**; its **first missing
  prerequisite for authenticated use is secure password hashing in `std`** (none exists; OpenSSL
  is linked via `std/tls` but its KDFs are unexposed), session cookies in Granite next. **Selected
  first A1 slice**: machine-readable inspection of a real package API through Quarry (manifest +
  symbol → signature + defining source location, read-only, versioned JSON) — confirmed missing.
  Docs only; 515 tests.
- **Magma — partial writes, slow-reader guarantee, measured comparison (ADR 0081; M7)**: extends
  ADR 0080. The loop now carries explicit per-connection **write** state (a `phase` + a `wrote`
  offset) and drains a shared response with non-blocking `send`, switching a connection to wait
  for write-readiness via a new `std::net` primitive `epoll_mod(epfd, fd, write)` when a slow
  reader can't take more — so a slow *reader* can't block a ready connection any more than a
  stalled *sender* can. A comparison harness (`packages/magma/bench`, `mode=worker|magma`) serves
  one fixed plaintext route via a Granite-style single worker (blocking, one connection at a time)
  vs the readiness loop, identical but for the I/O model; driven by `bench/magma_compare.py`.
  **Verified**: `magma_slow_reader_does_not_block_a_ready_connection` (e2e), and measured
  (dev machine, representative): **fast load** worker ~12k req/s / p95 ~4.5 ms vs magma ~11k /
  ~6.0 ms (blocking worker marginally faster, no stalls); **stall load** (4 slow readers) worker
  ~21 req/s / p95 **~9.7 s** vs magma ~7.2k / p95 **~3.3 ms**, similar peak RSS. Magma helps where
  an async model should. Deferred: the in-Granite opt-in flag (needs a per-request handler),
  keep-alive/bodies, TLS, multiple workers. 515 tests.
- **TLS peer-identity: IP mismatch is a mismatch; DNS-independent verify test (cleanup)**: the
  shared TLS client (`std/tls_shim.c`) now maps `X509_V_ERR_IP_ADDRESS_MISMATCH` to the same
  `-3` (hostname/IP mismatch) as `X509_V_ERR_HOSTNAME_MISMATCH`, so a trusted certificate that
  does not cover the connected **IP literal** (e.g. a loopback connection) is reported as a peer
  mismatch rather than a generic certificate failure (`-2`). This let
  `imap_rejects_untrusted_certificate_or_hostname` become **independent of DNS/`/etc/hosts`**: it
  now connects to `127.0.0.1` and verifies it against a trusted self-signed fixture cert named
  only `wrong.example` (new `mint_mismatch_cert`), reaching TLS verification and returning
  `HostMismatch` (3) — previously it relied on `evil.example` resolving, which failed on machines
  without a hosts entry (returned 1). SMTP/IMAP share the mapping (`-3` → `HostMismatch`),
  unchanged for DNS-name mismatches. Also fixed a stale sentence in
  `docs/ai/language-reference.md` (indexed replacement `s[i] = v` is supported, ADR 0042; only
  moving an owning element out by index stays deferred). 514 tests pass.
- **Magma — single-worker readiness event loop (ADR 0080; M7 first slice)**: starts Magma,
  Cave's native I/O runtime Quarry, answering the smallest question — can one worker wait on many
  connections at once, so a stalled client does not hold up a ready one? Adds the minimum
  readiness primitive to `std::net` (all libc, no `-l`): `set_nonblocking` (O_NONBLOCK),
  `epoll_create`/`epoll_add`/`epoll_del`, and `epoll_wait1(epfd, timeout_ms) -> i64` → one ready
  fd (`>= 0`) / `-1` timeout / `-2 - errno` (one fd per call keeps the FFI array-free; level-
  triggered). The event loop is native Cave (`packages/magma`, a Quarry): `serve_until` keeps a
  `[Conn]` table (copyable `{fd, deadline, crlf, state}`; a CRLF-CRLF state machine avoids a
  per-connection buffer, which the language cannot move out of a sequence by index), multiplexes
  through one epoll instance, waits only until the nearest deadline, serves a complete request
  with a fixed response and closes a stalled connection at its deadline. Plaintext, one worker,
  fixed response. **Verified** by `magma_one_worker_serves_ready_client_while_another_stalls`
  (e2e, C-compiler-gated): 800 ms budget, a half-request client stalls while a complete-request
  client is served in < 500 ms (~0.2 ms measured), the stall is expired and closed, both sockets
  released (`served=1 expired=1 released=2 errors=0`). Deferred: a per-request handler,
  keep-alive/bodies, TLS, multiple workers/thread sharing — next step is to integrate into Granite
  behind a flag and measure against the process-worker model. Full suite 514 tests: 513 pass; the
  one failure (`imap_rejects_untrusted_certificate_or_hostname`) is **pre-existing and unrelated**
  (fails identically with this change reverted — it needs `evil.example` → loopback in
  `/etc/hosts`, which this machine lacks, so the IMAP client's `connect_host` returns a resolve
  error instead of reaching the TLS hostname-mismatch path).
- **A small Linux developer preview (ADR 0079; experience/packaging)**: the near-term
  deliverable is to make Cave **easy to try from a clean Linux checkout**, led by two
  one-command experiences that already exist and are verified. The top-level `README.md` now
  **leads** with both, right after the intro: (1) `examples/dashboard-demo/run.sh` builds and
  runs the whole mail-dashboard pipeline (log → counts → SQLite → HTTP over loopback TLS → TUI)
  and checks the fixture (`OK`, exit 0); (2) the "show me why" placement walkthrough —
  `./quarry-bin analyze --compiler target/release/cave --manifest
  packages/dashboard/app/quarry.manifest --explain main.cave:186 --compare data-stack` → heap,
  mut-borrowed, would NOT move; the full walkthrough (dashboard buffer vs. a bounded loop
  temporary that moves and runs ~1.85× faster) is in `examples/dashboard-demo/README.md`. Linux
  first (`cargo`, `cc`, `openssl` CLI, `libssl`/`libsqlite3`/`libcurl`). **New analysis flags and
  package-manager features are parked** (not cancelled) while the clean-checkout experience is
  made solid. No renamed roadmap milestone, no new semantics or flags. Verified: ran `run.sh`
  end to end (counts `3 2 1 1 0`) and the README's verbatim step-2 command on the dev machine
  (Gentoo), **and on a second clean machine — Debian 13 (trixie) x86-64, gcc 14.2.0, cargo
  1.100.0 (rustup), OpenSSL 3.5.9** — from an empty checkout (`git bundle` of `a8839c2`). The
  second-machine run exposed one unnamed prerequisite: a minimal Debian has the runtime libs but
  not the unversioned `.so` linker symlinks, so the README prerequisites now name the dev
  packages (`libssl-dev libsqlite3-dev libcurl4-openssl-dev`), the other-distro equivalent, and
  the `rustup` → `. "$HOME/.cargo/env"` step for non-login SSH shells. With that one `apt-get
  install`, both commands produced the documented output first try. **Debian 13: verified.**
- **"Show me why" placement workflow in the dashboard demo guide (doc; builds on ADR 0074–0078)**:
  `examples/dashboard-demo/README.md` now carries a complete worked example of the distinction
  that matters — *the compiler explains what it would change; a benchmark shows whether it helps.*
  Two allocations side by side. The **dashboard buffer** (`quarry analyze … --manifest
  packages/dashboard/app/quarry.manifest --explain main.cave:186 --compare data-stack`): heap,
  ineligible (mut-borrowed at main.cave:187:19), **would NOT move** under `data-stack` — so there
  is nothing to benchmark, the planner already answers it. A **genuinely-used bounded loop
  temporary** (`bench/cases/dead_temporary_used.cave:11`, `--compare data-stack`): eligible,
  cost-model-data-stack, **WOULD move** heap→data-stack — so measure it under both actual builds
  with the existing `bench/alloc_compare.sh` / `bench/time_compare.sh`. Measured (Gentoo Linux,
  gcc 16.2.1, `-O2`, min/median of 5 runs): allocator calls **4,000,000 → 4**, runtime median
  **34.8 ms → 18.8 ms** (~1.85×), peak RSS **flat** (7636 → 7628 KB); identical output
  (`-1291967296`) under both. The guide also notes the `-O2` dead-allocation artifact (a
  *trivially*-used temporary like `loop_temporary.cave` measures faster on heap because the
  backend elides it, even though `analyze` still says "would move") and points at `bench/README.md`.
  No new flags or semantics — the user's direction was to stop adding analysis flags and document
  the end-to-end workflow. Measurements re-run on this machine for this slice.
- **Placement comparison in `analyze` (ADR 0078)**: `cave analyze <file> --explain FILE:LINE`
  now reports the allocation under the **current build** strategy (heap, the default);
  `--compare <strategy>` (`heap`/`data-stack`/`data-stack-all`) adds a **hypothetical** result
  for the same allocation under that strategy, from the same planner, labelled in text (a
  `hypothetical` line + a `would move?` verdict) and JSON (a `hypothetical` object `{strategy,
  backing, selection, selection_reason, moves}`, schema **v7**). `--compare` requires
  `--explain`, writes no object, and `quarry analyze` forwards it through the manifest. Answers
  "would changing the strategy move this buffer?" — the dashboard buffer stays on heap under
  both (ineligible, mut-borrowed → would NOT move); an eligible bounded loop temporary moves to
  the data stack under `data-stack` (→ WOULD move). Selection otherwise unchanged.
- **`quarry analyze`: manifest integration for `cave analyze` (ADR 0077)**: `quarry analyze
  --compiler <c> --manifest <m> [--explain FILE:LINE] [--json]` resolves the *same* package
  graph as `quarry build` (shared `collect` walk) and forwards it to `cave analyze` as
  `--dep-edge` bindings — so a package entry with `use` imports is analyzed from one command,
  no hand-written `--dep`. `cave analyze` now accepts `--dep-edge <dir> <alias> <root>` (the
  `build` form). Analyze adds no `-o`/`--link`: it writes no object and leaves any existing
  `quarry-out` byte-identical, even on failure; an invalid dependency gives the usual Quarry
  diagnostic before the compiler runs. `build`/`analyze` reject each other's flags. Placement
  unchanged. **The dashboard question is one command from any directory:** `quarry analyze …
  --manifest packages/dashboard/app/quarry.manifest --explain main.cave:186` → heap,
  mut-borrowed, `build_json(c, &mut body)` (main.cave:187:19), text + JSON (schema now v7).
- **Source locations for every ineligibility reason in `--explain` (ADR 0076)**: refines
  ADR 0075 so `cave analyze --explain` points at the use(s) responsible for *any* data-stack
  ineligibility, not only escapes. `SeqDecision` now carries `sites: Vec<ReasonSite>` (kind
  = returned/passed-to-call/moved-out/mut-borrow/call-origin): `mut-borrowed` lists **every**
  `&mut` borrow (text labels "N sites" when >1), `foreign-buffer` reports the call-origin
  store when traceable (and is queryable by its binding line), `escapes-frame` unchanged.
  Captured during the existing scan; placement unchanged. JSON `escape` → `sites` array
  (schema **v6**, now v7). Docs corrected to frame the reasons as Cave's current placement rule (no
  "heap never relocates" claim). **The dashboard question is now one command:** `--explain
  …:186` points at `build_json(c, &mut body)` (main.cave:187:19). Verified with a two-`&mut`
  regression and a foreign-origin case.
- **`cave analyze --explain`: why did this buffer go to the heap? (ADR 0075)**: a located
  memory query. `cave analyze <file> --explain FILE:LINE` (or bare `LINE`) focuses on the
  buffer allocated there and reports the allocation site (file:line:col, elem, fn),
  data-stack eligibility (yes / no + reason: escapes-frame / mut-borrowed / foreign-buffer),
  the selected backing + why (the `Selection` reason as a sentence), and — for an
  `escapes-frame` buffer — the **escape site** (the return/call/move that let it leave the
  frame, tagged returned / passed-to-call / moved-out). Reuses `placement::plan`; new facts
  are two spans per `SeqDecision` (`alloc_span`, `escape`). Text + JSON (schema v5, new
  `explain` object). `cave analyze` also gained `--dep name=dir` so a package entry with
  imports (e.g. the dashboard app) can be analyzed. First real case: the dashboard's
  `send_json` `body` (main.cave:186) → heap, mut-borrowed. Verified by
  `analyze_explain_reports_why_a_buffer_is_on_the_heap`.
- **Reproducible full-stack dashboard demo (ADR 0074)**: a one-command demo
  (`examples/dashboard-demo/run.sh` + README) builds and runs the whole Cave mail-dashboard
  pipeline from a clean checkout — synthetic Postfix log → Maillog (count) → dashboard
  (store in SQLite) → Granite over **loopback TLS** → the counts TUI (fetch over TLS,
  display) — and verifies the displayed counts equal the fixture (3/2/1/1/0). To make the
  stack TLS end-to-end the TUI gained a TLS fetch (`fetch_counts` takes a `ca`: non-empty →
  `https://` verifying against it), a trailing `[ca]` interactive arg, and a headless
  `counts-tui show <port> <ca> [timeout]` printing the five counts. Everything runnable is
  native Cave built with Quarry (non-Cave parts: std's OpenSSL/SQLite/libcurl shims + a
  one-shot `openssl` cert). Verified by `dashboard_demo_tui_shows_fixture_counts_over_tls`
  (end2end stores 3/2/1/1/0, served over TLS, `counts-tui show` over HTTPS prints the same).
- **Credential hardening + IMAP pause (ADR 0073)**: stdin (`-`) is now the documented
  `imap-check` password path; a positional password is deprecated (prints a stderr warning,
  still works). In the library, `login` validates `user`/`pass` with `safe_credential` and
  returns the new `BadCredential` (code 13) **without sending anything** if either contains
  CR/LF/NUL (an IMAP quoted string cannot hold them; allowing them risks CRLF injection).
  Verified with the fixture's command log: a CR (stdin), NUL (stdin), and LF (positional
  arg) each → exit 13 with **no LOGIN received** (the log records command words only); a
  valid password with `"`/`\` on stdin authenticates (LOGIN sent). This is the last IMAP
  change before **IMAP feature work is paused**; the read-only workflow (resolve → verify
  TLS → auth/preauth → CAPABILITY/EXAMINE/UID FETCH header) is complete and documented in
  `packages/imap/README.md`. Deferred (paused): AUTHENTICATE/SASL, LOGINDISABLED, mailbox
  writes, full-message/ranged FETCH, terminal prompt/credential stores.
- **M5 package-scoped module identity (ADR 0034)**: a module's identity is its
  **canonical package root** (the module's directory, symlink-resolved via
  `std::fs::canonicalize` in the loader) **plus its name within the package** —
  not the alias an importer uses, and not the canonical source *file* (so two
  distinct roots that symlink to the same file stay distinct, each resolving its
  own bindings). Each distinct identity gets one
  **qualifier** — the source name when free, else disambiguated (`util`,
  `util__2`, …) — used for loader dedup, **nominal type identity**, and generated
  C symbols. An import alias stays with the importer: the loader records
  `import_map[(importer qualifier, alias)] = target qualifier`, and the linker
  qualifies every cross-module reference through it (replacing the ADR 0032
  directory/edge `Scope`; **E0605** is retired — an undeclared alias simply does
  not resolve, so E0600/E0601 catch it). So the **same package** reached under two
  aliases or through a **symlink** is one qualifier and one type, while two
  **distinct** packages exposing a same-named module stay distinct types/symbols.
  Diagnostics keep the source-level alias. Non-colliding programs are unchanged
  (qualifier = source name). **Verified** end-to-end through Quarry: a **diamond**
  where two branches reach one leaf (one through a symlink) and a public struct is
  handed from one branch into the other builds and prints `7` (both branches see
  one `leaf::Pt`); two **same-named `util` modules** from distinct packages, with
  different `Thing` layouts, build and print `3` then `110` (each used its own);
  and one **source file symlinked into two distinct roots** that each bind the
  same alias `helper` to a different implementation builds and prints `1` then
  `2` (each root resolves its own bindings — a file-keyed identity would merge
  them and print `1` twice). Deferred: directory discovery, version solving, and
  registries.

- **M5 explicit integer conversions (ADR 0029)**: `expr as T` converts between
  the integer types `u8`/`i32`/`i64` — the only conversion in the language
  (implicit mixing stays disabled). `as` binds looser than unary/postfix and
  tighter than `* / %` and chains left-associatively. A conversion is
  **value-preserving or traps**: a value outside the destination range (negatives
  to `u8` included) takes the `cave_trap` path (`integer conversion out of
  range`, exit 134), never truncating or wrapping; widening/identity never traps.
  The checker rejects a non-integer operand or target with **E0714** (an
  integer-to-itself cast is an allowed no-op). It lowers to `InstrKind::Cast`
  (a pure scalar value op — transparent to borrow/move/drop); the C backend emits
  a plain cast for widening/identity and a range-checked helper
  (`cave_cast_i64_i32`/`cave_cast_i32_u8`/`cave_cast_i64_u8`) for the three
  narrowing conversions, and the reference interpreter runs the identical checks.
  **Verified**: widening, in-range narrowing, and the i32/u8 boundary values
  agree between the interpreter and the C backend; the just-out-of-range
  endpoints and negatives trap in both; E0714 for a non-integer operand and
  target; parser precedence (`-x as u8`, `a + b as i64`, left-associative chains)
  and two adversarial malformed-`Cast` IR cases; the `casts.cave` example is swept
  sanitizer-clean under both placements, and the manifest reader uses the cast in
  both the read-count and byte-widening roles.

- **M4.0 (placement-decision framework)**: the placement pass now produces a
  per-allocation-site **decision record** (`cave-ir::placement::SeqDecision`)
  that separates **eligibility** (a strategy-independent program property —
  `Ineligibility::{Escapes,MutBorrowed,ForeignBuffer}`) from **selection** (the
  backend's backing and why — `Selection::{StrategyHeap,EligibleDataStack,
  IneligibleHeap}`). Selection stays static and dispatch-free; heap remains the
  fallback whenever eligibility cannot be established. Eligibility is recorded
  even under the heap strategy, so M4.1's cost model can extend selection
  without re-deriving placement. `cave analyze --memory`/`--json` (schema v4,
  `seq_placement`) report the records.
- **M4.1 (measured cost model)**: the harness now measures **elapsed time and
  peak RSS** (`bench/time_compare.sh` + `run_rss.py`), not just allocator calls.
  Scaled measurements (10 M / 3 M×2 / 2 M) show fewer calls do **not** imply
  lower time/RSS: forcing data-stack is 1.5× slower + larger on a single
  accumulator and 5× slower on interleaved growth, while it is 1.8× faster on a
  reclaimed loop temporary. The adaptive `data-stack` strategy now selects,
  statically per eligible site, **data-stack only for reclaimed loop temporaries
  (drop inside a loop)** and **heap otherwise**; it matches the measured winner
  in all three workloads. `data-stack-all` forces eligible→data-stack for
  measurement. Eligibility unchanged; heap fallback preserved; `cave analyze`
  reports the selection rationale (`cost-model-data-stack`/`cost-model-heap`).
  Explicit regions remain deferred (no measured case yet needs them).
  Verified: full suite, interpreter-vs-C differential, and `sanitizer_sweep.sh`
  (heap + forced data-stack) all clean.
- **M4.2 (generalization study)**: measured the loop-temporary rule on nested
  loops, multiple live temporaries, and growing temporaries. It generalizes to
  *bounded* temporaries (one or several per iteration — no relocation, data-stack
  wins when genuinely used: 20 ms vs 35 ms, 13 ms vs 25 ms) but **not** to
  temporaries with **potential growth across iterations**: two grown in an inner
  loop force each other to relocate, and forced data-stack is **20× slower /
  8× RSS**. The compiler recognizes growth with existing CFG/lifetime info — a
  push lies on a cycle that avoids its `StorageLive`, so elements accumulate
  across iterations even under a finite bound — and keeps those on the heap
  (`cost-model-heap (potential growth across iterations)`); adaptive then matches
  heap on the growth cases.
  - **Known limitation (recorded)**: for a *trivially-used* bounded temporary,
    adaptive picks data-stack yet heap is faster (1.8 ms vs 4.9 ms at 2M, 1.8 ms
    vs 36 ms at 20M) because the C backend eliminates the dead heap allocation
    while the data-stack frame ops are opaque; the same temporary *used*
    reverses it (20 ms vs 35 ms). A codegen artifact, not a placement error —
    a future refinement could elide trivial data-stack ops. See `bench/README.md`.
  - **Explicit regions remain deferred**: no measured case showed a repeatable
    benefit static inference could not capture.

- **M3.0 (ownership, moves, destruction, initialization)**: the model is fixed
  (ADR 0011) and the analysis machinery is built: copyable vs move-only and
  needs-drop type properties; explicit `Move`/`Drop` IR operations; a CFG
  definite-initialization/move checker (`cave-ir::initck`) that rejects
  use-after-move (E0500) and use-before-init (E0501); verifier checks for
  move/drop/partial-move well-formedness. **Partial moves are conservatively
  rejected.** **Owning assignment** `b = c` is correct (ADR 0011): the
  right-hand side is *moved* (so a move-only source is marked moved, not copied),
  the **old `b` is dropped exactly once** before the store (so it is neither
  leaked nor double-freed), and the RHS is evaluated before the old destination
  is destroyed. A whole-slot store into a currently-unowned slot (first init, or
  re-init after a move) drops nothing. (This fixed an earlier double-free where
  the RHS was copied and the old value never dropped.) Verified for a sequence
  and an owning enum, repeated replacement, use-after-move (E0500), and re-init
  of a moved-out destination, through the interpreter and the native backend,
  sanitizer-clean under both placements (the `reassign.cave` example).
- **M3.2 (owning dynamic sequences `[T]`)**: the first genuinely owning,
  move-only, needs-drop surface type (ADR 0012/0013). Placement-agnostic by
  design; **heap-backed** in this milestone as the correctness baseline.
  - Builtins `seq_new()`, `push`, `len`, and `s[i]` read/write, threaded end to
    end (sema → IR → C backend + interpreter). Elements must be copyable; no
    element borrows; sequences are barred from structs/arrays (E0506/E0407).
  - A `may_invalidate` IR effect marks the relocating operation (`push`); the
    borrow checker treats sequence mutation as an exclusive access and rejects
    `push` on a borrowed sequence (E0402).
  - **Drop elaboration** (`cave-ir::dropck`): a scope-based ownership dataflow
    inserts `Drop` at scope exits and returns so each owning value is destroyed
    exactly once; moves transfer the obligation. Conditional ownership is
    rejected (E0505) rather than using a runtime drop flag; discarding an owning
    temporary is rejected (E0509).
  - The C runtime grows by doubling with capacity-overflow and allocation-failure
    traps; verified leak-free and double-free-free under ASan/UBSan/LSan, and
    checked against the reference interpreter differentially.
- **M3 data-stack backing (owning sequences)**: a second backing strategy
  (ADR 0014), the alternative to per-object heap allocation.
  - `cave-ir::placement` chooses backing **statically per sequence slot** (no
    runtime dispatch, no tags, no vtables). Eligible = conservative, non-escaping
    (not returned/passed by value, not `&mut`-borrowed, frame-local buffer);
    ineligible sequences fall back to heap (not an error).
  - The C backend emits a bump-arena **frame per function**: buffers grow **in
    place** at the frame top, else **relocate-and-abandon** (only the growing
    buffer ever moves, so unrelated live references stay valid, ADR 0014 §3);
    the frame is reclaimed collectively at every function exit.
  - Selected by the experimental option `--experimental-placement data-stack`;
    `cave analyze --memory`/`--json` report each sequence's backing and the
    reason for any heap fallback.
  - Verified: heap and data-stack produce identical output across the
    differential corpus (empty/single/growth/interleaved/nested/early-return/
    bounds-trap), clean under ASan/UBSan/LeakSanitizer; a real allocator-call
    comparison harness lives in `bench/` (no fabricated numbers).
  - **Still pending in M3**: nested-scope frames (M3.4), strings/bytes (M3.3),
    the full relocation adversarial suite (M3.5), and fuller benchmarks (M3.6).
    M4 adds adaptive placement *selection*.

## Implemented

- **Workspace**: five crates (`cave-diagnostics`, `cave-syntax`, `cave-sema`,
  `cave-codegen-c`, `cave-cli`), std-only, `#![forbid(unsafe_code)]` in compiler
  crates.
- **Diagnostics**: byte `Span`, `SourceMap` (line/col), rendered snippets with
  carets, stable append-only error codes, `cave explain <CODE>`.
- **Lexer**: keywords, identifiers, decimal integers with `_`, all M1 operators,
  `//` and `/* */` comments, with error recovery.
- **Parser**: recursive descent + precedence climbing; `else if` desugaring;
  item- and statement-level error recovery with guaranteed progress.
- **Semantics**: two-pass checker (signatures then bodies); lexical scopes;
  `let`/`var` mutability enforcement; bidirectional integer-literal typing with
  no implicit `i32`/`i64` conversion; comparison/logical/arithmetic typing;
  conservative definite-return analysis; `main` signature check; lowering to a
  typed AST (TAST).
- **IR (M2.1)**: `cave-ir` — a typed control-flow graph (basic blocks +
  terminators) with mutable slots (`Load`/`Store`) and block-local SSA values;
  short-circuit `&&`/`||` lowered to branches; source spans on every
  instruction; `StorageLive`/`StorageDead` storage-lifetime markers and a
  per-slot `Placement` annotation (axis 3 hook). Includes a verifier (structural
  + SSA + type correctness) and a human-readable printer.
- **Aggregates (M2.2)**: nominal `struct` declarations and literals; fixed
  arrays `[T; N]` with element-list and repeat literals; field access and
  indexing; places (`a.b[i].c`) for reads and assignment; value-copy semantics
  for all aggregates; nested aggregates; aggregate parameters/returns; runtime
  bounds checks (trap on out-of-range); recursive-struct rejection; no
  uninitialized reads by construction.
- **References (M2.3)**: shared `&T` (copyable) and exclusive `&mut T`
  (non-copyable) references; `&`/`&mut`/`*` syntax, deref places, auto-deref for
  `.`/`[]`. A CFG-based **borrow checker** (`cave-ir::borrowck`): loan liveness
  as a forward gen/kill dataflow to a fixpoint, projection-sensitive overlap
  (disjoint fields and constant indices; dynamic indices conservatively
  overlap), rejecting conflicting borrows, mutation/read of borrowed places,
  writes through `&T`, exclusive-reference copies, reference escapes (returns,
  aggregates), and reborrows. Conservative restrictions: lexical lifetimes, no
  `var`/reseatable refs, no reference returns/aggregates, no reborrow.
- **Grammar**: Go-style automatic statement termination (newline-terminated
  statements, suppressed inside `()`/`[]`); no semicolons needed.
- **Backend**: lowers the **IR** to UB-free C11 (blocks→labels,
  terminators→`goto`); structs→C structs, arrays→wrapper structs, references→
  plain `T*` pointers (no `restrict`/aliasing qualifiers); wrapping arithmetic +
  trapping division/bounds via an inline runtime prelude; native build via `$CC`.
  Reference programs pass ASan+UBSan.
- **Verification (M2.4)**: the IR verifier has three documented layers
  (structural, type, storage/provenance) and is panic-safe on malformed input.
  Storage-liveness (must-be-live dataflow) and reference-provenance (no
  reborrow, no reseating) invariants are enforced. An adversarial test suite
  builds malformed IR directly (20 cases); property tests (std-only seeded RNG)
  check overlap symmetry/justification, dynamic-index overlap, and transfer
  monotonicity.
- **Analysis & DX (M2.5)**: `cave analyze [--borrows] [--memory] [--json]`
  reports CFG stats, slots/types/placement, storage lifetimes, bounds checks,
  loans (kind, referent, origin), and per-block active loans, plus verification
  results (versioned JSON, schema 1). Borrow diagnostics explain the conflict,
  the originating loan, the lexical region, and whether the rejection is
  inherent or conservative. A reference interpreter (`cave-ir::interp`) gives
  differential testing vs the C backend (ADR 0009).
- **CLI**: `check` (also borrow-checks), `build` (`-o`, `--emit-c`, `--emit-ir`,
  `--release`, `--keep-c`, `--link` for the C FFI), `run`, `ir`, `analyze`,
  `explain`, `--version`, `--help`. `build -o` **publishes atomically**: it links
  inside an **exclusively-created** temporary directory beside the target (so the
  executable path handed to `cc` is genuinely reserved — created with
  `create_dir`, which fails if the name exists — not just a likely-unique
  candidate), then renames the executable over the target only on success (same
  filesystem). A failed build — including a linker failure — leaves any existing
  output byte-for-byte intact; a failed first build publishes nothing; a failed
  rename (e.g. the target is an existing directory) is reported distinctly, and
  the temporary directory is always cleaned up.
- **Tests**: 326 total — unit tests across all crates (borrow-checker CFG tests,
  property tests, interpreter tests incl. sequence execution, enum/generics/`?`
  cross-module differential runs incl. owning-payload `?` transfer and move-only
  generic functions, the interpreter's foreign-call refusal incl. a borrowed
  buffer call, sequence placement eligibility tests, cast parser-precedence
  tests), 38
  adversarial IR-verifier tests (incl. malformed sequence IR and malformed
  `Cast`), and end-to-end
  tests (compile-and-run, compile-fail, sanitizer runs incl. both-placement
  owning-`?`/generic runs and the FFI fixture, the C FFI fixture link+call and
  its diagnostics, the borrowed-buffer fixture, the `fs` libc wrapper incl.
  `read`/`write`, `open`-by-path (fixture read, missing file, interior-NUL
  rejection) and the header-checked shim shape, the typed `try_open`/`create_new`
  round trip (create→write→reopen→read, `EEXIST` survival, `ENOENT`, interior
  NUL, sanitizer-clean both placements), the owning `File` handle (create/write/
  close/reopen/read round trip with `read_file`/`write_file` and a weak-symbol
  close-counting fixture proving exactly-once, `?`-move, `into_fd`, intrinsic
  gating, `E0500`/`E0506`, sanitizer-clean both placements), explicit integer
  conversions (interpreter-vs-C agreement on widening/narrowing/boundaries, trap
  on out-of-range + negative→`u8`, E0714 for a non-integer operand/target),
  `std::bytes_eq` (equal/shared-prefix/empty over borrowed data), the
  manifest-reader checkpoint (chunked read + byte parse with cast-based
  read-count and byte-widening, exact key matching via `bytes_eq`, a malformed
  no-`name` manifest reported on stderr via `fs::write_all` with non-zero exit,
  valid/missing/shared-prefix/empty-key/split cases, sanitizer-clean on both the
  valid and malformed paths), process execution (`proc::spawn_wait` reporting
  `Exited`/`SpawnError`, a spaced executable path, and the build-and-run
  acceptance scenario — a Cave driver runs `cave build` with a local `--dep` and
  executes the nonzero-exiting result — plus an ASan/UBSan-clean spawn), the
  `args` module (argc + each argument's bytes, a space preserved), the Quarry CLI
  (`quarry build --compiler … --manifest …` launched from a different working
  directory, with spaced project/dep/output paths: builds an app that imports and
  calls its dependency and runs the result to check its `42` output; the
  committed one-dependency example built via the **default `src/main.cave`
  entry**, the committed **two-dependency** example (calling both deps, one dep
  root path with a space), and an **explicit `entry` override**; a **duplicate
  dependency alias** rejected before the build; a **missing entry** reporting its
  resolved path; a **failed rebuild** (frontend error and **linker failure**,
  single- and multi-dep) after a success leaving the previous executable
  **byte-for-byte** (and a failed first build publishing nothing, no temp left
  behind, plus a distinct rename-failure diagnostic when the target is a
  directory); a missing dependency root (incl. a missing second root) and an app
  compiler error each exit nonzero; usage on missing/unknown/valueless args; a
  non-UTF-8 path argument reported not trapped; the actual build path run
  ASan/UBSan-clean; a transitive three-package chain built and run; an undeclared
  transitive import rejected; a missing transitive root naming the declaring
  package; and cycles via the same alias, a **different alias**, and a
  **symlink** all reported, while an alias **reused** across two different
  packages is not a false cycle; a **diamond** sharing one leaf type across a
  symlinked branch builds and prints `7`; two **same-named `util` modules**
  from distinct packages stay distinct types, printing `3` then `110`; and a
  **source file symlinked into two distinct roots** resolves each root's own
  `helper` binding, printing `1` then `2`), an
  `analyze --json` check, an interpreter-vs-C
  differential test, and heap-vs-data-stack differential tests).
  Examples in `docs/ai/examples/` (including `enums.cave`, `generics.cave`,
  `stdlib.cave`, `owning_enums.cave`, `generic_move_only.cave`, `ffi_fs.cave`,
  `ffi_buf.cave`, `fs_open.cave`, `fs_error.cave`, `fs_file.cave`, `casts.cave`,
  `manifest.cave`, `spawn.cave`, and `reassign.cave`) build and run.

## A2 slice: Quarry optional-manifest and entry probes fail closed (2026-11-29)

Before this fix, Quarry treated a child package as a leaf whenever an open
probe (`path_exists`) of `<pkg>/quarry.manifest` failed, whatever the error.
This covered `ELOOP` and `EACCES`, not just a missing manifest. It then reopened
the file for the walk. A directory given as the project entry passed the
existence probe and reached the compiler.

Fix (shared validation for build/check/analyze in `quarry/quarry.cave`):
- `read_manifest` reads a whole file through an owning `fs::open_file` handle
  (closed on drop). It returns `ok`, the open `errno`, interior-NUL, or read
  failure.
- For a conventional `<pkg>/src` dependency, Quarry reads the child manifest
  once.
  - `ENOENT` makes the package a leaf.
  - Any other open failure fails closed before compiler launch. The diagnostic
    is `quarry: cannot open dependency manifest for '<alias>': <escaped path>
    (open failed, errno N)`.
  - Any read failure also fails closed: `quarry: cannot read dependency manifest
    for '<alias>': <escaped path> (read failed; not a regular file)`.
  - Manifest and entry probes open through `fs::open_regular_file` (nonblocking
    `O_NONBLOCK` open, then `fstat` on the opened handle; shim
    `cave_fs_open_regular`). A directory (`EISDIR`) or other non-regular object
    such as a FIFO (`ENODEV`) is rejected before any read, so a pipe-backed
    manifest or entry can no longer hang Quarry. Regular files and missing paths
    (`ENOENT` leaf / "entry file not found") behave as before. Covered by
    `quarry_rejects_pipe_backed_manifest_and_entry_without_hanging` (20 s kill
    deadline). `path_exists` (dependency module-file probe) is unchanged and
    still uses a blocking `open_file` — out of scope, noted.
- `collect` now takes the already-read bytes, so the absence decision and the
  traversal use the same read. Quarry never walks a partially read manifest.
  `main` passes the root manifest's bytes in the same way.
- `probe_entry` opens the entry and does one read.
  - A missing entry keeps the old message, `entry file not found: <path>`.
  - A directory or other non-regular entry is rejected with `cannot read entry
    file: <escaped path> (read failed; not a regular file)`.
  - Any other open failure is reported as `cannot open entry file: … (open
    failed, errno N)`.
  - An empty regular file is accepted.

Unchanged: the declaration order, edge and link ordering, cycle and diamond
rules, compiler argv spellings, and the selectors for
inspect/export/context/search. The workspace graph query is **still pending**.

New e2e test: `quarry_optional_child_manifest_and_entry_probes_fail_closed`
(argv recorder; build, check and analyze for every case).
- Accepted: an absent child manifest (one edge), a readable child manifest (its
  transitive edge plus `-lz -lm` links, in order), and an empty entry file.
- Rejected: a self-symlink child manifest (`ELOOP`, `errno 40`), a directory at
  the child manifest path (read failure), and a directory entry.
- Each rejection asserts a nonzero exit, empty stdout, no compiler launch, a
  `\x09`-escaped path in stderr with no raw tab, and a byte-identical sentinel
  `quarry-out`.

The test was confirmed to run, not skip: a deliberately wrong needle made it fail
with the real diagnostic.

Verification:
- `cargo fmt --all -- --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace`: all passed (e2e 392 passed, 0 failed).
  - That run includes the bare-manifest, complete-edge-group, transitive-chain,
    diamond and cycle regressions (42 `quarry_*` e2e tests pass).
- `./target/release/cave build quarry/quarry.cave -o quarry-bin`: succeeded
  (`wrote quarry-bin`, untracked artifact).

Not covered:
- `EACCES` (the tests may run as root).
- A child `read` failure other than `EISDIR`.
- A FIFO entry. Opening one blocks, as it did before this fix.

## A2 slice: direct manifest bindings separated from Quarry graph validation (2026-11-29)

`quarry/quarry.cave` now has a pure declaration step, `declare_deps` (plus
`entry_path` and `direct_bindings`), turning the `dep:` lines of an already-read
manifest into direct scoped edges `(entry src dir, alias, manifest_dir/root)` in
manifest order, with no dependency probe and no child-manifest read. `collect`
(the full validated graph walk) consumes the same step, then validates each edge
(module file, canonical identity, cycle, subtree) depth-first, so
build/check/analyze keep missing-dependency, cycle and transitive behavior. Empty
and duplicate aliases are now rejected by the declaration step, i.e. before any
dependency probe of that manifest (previously interleaved in line order).
Compiler handoff hardening: manifest-derived fields (edges, entry, `link:`
values) are rejected if they contain NUL or invalid UTF-8; every argv append in
the manifest-backed commands is checked (`pack`) and aborts before spawn; all
manifest-derived diagnostic text is written through `report_escaped`
(`\xNN`/`\\`, single line). Out of scope and untouched: `--context-module`,
selector validation, public API collection, schemas, precedence, grammar.

New e2e tests: `quarry_direct_declarations_do_not_probe_or_walk_dependencies`
(compiles quarry.cave with a driver main; non-default entry, missing root, FIFO
dependency with no writer, 20 s timeout), `quarry_manifest_commands_forward_complete_edge_groups_in_order`
(argv recorder, build/check/analyze, paths with spaces),
`quarry_rejects_invalid_manifest_argument_bytes_before_spawning`,
`quarry_escapes_control_characters_in_manifest_diagnostics`.

Verification run in this session (worktree, debug toolchain):
- `cargo fmt --all -- --check` — clean.
- `cargo clippy --workspace --all-targets -- -D warnings` — clean.
- `cargo test --workspace` — all passed (e2e: 383 passed, 0 failed).
- `cargo build --release -p cave-cli` — succeeded.
- `./target/release/cave build quarry/quarry.cave -o target/quarry-release-check`
  — succeeded (`wrote target/quarry-release-check`): Quarry fully compiled and
  linked natively with the release compiler. (Running the produced binary was
  not done by hand; the e2e suite exercises Quarry built with the debug compiler.)
- Revision: `quarry_manifest_commands_forward_complete_edge_groups_in_order` now
  also forwards `--json` (check), `--json --explain "E 0401" --budget 8000`
  (analyze) and a duplicated/transitive `link:` set (build: `--link -lz --link -lm
  -o …`, deduplicated, dependency-first), asserting they follow the edge groups.
  After the revision: `fmt --check` and `clippy -D warnings` clean; the 37
  `quarry_*` e2e tests pass. The full `cargo test --workspace` was last run
  before this test-only change (above) and was not re-run in this revision.

## A2 slice: bare Quarry manifest filenames resolve against the working directory (2026-11-29)

Quarry opened a slashless `--manifest quarry.manifest` relative to the working
directory but derived an empty manifest directory, so entry, dependency roots,
link inputs and `quarry-out` were joined as `/src/main.cave`, `/quarry-out`, etc.
Fix (root call site in `main` only; `dir_parent` unchanged): a nonempty operand
with no `/` now has manifest directory `.`. Slash-containing operands (relative,
`./`, absolute) keep their existing textual handling. A bare manifest is now
spelled identically to `./quarry.manifest`: entry `./src/main.cave`, edge source
`./app`, roots `./pkg a/src`, links `./native/adapter.c`, output `./quarry-out`.
A missing entry reports `entry file not found: ./src/main.cave` before any
compiler launch; `quarry-out` is untouched. Check/analyze stay read-only; build's
atomic publication and all NUL/UTF-8/graph validation are unchanged.

New e2e tests: `quarry_bare_and_dot_slash_manifests_forward_identical_argv`
(recorder; full argv for build/check/analyze, bare vs `./`, explicit and default
entry, dependency, relative link, forwarded flags),
`quarry_bare_manifest_builds_and_runs_default_entry_with_dep` (real build, run,
`quarry-out` beside the project), `quarry_bare_manifest_missing_entry_fails_before_compiler_launch`
(diagnostic, no recorder log, sentinel `quarry-out` byte-identical). Existing
absolute-path/different-cwd regressions retained and passing.

Verification: `cargo fmt --all -- --check` clean; `cargo clippy --workspace
--all-targets -- -D warnings` clean; `cargo test --workspace` all passed (e2e 391
passed, 0 failed); `./target/release/cave build quarry/quarry.cave -o quarry-bin`
succeeded (`wrote quarry-bin`; the artifact is untracked and could not be removed
here — delete it). Not covered: a manifest at the filesystem root (`/quarry.manifest`)
still yields an empty directory (pre-existing, out of scope).

## A2 slice: bare entry filenames establish the current directory as source root (2026-11-30)

Bedrock prerequisite `5ecdfc5942` for the suspended first-party module context
task. The shared compiler frontend (`frontend` in `crates/cave-cli/src/main.rs`,
used by `check`/`build`/`run`/`emit`/plain `analyze`) took the entry's source root
from `Path::parent()`, which is the EMPTY path for a bare `main.cave`. An empty
path cannot be canonicalized, so the entry registered no canonical identity
(ADR 0034), `--dep-edge . <alias> <root>` never matched its scoped key (ADR 0032),
and even a same-directory sibling failed with E0600 (`looked for lib.cave`).
Fix: an empty parent is now `.`; nonempty parents are unchanged. The entry path
itself is still reported as spelled (`bad.cave:…`, not `./bad.cave`). Build-loader
precedence (built-in → scoped edge → global `--dep` → sibling), duplicate-binding
handling and identity rules are unchanged. `resolve_module` and the legacy
`--inspect`/`--export`/`--context` dispatch were not touched: they return before
the frontend runs, so their source selection, exit status and JSON are
structurally unaffected. (Note, out of scope: `resolve_module` still derives its
caller key from the raw empty parent, so a legacy query with a bare entry does
not match a `--dep-edge .` binding — the first-party selector work must decide
whether to reconcile this; it was left as the adopted baseline here.)

New e2e test `modules_entry_path_spellings_share_source_root`: from the fixture's
`src/` working directory, `cave check` and `cave build` + native run for
`main.cave`, `./main.cave` and the absolute path; unscoped all load the sibling
(prints `11`), with a conflicting `--dep-edge . lib <dep>` all select the scoped
dependency (prints `22`); plus a bare-entry diagnostic keeps its spelling.
Verified to FAIL with the fix reverted (bare `main.cave` → E0600) and pass with it.

Verification: `cargo fmt --all -- --check` clean; `cargo clippy --workspace
--all-targets -- -D warnings` clean; `cargo test --workspace` all passed (e2e 393
passed, 0 failed; workspace total 546 passed). Existing module identity, scoped
dependency, `--inspect` and `--context` regressions pass unchanged.

Legacy-query baseline comparison (revision pass): a temporary cargo integration
harness ran `cave analyze` from a fixture `src/` directory over 5 entry spellings
(`main.cave`, `./main.cave`, absolute, a missing entry, an ill-typed `bad.cave`) ×
8 queries (`--inspect lib::value` / `nope::x`, each with and without `--json`;
`--context lib` with no budget, `--budget 200`, `--budget 1`; `--context nope`) × 4
scopes (none, `--dep-edge . lib <dep>`, `--dep-edge <abs src> lib <dep>`,
`--dep lib=<dep>`) = 160 cases, recording exit status, stdout and stderr. It was
run once against the fixed build and once against a baseline build of the same
tree with ONLY the source-root hunk reverted (the new spelling regression fails on
that baseline, confirming it is the pre-fix behavior). Result: the two transcripts
are byte-identical (160 cases; 142 exit 0, 18 exit 2; sha256
`c1ab2d59…f52e7`). E.g. `analyze ./main.cave --context lib --budget 200
--dep-edge . lib <dep>` exits 2 with "`--budget` 200 is too small for a context
bundle of `lib`; the minimum response is 527 bytes…" in both. Limitation: the
baseline is the current tree minus the fix, not a build of checkpoint
`d8261f504ab66a0258a0898943f88912509fad0c` itself — the worktree's git directory
was not reachable from this session, so the checkpoint could not be checked out
or diffed. This is equivalent only if this slice's sole `main.rs` change is that
hunk (Bedrock can confirm with `git diff d8261f5 -- crates/cave-cli/src/main.rs`).
Running built binaries outside `cargo` was also not permitted, hence the harness.
Cleanup needed (deletion was not permitted here): the emptied scratch file
`crates/cave-cli/tests/zz_legacy_cmp_tmp.rs`, `target/legacy-base-tgt/`, and the
gitignored `target/legacy-cmp/` transcripts/fixtures.

Pending: the separate first-party `--context-module` selector (its schema and
Quarry forwarding) — now unblocked, to start after this slice is accepted.

## A3 slice: opt-in IPv4 listener `net::listen_ipv4` (2026-11-30)

New `std::net` entry point `listen_ipv4(address: &str, port: i32, backlog: i32)
-> i32` (`cave_net_listen_ipv4` in `std/net_shim.c`, ADR 0049 binding; borrowed
`&str` lowers to `const uint8_t *, size_t` per ADR 0025). Contract:

- **Address syntax**: strict numeric dotted-decimal IPv4 only, parsed by libc
  `inet_pton(AF_INET)`. The whole length-delimited buffer is validated first
  (1..15 bytes, no NUL byte), then copied into a 16-byte local buffer and
  NUL-terminated; the Cave pointer is not used after the copy nor retained. No
  hostname/DNS, no IPv6.
- **Wildcard exposure**: only the explicit literal `0.0.0.0` selects
  `INADDR_ANY`, exposing the listener on every IPv4 interface. It is never a
  default and never an error fallback; there is no default address at all.
- **Arguments**: `port` must be 0..65535 (checked before narrowing to
  `uint16_t`; 0 = ephemeral, recovered with `local_port`); `backlog` >= 0.
  Invalid input returns `-EINVAL` before any socket is opened.
- **Errors / ownership**: socket/bind/listen failures return `-errno`; a failed
  bind or listen closes the new descriptor, preserving the original errno across
  `close`. The descriptor is handed over only after `listen` succeeds; the
  caller then owns it (`accept`, `close`).
- **Preserved**: `listen_loopback` keeps its symbol, signature, 127.0.0.1 binding
  and (unvalidated) argument behavior; it and `listen_ipv4` now share one static
  setup helper (`cave_net_listen_inet`) that is the former loopback body with the
  address parameterized. Granite, Magma, the dashboard and all clients still
  call `listen_loopback`/`connect_*` unchanged. The shim stays conditionally
  injected and libc-only (no new `-l`, no new dependency).

New standalone test target `crates/cave-cli/tests/net_listen.rs` (5 tests; native
programs built by the `cave` CLI, with a test-only `--link` C fixture using
`getsockname` and an `fcntl` descriptor count):
`listen_ipv4_binds_exact_address_and_accepts` (explicit `127.0.0.1` → bound
0x7f000001 on a nonzero ephemeral port; a local `connect_loopback` client is
accepted and 4 bytes round-trip; `0.0.0.0` → bound 0 and accepts a loopback
client; legacy `listen_loopback(0, 4)` → bound 0x7f000001);
`listen_ipv4_rejects_invalid_input_without_leaking` (22 cases × 25 rounds all
`-22`: empty, `127.0.0`, `256.0.0.1`, `1.2.3.4.5`, leading/trailing space,
`-1.0.0.1`, 16-byte and 70-byte oversized, trailing/middle/only NUL, `localhost`,
`::1`, `fe80::1`, ports -1/65536/2147483647/-2147483647/70000, backlog -1; open
descriptor count unchanged; a later valid bind with backlog 0 succeeds);
`listen_ipv4_bind_failures_return_errno_and_close` (occupied port via
`127.0.0.1` and via `0.0.0.0` → `-EADDRINUSE`, non-local `192.0.2.1` →
`-EADDRNOTAVAIL`, 20 rounds, no descriptor leak; after closing the holder the same
port binds again); `listen_ipv4_socket_and_listen_failures_return_errno`
(interposed libc test doubles: `listen` → `-EOPNOTSUPP` ×20 with no leak, i.e.
the bound descriptor was closed; `socket` → `-EMFILE` ×20);
`listen_ipv4_uses_header_checked_libc_only_shim` (`--emit-c` carries the shim with
real socket/`arpa/inet.h` headers, `inet_pton` parsing and the loopback path).

Verification (this machine): `cargo test -p cave-cli --test net_listen` 5 passed;
`cargo test -p cave-cli --test e2e -- granite_ magma_` 20 passed (all Granite
loopback HTTP/keep-alive/echo/TLS and both Magma readiness regressions);
`cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D
warnings` clean; `cargo test --workspace` all passed (e2e 393, net_listen 5,
sqlite_columns 6, ir 55, adversarial 42, sema 23, syntax 21, others), no
environmental skips (a C compiler and libsqlite3 were present). Limitations: tests
check descriptor counts only in-process and do not run under sanitizers; the
wildcard listener test binds `0.0.0.0` on an ephemeral port for milliseconds and
is reached only by a loopback client. No IPv6/DNS listener, socket options, or
Granite/Magma flag is added; no production or public-exposure claim.

## A3 slice: Quartz JSON string and HTML text output escaping (2026-11-30)

This is an experimental A3 building block. `packages/quartz/src/quartz.cave` gains
two additive, Cave-native appenders. Both use only `len`, `push`, and checked
indexing; nothing changes in the compiler, std, FFI, or dependencies.

- `append_json_string(out: &mut bytes, text: &str)` appends one quoted JSON string
  token. It escapes `"` and `\`, and every byte U+0000..U+001F: `\b` `\t` `\n`
  `\f` `\r` for those five, and lowercase `\u00xx` for the rest, including NUL. All
  other bytes are copied unchanged. Empty text appends `""`. The call appends at
  most `2 + 6n` bytes.
- `append_html_text(out: &mut bytes, text: &str)` escapes text for an ordinary
  HTML text node. It maps `& < > " '` to `&amp; &lt; &gt; &quot; &#39;` and NUL to
  U+FFFD. All other bytes are copied unchanged. Empty text appends nothing. The
  call appends at most `6n` bytes.

Both functions append after the caller's existing bytes through one exclusive
borrow, scan the text once in order, and treat NUL as data. They enforce no size
limit of their own; the caller bounds the input and the response. This is a
documented caller precondition. The input byte count and the worst-case final
output length (`len(out) + 2 + 6n` for JSON, `len(out) + 6n` for HTML) must be at
most `i32::MAX`, because `len` returns `i32` (ADR 0013). A review found that the
native backend narrows a larger stored length to `i32`. A string of 2^31 bytes is
then skipped silently: JSON appends only `""` and HTML appends nothing. The
appenders cannot detect this. The narrowing predates this slice and is not changed
here. Within the bounds, growth uses ordinary sequence growth, so allocation or
capacity failure is the existing ADR 0013 trap (exit 134).
The functions are documented for standalone JSON and ordinary text nodes only. They
do not cover attributes, URLs, scripts, styles, comments, or inline JSON in HTML.
The Quartz reader is unchanged: its API, error codes, depth limit, and
escaped-top-level-key policy (ADRs 0058/0059) are preserved. The README documents
the signatures, encoding rules, contexts, and limits, with an example that wraps
escaped dynamic text in trusted literals.

The new test target is `crates/cave-cli/tests/quartz_output.rs`, with 7 tests. Each
test builds a consumer through `cave build --dep quartz=<packages/quartz/src>`,
writes the buffer with `fs::write_all`, and compares exact bytes against
independently written expectations:

- `json_string_empty_ordinary_multibyte_quotes_backslashes`
- `json_string_escapes_every_control_byte_including_nul`: covers all 32 bytes from
  a hand-written table, plus embedded NUL, then decodes the output back to the input.
- `html_text_metacharacters_entities_nul_and_multibyte`: includes entity-like input,
  which is escaped again.
- `composed_json_object_and_html_fragment_exact_bytes`
- `repeated_appends_preserve_prefix_across_growth`: 400 alternating appends, more
  than 16 KB of output.
- `growth_fixture_is_sanitizer_clean_under_both_placements`: ASan+UBSan with
  `-fno-sanitize-recover=undefined` and leak detection, under both `heap` and
  `data-stack-all` placement.
- `appenders_require_validated_str_input`: passing `&bytes` as the text argument
  is a compile error.

A mutation check, changing the hex digits to uppercase, failed 3 of the 7 tests;
the mutation was reverted.

Verification (this machine):

- `cargo test -p cave-cli --test quartz_output`: 7 passed. A `--nocapture` run
  printed no skip messages, so the sanitizer runs did execute.
- `cargo test -p cave-cli --test e2e tui_quartz_reader_structural_cases`: 1 passed.
- `cargo fmt --all -- --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace`: all passed (e2e 393, net_listen 5, quartz_output 7,
  sqlite_columns 6, ir 55, adversarial 42, sema 23, syntax 21, and the remaining
  targets).

Limitations:

- No encoders exist yet for attribute, URL, script, style, or comment contexts.
- There is no template engine and no structured JSON serializer.
- There is no fallible (non-trapping) growth.
- The appenders are not yet wired into Granite or any application.
- Inputs over `i32::MAX` bytes are excluded only by a documented precondition. The
  pre-existing native narrowing of sequence lengths to `i32` is not fixed here.
  That is a separate compiler and runtime follow-up: trap or reject in `push` or
  `to_str` at `i32::MAX`.

## Last verified checks (2026-11-26, dev machine: Gentoo, rustc 1.93, gcc 16.2, clang 23.1)

- `cargo fmt --all -- --check` — clean.
- `cargo clippy --workspace --all-targets -- -D warnings` — clean.
- `cargo test --workspace` — 513 passed, 0 failed (the Cave Fetch, maillog, dashboard,
  Granite, echo, and TUI tests gate on libcurl/python3/openssl/libsqlite3/a C compiler
  — the TUI tests run the app under a Python pseudo-terminal, and the viewer now links
  libcurl via Fetch — and skip cleanly when absent).
- Direct-local folding vs the reference interpreter: nine folding-shaped programs
  (plus a data-stack sequence case) agree with the interpreter under both gcc and
  clang at `-O2`, with and without direct-local inlining.
- Mutable reborrowing (ADR 0036): acceptance and ownership-rule regressions pass;
  the Quarry local-dependency build tests pass with the reborrow-based `push_arg`
  helper; the reborrow programs and a sanitized Quarry building the committed
  chain are ASan/UBSan/LSan-clean under both placements.
- `bench/sanitizer_sweep.sh` — the whole `docs/ai/examples` corpus is
  ASan/UBSan/LSan-clean through the new default emitter under both placements.
- Heap and data-stack builds of the sequence corpus produce identical output and
  run clean under `-fsanitize=address,undefined` + LeakSanitizer.
- `bench/sanitizer_sweep.sh` — the whole `docs/ai/examples` corpus (incl.
  `stdlib.cave`, which exercises `?` with a live owning local) is ASan/UBSan/LSan
  clean under both the heap and data-stack placements.
- `bench/alloc_compare.sh` reports real allocator-call counts for both backings.
- `cave run examples/{hello,fib,widths,aggregates,references}.cave` — expected
  output, exit 0.
- A reference program compiled with `-fsanitize=address,undefined` runs clean.
- The reference interpreter and the compiled-C executable agree (output + exit)
  across the differential corpus.

## Known limitations (by design for the current subset)

- Owning values include `[T]`/`str`, owning enums and `File` (ADR 0028,
  close-on-drop). Structs with owning fields are move-only: whole-value moves
  transfer ownership (reuse is `E0500`), and drop releases their fields; partial
  field moves remain unsupported. Owning fixed-array elements are rejected
  (`E0506`). Dynamic sequences support permitted owning elements, including
  owning structs and nested buffers; push moves them, and drop releases live
  elements. Element borrows loan the whole sequence, preventing conflicting
  growth or moves. Move-only enums are rejected as direct struct fields, and
  `File`, move-only enum and reference sequence elements remain rejected. See
  [ADR 0038](adr/0038-owning-struct-fields.md),
  [ADR 0039](adr/0039-owning-sequence-elements.md),
  [ADR 0041](adr/0041-nested-owning-buffer-elements.md), and the
  [regressions](../crates/cave-cli/tests/e2e.rs) for moves, arrays and sequences.
- References and reborrows are lexical (not NLL) and nonescaping; bindings are
  `let`-only, with no reference returns (`E0412`) or references in aggregates.
  Conflicting loans are rejected (`E0401`), mutation while borrowed is `E0402`,
  and use of the original during an exclusive reborrow is `E0403`. See
  [ADR 0036](adr/0036-mutable-reborrowing.md) and its
  [reborrow regressions](../crates/cave-cli/tests/e2e.rs).
- Read-only byte slices `base[start:end]` produce `&[u8]` with a shared owner
  loan. Half-open bounds are checked and invalid ranges trap; slice parameters
  are call-scoped, and slices cannot be returned (`E0412`) or stored. A byte
  slice cannot satisfy a foreign `&str` parameter. Mutable, `str`, and non-`u8`
  slices remain unsupported. See [ADR 0037](adr/0037-read-only-byte-slices.md), the
  [compact guide](ai/language-reference.md#read-only-byte-slices-adr-0037), and
  [slice regressions](../crates/cave-cli/tests/e2e.rs).
- No `for`, no floats, no automatic prelude (so `std::Option`/`Result` must be
  imported explicitly). Enums and functions can be generic (ADR 0019) and enum
  payloads may be owning (ADR 0022), but `match` is a statement only (no match
  expressions or wildcards), owning enums cannot be struct fields or fixed-array
  elements, and
  generics have no trait/where bounds (type arguments may be move-only for both
  enums and functions, ADR 0022/0023).
- C FFI (ADR 0024/0025/0026): `extern "C"` calls with fixed-width integer
  (`i32`/`i64`/`u8`) arguments/returns and borrowed **byte-buffer** parameters
  (`&bytes`/`&str`/`&mut bytes`, passed as pointer+length); an optional
  `= "symbol"` link-name clause; and libc access via header-checked `cave_*`
  shims (Cave emits no bare libc prototype). The FFI requires an LP64 target
  (statically asserted). The `fs` module has descriptor integer ops,
  `read`/`write` over descriptors, `open`/`try_open` by path, `create_new`
  (exclusive create), a typed `FsError` (`InteriorNul`/`Os(errno)`), and an
  owning move-only `File` handle (`open_file`/`create_file`/`read_file`/
  `write_file`/`close`/`into_fd`, close-on-drop; the primitive intrinsics are
  `fs`-only), and `realpath` (symlink-resolving path canonicalization, ADR 0033).
  The `fs::fd` descriptor escape hatch was removed (ADR 0029) — the
  copyable descriptor outlived the borrow. No foreign *buffer* ownership (allocator pairing), `open`
  creation flags/modes beyond read-only / exclusive-write, non-`u8` buffers,
  mutable or string slice views, `bool`/struct/enum marshalling, callbacks, varargs, or symbolic
  `errno` yet.
- Explicit integer conversions `expr as T` among `u8`/`i32`/`i64` (ADR 0029,
  value-preserving or trapping); `i32`/`i64`/`u8` still never mix **implicitly**.
  No `bool`↔int or other casts, and no `From`/`Into` conversions yet.
- Most-negative integer literal: not directly writable in 0.1.0-beta.1 (use `-MAX - 1`); written directly from the next beta (ADR 0229).
  (Lifted on branch `dev/int-min-literals`, ADR 0229, proposed.)
- Arithmetic wraps (no checked/trapping mode yet).
- Aggregates: owning structs are move-only; no partial init; no aggregate `==`; projections only
  on places (not arbitrary rvalues); layout is the C backend's, not a stable ABI.
- Dynamic-index borrows conservatively overlap (no index-range reasoning yet).

## Next actionable tasks — M3 (data stacks)

The detailed plan is in `docs/adr/0010-m3-plan.md`. Status:

- **M3.0** ownership/moves/destruction/initialization model — **done**.
- **M3.2** owning dynamic sequence `[T]`, heap-backed baseline, drop
  elaboration, `may_invalidate` — **done**.
- **M3 data-stack backing** (ADR 0014): function-scoped bump-arena frames,
  static placement selection, in-place/relocate growth, `bench/` harness —
  **done**.
- **M3.3a** `u8` scalar + `bytes` (alias for `[u8]`, raw byte buffers reusing
  the sequence machinery and both placements) — **done** (ADR 0015).
- **M3.3c** `str` UTF-8 owning type (distinct type, same storage as `bytes`,
  byte-indexed, not growable/assignable), `is_utf8` (non-trapping bool), `to_str`
  (validate-or-trap move), `to_bytes` (move); one shared UTF-8 validator (C +
  interpreter) rejecting invalid continuations, overlong, surrogate, >U+10FFFF,
  and truncated sequences — **done**.
- **M3.3b** string literals `"..."` → owning `str`: lexer decoding with
  `\n \t \r \0 \\ \" \xHH` escapes, compile-time UTF-8 validation (E0006),
  unterminated (E0004) / bad-escape (E0005) diagnostics, heap-materialized via a
  `ConstStr` IR op (static-storage path documented as future) — **done**.
- **M3.3d** whole-buffer views `&bytes`/`&str`: these are ordinary Cave
  references (no new backend code) — `len`/indexing work through them and the
  borrow checker rejects growth while a view is live (E0402), so a view never
  dangles. **M3.3 complete.**
- **M3.3e read-only byte slices (ADR 0037)**: a first-class `(ptr, len)` view
  over a half-open range `base[start:end]` of a `bytes`/`[u8]` buffer. Checked
  (`0 <= start <= end <= len`, empty allowed), trapping identically in the
  interpreter and native backend. Forming a slice takes a **shared loan** on the
  owner (new `SliceNew` IR instr, modeled like `&buf`), so the owner cannot be
  mutated (E0402) or moved while the slice is live; `len(s)`/`s[i]` work on a
  slice, an ordinary Cave function can take a written **`&[u8]`** slice parameter
  (distinct from the whole-buffer `&bytes`; call-scoped, can't be returned), and a
  slice passes where an `extern "C"` function takes a read **`&bytes`** buffer —
  both are `(ptr, len)` (ADR 0025) — but **not** a foreign `&str` (a slice has no
  UTF-8 guarantee). `fs::write_all` now advances a slice through the buffer with
  no per-pass copy, and Quarry matches a manifest `dep` key directly from a slice.
  Acceptance: a native fixture accepting 3 bytes/call delivers the complete output
  in order and stops on zero progress or error. Deferred: mutable slices, `str`
  slicing, non-`u8` slices.
- **M3.3f owning fields in structs (ADR 0038)**: a struct may own `[T]`/`str`/
  `File` fields (and nested owning structs/enums); it becomes move-only and
  needs-drop iff any field is. Construction moves each owning field in; a
  whole-struct move transfers every field (use-after-move `E0500`); a generated
  `cave_drop_<struct>` drops each field exactly once on scope exit; replacing an
  initialized struct drops the previous value (ADR 0011). Quarry parses a
  `dep:alias=root` value into one owning `Dep { alias, root }` struct. **Still
  restricted**: owning array elements (`E0506`) and partial field moves (deferred,
  so the first slice has one clear rule). Verified: move/drop/replace, no leak /
  no double-free, interpreter/native parity, ASan/UBSan/LSan clean under both
  placements.
- **M3.3g owning sequence elements (ADR 0039)**: a sequence `[T]` may hold owning
  (move-only struct/enum) elements. `push` moves the element in (reuse `E0500`);
  the sequence's drop drops each element exactly once; growth (realloc/relocate)
  preserves every element's ownership. `&s[i]`/`&mut s[i]` (new `SeqElemRef` IR
  instr) borrows an element and loans the whole sequence, so growth while an
  element ref is live is `E0402`. Quarry collects parsed `dep` records into an
  owning `[Dep]` for duplicate detection (replacing a packed `seen` buffer), and
  its whole **manifest-to-graph** path is an owning `[Edge]` sequence built in
  place: `collect` pushes each resolved edge (`{from, alias, root}`) and recurses
  into the *same* accumulator through a reborrow (`&mut *edges`), so the entire
  transitive subtree accumulates without a packed edge buffer or any element
  removal (merging two sequences would need removal by value, still deferred).
  Only argv packing at the `proc::spawn_wait` boundary keeps the byte form its
  API requires. Dependency order and all diagnostics are preserved; direct,
  transitive, diamond, and cycle builds pass, including a sanitized build of the
  transitive chain and the two-dependency example (ASan+UBSan+LSan clean).
  **Deferred**: removal by value / element replacement (`E0315`), partial field
  moves, nested owning-buffer elements. Verified: push-with-growth, inspection by
  reference, drop (no leak / no double-free) under both placements, interpreter/
  native parity.
- **M3.3h `pop` from an owning sequence (ADR 0040)**: `pop(s)` removes and moves
  out the **last** element, yielding `std::Option<T>` (`Some(last)` or `None` if
  empty). A non-empty pop shrinks `len` by one and moves `data[len]` out (shallow
  copy = move), so the sequence's destructor no longer owns it and the popped
  value is the caller's to drop. New `SeqPop` IR instruction; `pop` needs a `var`
  sequence and is a write for the borrow checker, so pop-while-element-borrowed is
  `E0402`. Result `std::Option<T>` must be in scope (`use std::Option`); an owning
  result discarded is `E0509`. End removal is the first removal rule (no hole).
  **Deferred**: indexed removal / replacement (`E0315`), partial field moves,
  nested owning-buffer elements. Verified with `[Dep]`: grow (realloc) → pop →
  inspect the popped record after the sequence's scope ends; remaining + popped
  each dropped exactly once (ASan+UBSan+LeakSanitizer, both placements); empty pop
  `None`; reverse-order repeated pops; pop-while-borrowed `E0402`; interpreter/
  native parity. `cave analyze --memory`: the sequence is eligible for the data
  stack but cost-model-placed on the heap.
- **M3.3i nested owning-buffer elements (ADR 0041)**: a sequence `[T]` may now
  hold an owning **buffer** element — `str`, `bytes`, or a nested sequence `[U]`
  (`[bytes]`, `[str]`, `[[i32]]`). Rules are ADR 0039's: `push` moves the inner
  buffer in; the outer drop drops every inner buffer then frees its own backing;
  growth copies each element header (a move), preserving every inner buffer; an
  element is inspected by reference (`&s[i]`); `pop` moves one out so it outlives
  the outer sequence. A reference element is `E0407`; a `File` element and
  move-only enum element are `E0506` (deferred). The change was a dedicated
  sequence-element resolution context (`SeqElem`) distinct from a fixed-array
  element (which stays copyable, ADR 0022); the IR/interpreter/checkers/backend
  already handled a `Ty::Seq` element uniformly (drop fns are emitted inner-first).
  **Placement**: an inner buffer pushed into a sequence escapes its frame, so the
  escape analysis keeps it on the **heap** (no change). Quarry's cycle detection
  now uses **typed storage** — the ancestor path is a pair of `[bytes]` stacks
  (canonical roots and aliases), each recursion pushing then popping (ADR 0040),
  replacing two packed NUL buffers; the reported alias chain is unchanged.
  Verified: `[bytes]` push/grow/pop/drop leak- and double-free-clean
  (ASan+UBSan+Leak, both placements), interpreter/native parity, `[[i32]]` runs,
  `[File]`/`&`-element rejected, and the ordinary/alternate-alias/symlink cycle
  cases report the correct chain and are sanitizer-clean (plus a clean successful
  transitive build with balanced push/pop).
- **M3.3j owning sequence element replacement (ADR 0042)**: `s[i] = v` on a
  sequence of owning elements **drops the old element and moves `v` in**
  (drop-and-replace, ADR 0011). Replacement leaves every slot initialized (no
  hole), so it needs no new move rule. Index and RHS are evaluated once, the index
  is bounds-checked, then the old element is dropped and the new stored (old
  dropped only when the replacement is ready); an out-of-bounds index **traps**
  before any drop. An owning RHS is moved (reuse `E0500`); replace-while-borrowed
  is `E0402`; compound `s[i] += v` stays unsupported. No new IR — the existing
  `SeqSet` carries it; the C backend emits `cave_drop_<elem>` before the store for
  a needs-drop element, and the interpreter drops the old value by overwriting.
  **Deferred**: indexed moves, partial field moves, compound element assignment,
  `[File]`. Verified with `[bytes]`/`[Dep]`: repeated replacement (interpreter/
  native parity), `[Dep]` replacement freeing the old struct's buffers exactly
  once (ASan+UBSan+Leak, both placements), out-of-bounds trap in both backends,
  RHS use-after-move `E0500`, replace-while-borrowed `E0402`. **Evaluation order
  is pinned**: index and RHS are evaluated once, and the RHS (with any side
  effect) runs **before** the index bounds check, so `s[i] = rhs()` runs `rhs()`
  even for an invalid `i`, then traps — the same order as copyable indexed
  assignment and an out-of-bounds read, verified identical in both backends by a
  regression with an observable (printing) RHS.
- **M3.4** nested-scope reclamation (ADR 0016): a **reclamation checkpoint at
  each drop point** returns a data-stack buffer's space to the frame when it is
  the top-most allocation — a cursor move, never a free, so unrelated live
  buffers are untouched. Driven by the drop-elaboration pass, so values moved
  into an enclosing scope are never reclaimed early, and **loop-body temporaries
  reclaim every iteration** (bounded memory: a 2000-iteration temporary loop
  makes 4 allocator calls data-stack vs 4000 heap). Five lifetimes kept distinct
  (lexical / ownership / reference / frame / backing). Relocated-temporary
  intermediates still reclaim only at teardown (documented limitation) —
  **done**.
- **M3.5** comprehensive adversarial verification: 36 adversarial malformed-IR
  tests (ownership/move/drop, references/provenance, placement, seq/str/UTF-8
  ops, ConstStr), interpreter-vs-C differential execution, and a reproducible
  `bench/sanitizer_sweep.sh` running the whole example corpus under
  ASan+UBSan+LeakSanitizer for **both** placements (all clean) — **done**.
- **M3.6** reproducible heap-vs-data-stack measurements (`bench/`, real
  allocator-call/byte counts, with workloads where each strategy wins) — **done**.

**M3 is complete.** A recoverable `Result`-based conversion and a scope-entry
reclamation watermark are documented future work (M5 / a later refinement).
- **M3.4** nested-scope frames, recursion, caller-provided return storage, and
  ownership transfer across frames.
- **M3.5** complete the storage-invalidation adversarial suite (beyond the
  current `may_invalidate` baseline), incl. malformed placement.
- **M3.6** fuller comparative benchmarks (bytes reserved/copied, time, RSS) and
  vs. Rust/C/Goose (no fabricated numbers); memory analysis; AI docs; then tag
  M3 and produce the architecture review before M4's adaptive planner.

## Next actionable tasks — M5 (language generality)

- **Modules (ADR 0017)** — done.
- **Tagged unions (ADR 0018)** — done: variants with/without payloads,
  enum-qualified construction, exhaustive `match` statement, cross-module public
  enum verified through the interpreter and the C backend.
- **Generics (ADR 0019)** — done: generic `enum`/`fn`, applied types, turbofish,
  inference, monomorphization; `Option<T>`/`Result<T, E>` are library enums.
- **Standard-library prelude + `?` (ADR 0020/0021)** — done: `Option`/`Result`
  as a built-in `std` module (explicit imports), cross-module nominal identity,
  and `?` propagation on **both** `Result` and `Option` with exactly-once drop of
  owning locals on the early-return path, verified through the interpreter and
  the C backend.
- **Move-only enum payloads (ADR 0022)** — done: owning `Option<str>`/
  `Option<[i32]>`/`Result<str, _>` payloads, move-on-construction, consuming
  `match`/`?`, active-payload drop; verified through the interpreter and the C
  backend (sanitizer-clean).
- **Move-only generic function type arguments (ADR 0023)** — done: a generic
  function may be instantiated at an owning type (`identity<str>`,
  `identity<Option<str>>`); the existing copy/move/drop rules apply per
  monomorphized instance, verified through the interpreter and the C backend
  (sanitizer-clean, both placements).
- **C FFI, first slice (ADR 0024)** — done: `extern "C"` integer calls, `--link`
  passthrough, foreign-call IR/backend, interpreter refusal, and the built-in
  `fs` libc wrapper; verified native (sanitizer-clean) with diagnostics.
- **C FFI, borrowed-buffer slice (ADR 0025)** — done: borrowed byte-buffer
  parameters (`&bytes`/`&str`/`&mut bytes` → pointer+length), borrow-checked
  (conflict `E0401`), LP64 target guarantee, and `fs::read`/`fs::write` over
  descriptors; verified native (sanitizer-clean, both placements, incl. empty
  buffers and a round-trip) with the conflict/`&mut str` rejections.
- **C FFI, owning file handles (ADR 0028)** — done: a move-only, needs-drop
  built-in `File` (close-on-drop, exactly once, no retry), `open_file`/
  `create_file -> Result<File, FsError>`, borrow-I/O `read_file`/`write_file`,
  explicit `into_fd` transfer, `close`, and the documented `fd` escape hatch,
  with the primitive intrinsics gated to `fs`; reusing the existing
  move/drop/owning-enum machinery; verified native (create→write→close→reopen→
  read, `?`-move, early-return cleanup, `E0500`/`E0506`, `into_fd`, gating), with
  a weak-symbol counting fixture proving exactly-once, sanitizer-clean both
  placements. Followed by the **manifest checkpoint** (above) identifying
  explicit integer conversions as the next Quarry blocker.
- **C FFI, open-by-path + header-checked shims (ADR 0026)** — done:
  `fs::open(path: &str)` (read-only; interior-NUL rejected in Cave with `-2`,
  NUL-terminated buffer borrowed for the call), the `extern` link-name clause
  `= "symbol"`, and all `fs` libc access routed through the embedded
  header-checked `cave_fs_*` shim; verified native (open/read/close a fixture,
  missing-file `-1`, interior-NUL `-2`, sanitizer-clean under both placements).
- **C FFI, typed fs errors + exclusive create (ADR 0027)** — done: `FsError`
  (`InteriorNul`/`Os(errno)`), `fs::try_open`/`fs::create_new` returning
  `Result<i32, FsError>` (errno captured in the shim, sign-encoded in one `i32`
  return), exclusive create leaving an existing file intact, and documented
  descriptor ownership; verified native (create/write/reopen/read round trip,
  `EEXIST` survival, `ENOENT`, interior-NUL, sanitizer-clean both placements).
- **Explicit integer conversions (ADR 0029)** — done: `expr as T` among
  `u8`/`i32`/`i64`, value-preserving or trapping, implicit mixing still disabled,
  E0714 for a non-integer operand/target; verified interpreter-vs-C across
  boundaries and traps, with the manifest reader using it (read-count narrowing,
  byte widening). The manifest checkpoint's identified blocker is cleared.
- **Byte comparison + descriptor-write helpers** — done: `std::bytes_eq` (exact
  borrowed-byte match) and `fs::write_all` (short-write-safe descriptor write);
  the manifest reader matches keys exactly and reports malformed input on stderr.
- **Process execution (ADR 0030)** — done: `proc::spawn_wait` (synchronous
  `posix_spawn` + `waitpid`, inherits the standard streams, packed-buffer argv,
  typed `ProcResult`); a Cave driver builds an app with a local `--dep` and runs
  the result. The local-dependency-build blocker is cleared for the compiler
  invocation itself.
- **Command-line arguments (ADR 0031)** — done: the `args` module
  (`count`/`get`), `main` argv capture, and the UTF-8 policy for argument paths.
- **Quarry CLI vertical slice** — done: `quarry/quarry.cave`, the first
  Cave-native local build, driven by `quarry build --compiler <path>
  --manifest <path>` (manifest → resolve relative to the manifest dir →
  `cave build --dep` via `proc::spawn_wait`), verified from a different working
  directory with spaced paths, the missing-dep-root/compiler-failure/usage/
  non-UTF-8 error paths, and the actual build path under sanitizers.
- **Quarry conventional layout** — done: a manifest that omits `entry` uses
  `src/main.cave` (no directory scan — Cave resolves package modules from the
  entry's source root); explicit `entry` overrides; a missing entry reports its
  resolved path. A committed one-dependency example (`quarry/example/`).
- **Quarry multiple dependencies** — done: repeatable `dep:alias=root`, duplicate
  aliases rejected before the compiler runs, one `--dep` emitted per entry (the
  compiler preserves all bindings). A committed two-dependency example
  (`quarry/example-multi/`, one dep root path with a space); duplicate-alias and
  missing-second-root cases covered. Dependency roots stay explicit; transitive
  resolution deferred.
- **Atomic `build -o` output** — done: `cave build -o` links inside an
  **exclusively-created** temporary directory beside the target (reserved, not a
  bare candidate name) and renames the executable over the target only on
  success, so a failed build (including a **linker failure**) preserves any
  existing output byte-for-byte and a failed first build publishes nothing; a
  failed rename is reported distinctly and the temp directory is cleaned up.
  Quarry inherits the guarantee.
- **Next slices** — **directory enumeration** (`opendir`/`readdir`) is deferred
  until a concrete feature (e.g. discovering multiple build targets) needs a
  directory listing. Candidates:
  mutable, `str` and non-`u8` slices, reference returns, partial field moves,
  owning fixed-array elements, a foreign-*buffer*-ownership FFI slice (allocator
  pairing), `open` creation flags/modes and symbolic `errno`, an automatic
  prelude (implicit `use std::{Option, Result}`), `From`-style error conversion,
  and trait/where bounds, each separate. Read-only byte slices and lexical
  reborrowing are complete; see the limitations above for their restrictions.
- Deferred until a real package needs them: nested module paths, glob imports,
  `pub use` re-exports.

## Blockers

None.

## A2 slice: opt-in `fs` stdout write-failure reporting (2026-11-30)

- Added to the header-checked `fs` shim (`std/fs_shim.c`, `std/fs.cave`):
  `fs::write_status(fd, &bytes) -> i64` (byte count or `-errno`, e.g. `-32`
  EPIPE, `-27` EFBIG) and `fs::ignore_write_signals() -> i32` (ignores SIGPIPE
  and SIGXFSZ process-wide; idempotent; returns 0). Both are opt-in; `fs::write`,
  `fs::write_all` and every existing caller are unchanged, and nothing calls the
  new functions implicitly, so build/check/analyze behavior is untouched.
- Tests (`crates/cave-cli/tests/e2e.rs`): `fs_write_status_reports_errno_and_signals_are_opt_in`,
  `fs_ignore_write_signals_turns_closed_pipe_into_epipe` (opt-in yields -EPIPE and
  survives; default keeps SIGPIPE, exit 141) and
  `fs_ignore_write_signals_turns_file_size_limit_into_efbig` (`ulimit -f 1`, regular
  file: opt-in yields -EFBIG and survives; default is killed by SIGXFSZ, 153).
- Revision: the shim now installs both dispositions with `sigaction` and returns
  `-errno` if either fails (previously the results were discarded and 0 returned);
  the failure path is not natively tested (needs a seccomp-restricted child).
- Verified: `cargo test -p cave-cli --test e2e fs_` (18 pass), `cargo fmt --check`.
  Full clippy/workspace run left to Bedrock gates. Quarry adoption is a follow-up.

## A2 slice: Quarry basename-manifest resolution — retired as already satisfied (2026-11-30)

Objective ("resolve the parent of a basename manifest against the working
directory before joining entry and dependency roots") is already implemented in
`quarry/quarry.cave` (`main` build path: a nonempty, slashless manifest operand
gets manifest directory `.` before `entry_path`/`declare_deps`/`add_link` join
against it). No code change was made. Evidence: e2e
`quarry_bare_and_dot_slash_manifests_forward_identical_argv` (explicit
`entry:app/main.cave`, default entry, dep and link roots; `quarry.manifest` vs
`./quarry.manifest` forward identical argv for build/check/analyze),
`quarry_bare_manifest_builds_and_runs_default_entry_with_dep` and
`quarry_bare_manifest_missing_entry_fails_before_compiler_launch` —
`cargo test -p cave-cli --test e2e quarry_bare`: 3 passed, 0 failed.
Still out of scope (pre-existing): a manifest at the filesystem root.

## A2 slice: `quarry graph --manifest <path>` dependency-graph JSON (2026-12-01)

- `quarry/quarry.cave`: new read-only `graph` subcommand. It runs the existing
  `collect` resolver (same probes, cycle/diamond rules, diagnostics) and, before
  any compiler argv is built or process spawned, writes one JSON document
  (`schema_version` 1, `kind` `dependency-graph`, `entry`, `source_dir`, `edges`
  of `{from, alias, to}`) to stdout via checked `fs::write_all`. Edges are the
  exact `--dep-edge` tuples in resolver order. `--compiler` optional/ignored.
  Failures: resolver diagnostic, non-zero, empty stdout; write failure exits 1.
- Contract documented in `docs/ai/INTERFACE.md` (`graph` section) and usage.
- Tests: `crates/cave-cli/tests/quarry_graph.rs` (5): no-deps, symlinked diamond
  with alias reuse (parity with build's captured `--dep-edge` argv, byte-identical
  repeat), bare/absolute manifest from other cwd with `quarry-out` preserved,
  JSON escaping, missing/malformed/cycle/`--manifest` missing, `/dev/full` sink.
- Out of scope / limitations: paths are not normalised (symlink spelling kept);
  no version/registry data; build/check/analyze unchanged.

## A3 slice: inspectable built-in module inventory

- Capabilities now advertises the compiler-embedded `args`, `fs`, `http`, `net`,
  `proc`, `sqlite`, `std`, `term`, and `tls` names and an inspection invocation.
  The ordered registry is shared with built-in source lookup; discovery does not
  scan the filesystem. Built-in names need no manifest `dep:` entry.
- For read-only queries using module resolution, scoped `--dep-edge`, global
  `--dep`, then built-in precedence is unchanged, including unreadable declared
  sources and out-of-scope names. Check and build resolve built-in names to the
  built-in even when a dependency of that name is declared. Capabilities schema
  version 1 retains its existing fields and adds the inventory fields.
- Verified: `cargo test -p cave-cli --test e2e
  capabilities_builtin_inventory_and_inspection` passed with a C compiler,
  building and exercising Quarry; it checks ordered inventory, real inspection of
  all names, unbound exclusion, shadowing, unreadable sources, strict JSON,
  deterministic output and Cave/Quarry parity. Existing
  `capabilities_lists_the_agent_queries` and `search_index_is_discoverable` tests
  passed. `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets
  -- -D warnings` passed. `cargo test --workspace` stopped at
  `comparison_rejects_incomplete_client_samples`: the sandbox denied socket
  creation (`PermissionError: [Errno 1] Operation not permitted`); the remaining
  workspace tests were not run by that command.

### A3 offline API comparison

`cave api-diff <before.json> <after.json>` compares callable declarations in two
complete version-1 exports without source access. It reports sorted additions,
removals and kind or source-spelled signature changes, with recorded fingerprints;
see `docs/ai/INTERFACE.md` for the response and limitations.

Verification in the isolated implementation environment: `cargo fmt --all -- --check`,
`cargo clippy --workspace --all-targets -- -D warnings`, and the focused
`cargo test -p cave-cli --test e2e api_diff` passed (both tests ran; neither
requires a C compiler). `cargo test --workspace` failed in
`bench_magma_failures`: sandbox socket creation returned `Operation not permitted`.
Git status and the requested base checkpoint could not be verified because the
worktree's `.git` file points to an unavailable repository.
A follow-up `cargo test --workspace --no-fail-fast` encountered further
network-dependent failures under the same sandbox and was interrupted before completion.
Independent review of the actual diff remains for the orchestrator.

### A3 checked direct call sites

`cave analyze ENTRY.cave --calls [--json]` reports checked direct Call instructions
in final lowered IR, including injected built-in modules and monomorphized instances.
Locations use 1-based file-local byte columns; indices are snapshot-local. This is
static compile-time information, not a runtime trace: foreign bodies, destructor
and drop effects, and non-Call builtins are not listed. Quarry does not forward
`--calls`. The view checks diagnostics and IR before output and requires no linker.

Verification for this slice: `cargo fmt --all -- --check` and
`cargo clippy --workspace --all-targets -- -D warnings` passed. Focused
`cargo test -p cave-cli --test e2e analyze_calls_` passed, as did the existing
`analyze_json_reports_loans`, `analyze_explain_reports_why_a_buffer_is_on_the_heap`,
and `capabilities_` tests. `cargo test --workspace` stopped at
`bench_magma_failures::comparison_rejects_incomplete_client_samples`: the benchmark
worker did not report a port in this environment. The remaining workspace tests
were not reached by that command. Git metadata was unavailable, so the checkpoint
and working-tree state could not be verified here.

### A3 checked direct callers

`cave analyze ENTRY --callers EXACT_IR_FUNCTION [--json]` reports exact incoming
checked direct IR function call sites in snapshot order, with resolution, caller
indices and byte locations. It shares the strict frontend and IR verification gate
with `--calls`; see `docs/ai/INTERFACE.md` for schema and limits.

Verification: `cargo fmt --all -- --check` and `cargo clippy --workspace
--all-targets -- -D warnings` passed. Focused `cargo test -p cave-cli
analyze_calls -- --nocapture`, `cargo test -p cave-cli --test e2e
analyze_callers_inverse_and_validation`, and `cargo test -p cave-cli --test e2e
capabilities_` passed. `cargo test --workspace` failed partway at
`bench_magma_failures::comparison_rejects_incomplete_client_samples`: socket
creation returned `PermissionError: [Errno 1] Operation not permitted` in this
environment. Later workspace tests were not run by that command. Git checkpoint
and worktree verification could not run: the worktree gitfile points to an invalid
repository; Bedrock must verify the checkpoint and arrange independent review.

Revision verification: the callers end-to-end test now checks complete text output
against the JSON sites and includes an actual foreign call, confirmed in `--calls`,
whose symbol remains excluded from callers. `cargo test -p cave-cli --test e2e
analyze_callers_inverse_and_validation` and `cargo test -p cave-cli --test e2e
analyze_calls_` passed (1 and 4 tests respectively). `cargo fmt --all -- --check`
and `cargo clippy --workspace --all-targets -- -D warnings` passed.
`cargo test --workspace` again stopped at
`bench_magma_failures::comparison_rejects_incomplete_client_samples` because
socket creation was denied (`PermissionError: [Errno 1] Operation not permitted`);
later workspace tests were not run. The gitfile still points to an unavailable
repository, so checkpoint and worktree verification and independent review remain
for Bedrock.

- A3: `cave repair-preview report.json 0 src.cave` validates one delimiter insertion and writes an offline preview without editing inputs. Recheck the saved preview with `cave check preview.cave`. The fingerprint is a non-cryptographic staleness aid, not proof of authenticity.

  Verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, the focused repair-preview test, and the capabilities and verify e2e tests passed. `cargo test --workspace` stopped at `bench_magma_failures` because socket creation was denied by the environment (EPERM).

### A3 checked transitive callers

`cave analyze ENTRY --transitive-callers EXACT_IR_FUNCTION [--json]` reports
minimum-distance reverse reachability over checked IR function calls. Indices are
snapshot-local; traversal and memory scale with graph size, plus sorting time. This static view omits
foreign bodies, non-call effects and external systems, so runtime impact coverage
is incomplete. See `docs/ai/INTERFACE.md` for the schema and limits.

Verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets
-- -D warnings`, and focused transitive-callers, direct-call and direct-callers
e2e tests passed. `cargo test --workspace` stopped at `bench_magma_failures`:
the environment denied socket creation (EPERM); subsequent tests were not run.
Git metadata was inaccessible, so Bedrock must verify the checkpoint and diff.
## Short-circuit propagation traces (A3)

`short_circuit_try_trace_matrix` checks 16 fixed traces for `&&` and `||`
with canonical `Result<bool, i32>` and `Option<bool>`. For each operator and
container it covers a skipped failing probe, both evaluated boolean payloads,
and an evaluated failure. The traces distinguish caller entry, probe evaluation,
continuation and the returned variant or payload; `Err(7919)` is preserved.
Both the checked, std-linked IR interpreter and public native `cave run` compare
stdout and exit independently with the same fixed expectations. No divergence
was observed and no compiler behavior changed.

`cargo test -p cave-cli --test e2e short_circuit_try_trace_matrix -- --nocapture`
passed all 16 cases in the interpreter and natively with `cc (Gentoo
16.2.1_p20260926 p1) 16.2.1 20260926`. The same command with `CC=/nonexistent`
passed all interpreter assertions and reported a native skip for each case.
`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` failed in
`comparison_rejects_incomplete_client_samples`: socket creation returned
`PermissionError: [Errno 1] Operation not permitted`, followed by `RuntimeError:
worker: server did not report a port`; subsequent test targets did not run.
Git status and diff could not be inspected because the worktree's gitfile does
not point to a valid repository; independent diff review remains outstanding.

## Read-only entry directory resolution (A3, 2026-12-06)

Read-only module resolution now maps the empty parent of a bare entry filename
to `.` before calculating the existing scoped-edge key. Scoped, global and
built-in precedence and the unreadable-scoped-source result are unchanged.
Fingerprints remain non-cryptographic source snapshot identifiers.

`cargo test -p cave-cli --test e2e readonly_entry_path_spellings_share_scoped_binding -- --nocapture`
passed: bare, dot-relative and absolute entries select the same scoped source
for symbol, module, context and export queries, with and without a conflicting
global binding, and report unreadable scoped sources without fallback. It also
checks fingerprints, signatures, locations and global and built-in controls.
`cargo test -p cave-cli --test e2e modules_entry_path_spellings_share_source_root -- --nocapture`
passed the existing check/build and native execution regression. `cargo test -p
cave-cli --bin cave context_binding_ -- --nocapture` passed both existing
native-path binding unit tests. The separate first-party `--context-module`
selector remains pending in this checkout; there is no implementation to test.

`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` failed in
`comparison_rejects_incomplete_client_samples` in `bench_magma_failures` when
sandbox socket creation returned `PermissionError: Operation not permitted`;
later workspace tests did not run. Git status and diff were unavailable because
the worktree gitfile points to a missing repository.


### A3 offline public struct comparison

`cave api-diff --structs BEFORE AFTER` compares validated local exports by public
struct name and ordered source-spelled fields, reporting sorted additions, removals
and full before/after field lists. Locations and callable-only changes are ignored.
This is a source-level comparison, not an ABI or behavioral compatibility verdict;
recorded fingerprints do not prove authenticity or freshness. The two-path callable
form remains unchanged.

Verification: focused `api_diff` e2e tests and Quarry capabilities forwarding
passed. The workspace test gate stopped at `bench_magma_failures` when socket
creation was denied (EPERM).
## Scalar call arguments across short-circuit control flow (A3, 2026-12-06)

Call lowering stores scalar arguments in temporary slots as they are evaluated
and reloads them after all arguments, preserving their values across blocks
introduced by later short-circuit expressions. Both value-returning and unit
calls use the same path. Arguments retain left-to-right evaluation; reference
and owning arguments retain their existing lowering. Other cross-block cases,
including fixed-array literals and non-scalar call arguments, are outside this
slice. The block-local IR verifier rule and diagnostics are unchanged.

`cargo test -p cave-cli --test e2e scalar_call_arguments_survive_short_circuit
-- --nocapture` passed the interpreter and native default and release traces:
both call forms, evaluated and skipped right operands of `&&` and `||`, and a
straight-line control. The existing `struct_initializers_follow_source_order`,
`slice_parameter_borrow_is_call_scoped`, `reborrow_mut_then_reuse_runs`,
`generic_fn_move_only_type_args_runs`, and
`generic_fn_owning_type_arg_use_after_move_rejected` e2e tests passed.
`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` passed. `cargo test --workspace` stopped in `bench_magma_failures`
because socket creation was denied (`PermissionError: Operation not permitted`);
subsequent tests did not run. The saved baseline script was not found in the
accessible workspace or Bedrock state, so its `--expect fixed` run remains
unverified. Git status and history were unavailable because the worktree gitfile
points to an unavailable repository.
