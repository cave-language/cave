# Cave — Architectural Decisions Index

This file indexes durable decisions. Each substantial decision has an ADR in
`docs/adr/`. Keep this list current.

## Adopted

- **ADR 0169 — Cave 0.1 beta release contract (adopted 2026-12-12; proposed 2026-12-10).** A
  developer beta for CLI tools, local automation and small data-driven
  applications on Linux x86-64. It covers the supported subset, the
  package workflow, compatibility rules, versioning and release gates.
  The owner chose D1 (prebuilt archive) and D2 (the drafted compatibility
  section) on 2026-12-10. On 2026-12-15 the owner corrected D3 to
  Apache-2.0 only. The subset is whatever the language
  reference documents at the tag, minus anything it marks as future or
  experimental (its "Not yet implemented" list among them)
  (amended 2026-12-11). Evidence and blockers:
  `docs/release/beta-0.1-readiness.md`.

- **ADR 0244 — the last field of a struct declaration may omit its comma**
  (grammar; decided by the owner 2026-12-14, for the next beta; not in
  0.1.0-beta.1). Optional before `}`, also on the next line, whether or
  not the type ends in `>`; commas still separate fields. Struct literals
  and enums are unchanged. Only rejected programs gain a meaning.

- **ADR 0245 — two statements on one line require `;`** (grammar;
  decided by the owner 2026-12-14 for Cave 0.2; not implemented). A line
  break stays sufficient and a block's last statement may end at `}`.
  0.1 keeps accepting `let x = 3 let y = 4` under the compatibility
  policy; the ADR gives migration examples.

- **ADRs 0232–0243 — adopted 2026-12-14 for the next beta** (proposed
  2026-12-13/14; not in 0.1.0-beta.1). Each ADR's status records its
  conditions.
  - **0232** (language): alternatives in `match` patterns, `1 | 2 =>`
    and `A | B(_) =>`; enum alternatives may discard payloads with `_`
    and bind no names.
  - **0233** (language): `for i in a..=b`; an iteration ending at the
    type's maximum stops there and never wraps.
  - **0234** (language): typed top-level scalar constants, `[pub] const
    NAME: T = value`; E0326–E0328.
  - **0238** (language): constants as literal-`match` patterns.
  - **0241** (language): integer constants as fixed-array lengths.
  - For 0234 and 0241 the tooling limit stays explicit: public constants
    and signatures or types with named lengths are reported as
    unsupported wherever the API tools cannot describe them faithfully
    (`--export`, `--inspect`; the context bundle lists them as
    undescribed).
    The workspace graph lists public constants by name in each module's
    `public.constants` (ADR 0234 amendment, 2026-12-14).
  - **0235** (language): `0x`, `0b`, `0o` integer literals with ordinary
    value-range checks.
  - **0236** (language): `bool as u8`/`i32`/`i64`, `false` 0 and `true` 1.
  - **0237** (std): `std::append_i64_hex`; it traps only through the
    output buffer's length limit, as every append does.
  - **0239** (std): borrowed `str` equality and ordering, `std::str_eq`
    and `std::str_cmp`.
  - **0240** (std/runtime): `proc::env_get`; an empty value succeeds, a
    missing variable leaves the output untouched; a disappearance or
    length change between the two reads gives `false`, a same-length
    replacement is copied.
  - **0242** (std): ASCII uppercase and case-insensitive comparison
    helpers.
  - **0243** (diagnostics): warning E0208, the operation traps if
    execution reaches it; the warning alone leaves `cave check`
    successful.

- **ADR 0231 — name the signal that killed a program** (tooling,
  adopted 2026-12-13 for the next beta; not in 0.1.0-beta.1). `cave run`
  keeps exit 134, stays quiet on `SIGPIPE`, and prints which signal; for
  `SIGSEGV` it lists the possible causes (stack overflow, C code) without
  guessing which occurred. `cave test` names the signal too.

- **ADR 0230 — `cave fmt`** (tooling, adopted 2026-12-13 for the next
  beta; not in 0.1.0-beta.1). Re-indents and trims whitespace only, never
  moving a token between lines; refuses files with syntax errors; checks
  that the tokens are unchanged before writing; `--check`. A rewrite is
  an exclusive private temporary file renamed over the original, and
  links, special files, hard-linked files, files the user cannot write
  and files owned by another user are refused.

- **ADR 0229 — integer minimums written directly** (language, adopted
  2026-12-13 for the next beta; not in 0.1.0-beta.1; amends ADR 0002).
  `-2147483648` (i32) and `-9223372036854775808` (i64) are accepted: a
  minus applied directly to the literal one past the type's maximum is
  folded into one literal. Nothing else changes; `9223372036854775808`
  anywhere else is still `E0003`, reported by the parser so that bodies
  the checker does not visit are covered. The C backend writes the
  minimum as `MIN + 1 - 1`.

- **ADR 0228 — bit counts and rotation in `std`** (std API, adopted
  2026-12-13 for the next beta; not in 0.1.0-beta.1). `count_ones`,
  `leading_zeros`, `trailing_zeros`, `rotate_left` and `rotate_right`
  for `i32` and `i64`, written in Cave. Rotation takes its count modulo
  the width and never traps.

- **ADR 0227 — literal patterns in `match` on integers, `u8` and `bool`**
  (language, adopted 2026-12-13 for the next beta; not in
  0.1.0-beta.1). `match n { 0 => {...} -1 => {...} _ => {...} }`: the
  subject is evaluated once and the arms are tried in order; `i32` and
  `i64` need `_`, `bool` and `u8` need every value or `_`. Lowered in the
  checker to a hidden binding and an `if` chain. Only programs that were
  rejected gain a meaning.

- **ADR 0225 — warning E0207 for an unused value** (diagnostics,
  adopted 2026-12-12; development branch, not in 0.1.0-beta.1). An expression statement built only from
  literals, names, operators, fields and indexing (`n`, `x == 1`, `p.x`)
  warns, with a `return`, `=` or continuation note where one is certain;
  reported only when there are no errors. No program changes
  meaning.

- **ADR 0224 — native builds ask for stack-clash protection** (toolchain,
  adopted 2026-12-12; in 0.1.0-beta.1). The driver passes
  `-fstack-clash-protection`, so a large stack frame cannot jump over
  the guard page. Debian 13's GCC does not enable it by default.

- **ADR 0223 — `proc::arg_append` takes a slice** (std API, adopted
  2026-12-12; development branch, not in 0.1.0-beta.1). `arg: &[u8]` instead of `&bytes`, so the words
  of a line can be appended without copying each. Every existing call
  keeps its meaning.

- **ADR 0221 — nearest library item note** (diagnostics, adopted): E0602
  for a missing `m::name`, E0200 for a bare call and E0311 for a bare
  type name the one public item, builtin, or `std` function or type within
  two edits, as the option note does; no note on a tie, and none for the
  program's own functions and types.
- **ADR 0220 — `net::send_status`** (std, adopted): `send` with `-errno`
  failures, so a full non-blocking buffer (`-11`) is told apart from a
  dead peer; the epoll section uses it. `epoll_mod` write mode no longer
  asks for `EPOLLRDHUP` (a half-closed peer made the drain loop spin).
- **ADR 0218 — `std::bytes_from_str`** (std, adopted): copy text into a
  new `bytes`, borrowing it; the E0500 and E0300 notes suggest it.
- **ADR 0219 — copyable fields of a sequence element in place** (option
  2, implemented on dev after beta.1; decision L2). `s[i].f` and
  `s[i].f = e` for copyable fields: the index, then `e`, then the bounds
  check against the current length, then the store. Owning fields,
  borrowing a field, indexing inside an element and compound assignment
  stay errors.
- **ADR 0217 — borrowing a call result as an argument** (option 2,
  implemented on dev after beta.1). `g(&f())` and `g(&f()?)` take a
  shared borrow for one call. The caller drops initialized temporaries in
  reverse order, including when a later argument returns early.
- **ADR 0216 — `std::bytes_find`** (std, adopted): find a byte needle in a
  buffer, `bytes_find_str`'s contract with a `&[u8]` needle.
- **ADR 0215 — `smtp::rset`** (Quarry API, adopted 2026-12-12):
  abort a transaction so a session can send the next message.
- **ADR 0214 — `smtp` tells a closed connection from a timeout**
  (Quarry behaviour, adopted 2026-12-12): a closed or failed read
  is `Transport`, only a deadline is `Timeout`. Since the fourth release
  candidate the deadline covers a whole reply.
- **ADR 0213 — `smtp` connects to a named server** (Quarry API, adopted
  2026-12-12): `connect_plaintext_to` and `connect_implicit_to`.
- **ADR 0212 — `net::connect_host_within`** (std API): a resolved-name
  connect bounded by a deadline (`-110` once it passes); DNS not bounded.
- **ADR 0211 — `sqlite` openers for raw byte paths** (std API):
  `open_bytes`, `open_existing_bytes`, `open_read_only_bytes`.
- **ADR 0210 — `granite::buffered_request_ready`** (Quarry API, proposed,
  for owner review): whether a reader can run on buffered bytes without
  waiting, for single-process event loops.
- **ADR 0209 — `sqlite::last_insert_rowid`** (std API): the new row's id
  after an `INSERT`; `changes` documents that an `UPDATE` counts matched rows.
- **ADR 0208 — `fs` writers for raw byte paths** (std API):
  `create_or_truncate_bytes`, `create_file_bytes`, `open_append_bytes`,
  `rename_bytes`, `remove_bytes`, `sync_dir_bytes`.
- **ADR 0207 — `quartz::kind`** (Quarry API): a top-level member's JSON
  kind (`Missing`/`Null`/`Bool(b)`/`Number`/`String`/`Array`/`Object`).
- **ADR 0206 — Quartz `parse` checks every string strictly** (for owner
  review). A bad string anywhere is `Syntax` at the offending byte;
  `StrLookup::Invalid` is no longer produced from a parsed `Doc`.
- **ADR 0205 — Quartz parses integers of 19 or more digits** (for owner
  review; supersedes ADR 0058's `Overflow` rule). `lookup_u63` reports
  one as `Other`, `lookup_f64` reads it; `Overflow` is no longer produced.
- **ADR 0204 — Quartz decodes escaped top-level names** (for owner
  review; supersedes ADR 0059's escaped-name policy). A name that does
  not decode strictly is still `EscapedKey`; `decode_json_string_into` is
  public.
- **ADR 0203 — Quartz `lookup_str`** (Quarry API). A top-level string
  member's strictly decoded text, or `Missing`/`Other`/`Invalid(offset)`
  (`Invalid` no longer produced from a parsed `Doc` since ADR 0206).
- **ADR 0202 — Quartz JSON numbers as `f64`** (Quarry API).
  `quartz::lookup_f64` (`Value`/`Missing`/`Other`/`TooLarge`) and
  `quartz::append_json_f64` (refuses NaN and infinities).
- **ADR 0201 — SQLite `REAL` columns** (std, on ADR 0200).
  `sqlite::bind_f64` and `sqlite::column_f64`; a lost row traps as in
  `column_int`.
- **ADR 0200 — `f64` crosses the C FFI as `double`** (for owner review).
  E0713 now allows `f64` parameters and returns; buffers stay `u8` only.
- **ADR 0199 — sorting `f64`, `fmin`/`fmax`** (std, on ADR 0195).
  `std::sort_order_by_f64` (stable index sort, NaN largest),
  `std::sort_f64` (in place), and `fmin`/`fmax` (NaN-ignoring, signed zeros
  ordered).
- **ADR 0198 — a number followed directly by a letter is E0010** (for
  owner review). `1e3`, `0x10`, `5u8` were silently a number and then a
  name; now an error with a certain fix where one exists.
- **ADR 0197 — `f64` math** (std, for owner review, on ADR 0195).
  `std::sqrt`, `fabs`, `trunc`, `floor`, `ceil`, `round` with C's names
  and IEEE results (signed zeros kept, `round` halves away from zero). Five
  are written in Cave; `sqrt` is a `std`-internal intrinsic.
- **ADR 0196 — `std::append_f64` and `std::parse_f64`** (std, on ADR 0195).
  `print`'s text into a buffer; a strict decimal parser with correct
  rounding. Two `std`-internal intrinsics; no FFI.
- **ADR 0195 — `f64`, IEEE-754 binary64** (for owner review). Float
  literals `1.5`/`1.0e-7`, `+ - * /`, IEEE comparisons, checked `as`
  conversions (float to integer truncates and traps on NaN/out of range),
  shortest round-trip printing; no implicit int/float mixing; a declared
  `f64` type keeps its meaning.
- **ADR 0194 — A byte slice can be sliced** (for owner review). `s[i:j]`
  on a slice `s` is a narrower slice of the same buffer (IR `SliceSub`).
- **ADR 0193 — `sqlite::open_existing` and `open_read_only` never create a
  database** (std only).
- **ADR 0192 — Stable sorts of an index order by key sequences** (std only).
  `std::index_order`, `sort_order_by_i64`, `sort_order_by_bytes`.
- **ADR 0191 — A whole buffer is accepted where a function takes a slice; std byte helpers take slices** (for owner review).
- **ADR 0190 — A discarded `std::Result` is warning E0206** (for owner review).
- **ADR 0189 — A string literal is accepted where a call expects `&str`** (for owner review).
- **ADR 0188 — Open-ended slices `b[i:]`, `b[:j]`** (for owner review).
- **ADR 0186 — `for x in xs`** (for owner review): visit a sequence's
  elements by copy, `&` or `&mut`.
- **ADR 0187 — Loan holders: a slice never outlives its buffer** (soundness
  fix; E0414).
- **ADR 0185 — `print` of a `bool`** (for owner review): `true`/`false`.
- **ADR 0184 — Inference from the expected type, adapting literals, and
  `std::Map<V>`** (for owner review). Unbound type parameters come from the
  expected type; integer literals take the type other arguments give a
  bare `T`; a generic bytes-keyed map in Cave.
- **ADR 0183 — Recursive structs through sequences** (for owner review).
  `struct Node { kids: [Node] }` builds and runs; E0313 is by-value
  recursion only. The C backend forward-declares named types.
- **ADR 0182 — Generic structs, and references through generic
  functions** (for owner review). `struct Name<T> { }` monomorphized like
  generic enums; generic functions may take `&T`/`&mut T` parameters, with
  inference through borrows and ADR 0180's implicit reborrow.
- **ADR 0181 — Drop flags for values moved on some paths** (for owner
  review). A value owned on only some paths at a drop point gets a hidden
  `bool` flag and a guarded `DropIf`; `E0505` is no longer reported.
  Supersedes ADR 0011's conditional-ownership rejection.
- **ADR 0180 — Implicit reborrow of a `&mut` call argument** (for owner
  review). A bare `&mut` name passed to a non-generic function expecting
  `&mut T` or `&T` is checked as `&mut *r` / `&*r`; bindings and generic
  calls keep E0405. ADR 0182 later extended it to a generic parameter
  written as a reference (`&mut T`).
- **ADR 0179 — `cave test`** (for owner review). Runs a file's `fn
  test_NAME()` functions (returning `bool` or nothing), each in its own
  process, with `--filter` and `--timeout`; exit 1 on any failure or when
  no test is selected.
- **ADR 0178 — `for` loops over integer ranges** (for owner review).
  `for i in a..b { }`, desugared by the checker to a `while`; bounds
  evaluated once; `for`/`in` stay identifiers, and the statement needs a
  `..`. The ADR 0094 refinement now points to the range form.
- **ADR 0177 — `print` prints text** (for owner review). `print("lit")`,
  `print(&s)` for `str`/`bytes`, `print(b[i:j])`: the bytes and a newline.
  `print(s)` on an owning variable stays `E0303` (it would move `s`).
- **ADR 0176 — `swap` and `std` sorts** (for owner review). `swap(s, i, j)`
  exchanges two sequence elements in place (owning or not), bounds-checked,
  a write for the borrow checker, not reserved. `std::sort_i32`,
  `sort_i64`, `sort_bytes`: heapsorts in Cave. Answers ADR 0128's owner
  question.
- **ADR 0175 — `std::ByteMap`** (for owner review). A hash map from `bytes`
  keys to `i64` values, written in Cave: open addressing, FNV-1a,
  insertion-ordered entries readable as `m.keys[i]`/`m.values[i]`. No
  removal; not seeded against hash flooding.
- **ADR 0174 — character literals** (for owner review). `'a'`, `'\n'`,
  `'\x41'`: an integer literal whose value is one byte, typed from context
  (`u8` against a byte). Non-ASCII, empty or multi-character is `E0008`.
- **ADR 0173 — bitwise and shift operators** (for owner review). `& | ^ ~
  << >>` and their compound forms on integers of one type, with Rust's
  precedence; `<<` wraps, signed `>>` is arithmetic, and a shift count
  outside `0..width` traps (exit 134). Replaces ADR 0121's notes.
- **ADR 0172 — a final `_` arm in `match`** (for owner review). It covers
  every variant no earlier arm names and binds nothing; on an owning enum it
  drops the caught payload on entry. Arms after it and a `_` covering
  nothing are `E0703`; `_` can no longer name a variant.
- **ADR 0171 — `break` and `continue`** (for owner review). Statements that
  leave or restart the innermost `while`, ending the scopes inside it as
  their block ends would; `E0324` outside a loop. They become keywords.
  Reverses ADR 0112's "Not adopted: `break` itself".
- **ADR 0168 — `tls::recv_tls_status`.** A TLS read that tells a deadline
  (`-2`) and a close without close-notify (`-3`) from other errors (`-1`),
  besides the count and `0` for close-notify. `recv_tls` is unchanged.
- **ADR 0167 — public TLS reads and writes.** `tls::recv_tls` and
  `tls::send_tls` wrap the existing record-layer shims, so a program can
  use a TLS connection without declaring shim internals. Results are
  unchanged: `-1` still covers an error, an unclean close and the
  deadline.
- **ADR 0166 — names for `net`'s errno results.** `net::is_would_block`,
  `is_interrupted`, `is_reset` and `is_aborted` test a call's negative
  result against the platform's `EAGAIN`/`EWOULDBLOCK`, `EINTR`,
  `ECONNRESET` and `ECONNABORTED`. From the Sonnet SMTP run.
- **ADR 0165 — `net::recv_status`.** Like `net::recv`, but a failure is
  `-errno`, so a timeout (`-11`) is distinct from a reset or a bad
  descriptor. From the SMTP receiver evaluation.
- **ADR 0164 — `cave build` writes its C file in its build directory.**
  Without `--keep-c`, the C file goes in the private build directory, so an
  existing `<output>.c`, such as the user's own C source, is no longer
  overwritten and deleted. `--keep-c` is unchanged.
- **ADR 0163 — `fs::open_append`.** Opens a regular file for appending
  (`O_APPEND`), creating it if missing, as an owning `File`. Errors match
  `create_or_truncate`. From the `pwtool` evaluation.
- **ADR 0162 — `fs::read_stdin`, and the unknown-user decoy.**
  `fs::read_stdin(&mut out)` appends all of standard input, like
  `read_to_end`. The `password` docs describe verifying against a fixed
  default-parameter decoy for a missing account. From the `pwtool`
  evaluation.
- **ADR 0161 — Quarry's requested help goes to stdout.** `quarry --help`, `-h`,
  `help`, and `quarry <command> --help` or `-h`, print the usage and a docs
  pointer on stdout with exit 0. A bare `quarry` and real usage errors stay on
  stderr with exit 2. This is ADR 0158's rule for `cave`.
- **ADR 0160 — Granite reports the methods an unmatched target allows.**
  `request_allowed_methods(&Request)` gives the `Allow` value for a `405`: the
  methods of every exact or dynamic route for the same target, in table order,
  each once. It is computed at read time, and empty for a match or an unknown
  target (`404`). Applications opt in; records is unchanged.
- **ADR 0159 — source that is not UTF-8 is `E0007`.**
  - **Was:** "cannot read", exit 2, with no position.
  - **Now:** `E0007` at the first invalid byte, exit 1, with the span in the
    file's valid prefix. This covers the entry and module files; loading stops
    at the first one.
  - **Unchanged:** a truly unreadable file stays exit 2.

- **ADR 0158 — requested help goes to stdout.**
  - **Why:** `cave <command> --help` went to stderr with exit 0, so piping
    it found nothing (counter-service evaluation).
  - **Now:** requested help is on stdout with exit 0; a bare `cave` is
    still a usage error (stderr, exit 2). It amends ADR 0107's help-stream
    detail.

- **ADR 0157 — graceful close.**
  - **Why:** a plain close with unread input makes the kernel send a
    reset, so a client that pipelined past the records app's limit
    reported `ECONNRESET` (reproduced).
  - **Now:**
    - `net::shutdown_write(fd)` (`SHUT_WR`);
    - Granite `close_conn_graceful(fd, linger_ms)`: shut down writing,
      drain with bounds (100 ms idle, `linger_ms` total, 16 MiB), then
      close;
    - the records app uses it.

- **ADR 0156 — Granite `set_close` and `response_keep`.**
  - **Why:** the typed layer could not end a kept-alive connection; the
    records app promised keep-alive on its last allowed request and then
    closed.
  - **Now:** `set_close(&mut Response)` forces `Connection: close`. It can
    only take keep-alive away, never grant it. `response_keep(req, resp)`
    tells the loop whether to continue.

- **ADR 0155 — `fs::remove`.**
  - **Why:** the review of ADR 0154 found that a failed atomic replace
    could not delete its temporary file; `fs` had no `unlink`.
  - **Now:** `remove(path)` is `unlink(2)`: it removes a file or a
    symbolic link itself and refuses a directory. It returns
    `Result<i32, FsError>`. The ADR 0154 recipe now creates the temporary
    with the exclusive `create_file`.

- **ADR 0154 — `fs::rename` and `fs::sync_dir`.**
  - **Why:** the notes-service evaluation could not publish a file
    atomically (no `rename`), and a durable replace also needs a
    directory sync.
  - **Now:** `rename(from, to)` is `rename(2)` (atomic replace on one file
    system; links are not followed). `sync_dir(path)` fsyncs a directory.
    Both return `Result<i32, FsError>`, with `Ok(0)` on success.

- **ADR 0153 — Checked `tls` handles.**
  - **Why:** an audit after ADR 0152 found the TLS shim also cast Cave
    integers to `SSL_CTX *`/`SSL *`; the `tls` API passes them as bare
    `i64`, so `tls::close_tls(4096)` freed an invented pointer.
  - **Now:** the same generation-checked registry; a closed or forged
    token is a runtime error (exit 134). Valid programs are unchanged. No
    other `std` shim casts a handle to a pointer.
- **ADR 0152 — Checked `sqlite` handles.**
  - **Why:** `Db`/`Stmt` are copyable and the shim cast their `i64` to a
    pointer, so use after `close` or a forged `Db { h: 4096 }` reached
    SQLite as a dangling or invented pointer (review of ADR 0151).
  - **Now:** tokens are generation-checked registry slots; a closed, forged
    or reused token is a runtime error (exit 134). Valid programs are
    unchanged. Move-only handles remain an owner question.
- **ADR 0151 — `sqlite::errmsg`.**
  - **Why:** an SQLite failure gave only a numeric code; an agent could not
    tell which call failed or why (SQLite evaluation).
  - **Now:** `errmsg(&Db) -> bytes` returns SQLite's message for the last
    failed call on the connection, through the shim's copy-out protocol.
- **ADR 0150 — `fs::read_all` and `fs::read_to_end`.**
  - **Why:** every recent evaluation hand-wrote a 25-line read loop.
  - **Now:** `read_all(path) -> Result<bytes, FsError>` and
    `read_to_end(&File, &mut bytes) -> Result<i64, FsError>`, in Cave,
    retrying EINTR. Past `i32::MAX` bytes they trap at the chunk that
    crosses the bound.
- **ADR 0149 — Drop the old value on assignment into a field or through a
  reference.**
  - **The bug:** `h.b = nb` and `*r = nb` leaked the old owning value.
  - **Now:** drop elaboration drops the old value first, as it already
    did for whole-slot reassignment.
- **ADR 0148 — No move out through a reference (E0510).**
  - **The bug:** `let y = *r`, `take(*r)` and `match *c` on an owning
    enum passed `check`, then hit an IR verifier ICE at build time.
  - **Now:** E0510 at check time, and E0700 on `match r` gets a note.
  - **Unaffected:** copyable values.
- **ADR 0147 — `std::ascii_lower` and `std::bytes_lower_ascii`.**
  - **What:** ASCII-only lowercasing, in Cave. The `bytes` form works in
    place and allocates nothing.
  - **Why:** two evaluations in a row hand-wrote `c + 32`.
- **ADR 0146 — Certified edit: bind a string literal passed where `&str`
  is expected.**
  - **The edit:** E0300/E0315 get `let text = "…"` on the line before,
    and `&text` in place of the literal. It is certified by re-check.
  - **Withheld** at `else if`, in `match` arms, in multi-line calls and in
    one-line functions.
- **ADR 0145 — `cave analyze` loans carry `referent_named` (schema v8).**
  It names fields as diagnostics do; `referent` is unchanged.
- **ADR 0144 — Writes through a reference are checked against loans on it
  (soundness fix).**
  - **The bug:** a shared borrow through `&mut r` did not block growth or
    writes through `r`, so `let a = &r[0]; push(r, 2); *a` was accepted,
    a heap use-after-free.
  - **The fix:** loans through a reference keep their projection, and
    writes through `*r` are checked. ADR 0007/0036's safety argument is
    amended.
- **ADR 0143 — `std::bytes_cmp`: byte-order comparison.** Three-way,
  unsigned, prefix first; with a checked "Sorting byte strings" recipe.
- **ADR 0142 — Borrows through a reference: say the conflict may be conservative.**
  A borrow such as `&mut r.f[i]` is a loan on all of `r`, so its conflicts
  are no longer called inherent. Acceptance is unchanged.
- **ADR 0141 — `fs::create_or_truncate`: write an output file, replacing it.**
  - **What it does:** creates a file, or truncates an existing regular
    file only (checked before any change). It follows symlinks, like the
    shell's `>`, and is not atomic.
- **ADR 0140 — Repair notes: borrowed text to `to_bytes`, and an annotated integer binding.**
  - **`to_bytes(*text)` (E0405)** notes the `std::append_str` copy.
  - **`let x: i64 = <i32 expr>` (E0300)** notes the initializer's type,
    with `as` or re-annotation, and parentheses for an operator
    expression.
- **ADR 0139 — `std::bytes_find_str`: find text in a buffer.**
  - **What it does:** returns the first offset at or after `from` where a
    `&str` occurs in `&bytes`, or `-1`. It is written in Cave.
- **ADR 0138 — Name a byte slice and a whole `bytes` reference apart in a mismatch.**
  - **Fix.** "expected `&[u8]`, found `&[u8]`" now names the slice and the
    `&bytes`, with a note giving the conversion that works.
- **ADR 0137 — E0405 names the reborrow where a `&mut` reference is expected.**
  - **What changes:** passing a `&mut` parameter `c` on to a `&mut`
    parameter gets a note to write `&mut *c`. The message alone suggested
    `*c`, which fails as E0300.
- **ADR 0136 — A write through a shared sequence reference asks for `&mut [T]`.**
  - **What changes:** E0202 (an element write) and E0402 (`push`/`pop`)
    on a sequence behind a shared reference now name that reference and
    its `&mut` form (`&[i32]` → `&mut [i32]`, `&S` → `&mut S`), instead of
    "declare it `var`".
- **ADR 0135 — Naming the built-in `File` type loads the `fs` module.**
  - **Fix.** A program that named `File` with no `fs::` call checked clean,
    then failed in the C compiler (`cave_fs_close` undeclared). The
    loader now adds an `fs` edge for any module naming `File`.
- **ADR 0134 — A2: point an integer mismatch at the initializer that fixed a binding's type.**
  - **When:** an E0300 on an assignment, or an E0305 on a `return`, for an
    unannotated local.
  - **What it adds:** a label on the initializer, and a note. It suggests
    `var x: i64 = ...` only when that is certain.
- **ADR 0133 — A2: no "may finish without returning" after a failed `match` subject.**
  - **Fix.** A failed subject skips the arms, so E0306 was a cascade. It is
    now suppressed for that function only.
  - **Unchanged.** Genuine E0306s elsewhere still show.
- **ADR 0132 — A2: one diagnostic for a three-part path such as `m::Enum::Variant`.**
  - `stats::Kind::Small` gives one E0100. It used to give E0601 plus a
    parse error.
  - **Note:** `use stats::Kind`, then `Kind::Small`, given only when the
    linker confirms the enum and its variant.
  - **Payload:** still type-checked.
  - Accepting the form is left to the owner.
- **ADR 0131 — A2: note for importing a built-in type; `File`/`read_file`/prefix docs.**
  - `use fs::File` (E0602) now notes that `File` is built in.
  - The reference states `read_file`'s signature and documents
    `bytes_starts_with_str`.
- **ADR 0130 — A1: `check --json` keeps report order, and documents it.**
  - **Order.** Parse errors come first, so the root cause is
    `diagnostics[0]`.
  - **Rejected: sorting by position.** It put cascades before their causes,
    and failed three tests that rely on this.
- **ADR 0129 — A2: a literal operand is range-checked against the other
  operand's type.**
  - **Fix.** `d - 9223372036854775807` and `-5 + d` with `d: i64` were
    rejected. The non-literal operand is now checked first.
  - **Negated literals** adopt only a signed type.
- **ADR 0128 — A2: guidance for reordering owning sequence elements.**
  - **Headline.** E0315 no longer suggests `s[i]` for an owning element.
  - **Note.** A by-value read error names `pop`/`push`.
  - **Reference.** It documents that there is no swap, and the pattern.
- **ADR 0127 — A2: a "borrow it" note on E0300; a builtin-function table.**
  - **The note.** A place of type `T` passed where `&T`/`&mut T` is expected
    gets a note to write `&`/`&mut`.
  - **The reference** gains a Builtin functions section.
- **ADR 0126 — A1: borrow and move diagnostics name the reordering fix.**
  - **`explain E0402`** covers growing and moving.
  - **The lexical-borrow note** shows `{ ... }` and "do this operation
    before the borrow is created".
  - **E0500** notes how to keep using a moved value.
- **ADR 0125 — `std::bytes_eq_ignore_ascii_case`.** An ASCII-case-insensitive
  byte comparison, written in Cave. There is no Unicode case folding.
- **ADR 0124 — A2: E0505 points at the move and names the two fixes.**
  - **Label.** E0505 for conditional ownership labels the move.
  - **Fixes.** A note names them: create the value inside the moving branch,
    or move it on the other paths too.
- **ADR 0123 — A2: a qualified `match` pattern gets one error with a note,
  and parsing recovers.**
  - **Before:** `Option::Some(v) =>` gave six cascading errors.
  - **Now:** each qualified arm gives one E0100, with a note naming the bare
    variant. The grammar is unchanged.
- **ADR 0122 — A1: the variant note names a non-`Result` return;
  capabilities state when a `fix` is kept.**
  - **The note.** `return Ok(0)` in a function returning `i32` says to
    return the plain value.
  - **Capabilities.** `capabilities --json` gains
    `repair_candidates.condition`, stating the documented certification
    policy.
- **ADR 0121 — A2: a note for bitwise and shift operators.**
  - **The note.** `|`, `^`, `~` (E0001) and `<<`, `>>` (E0100) say Cave
    has none, and give arithmetic replacements for a nonnegative value.
  - **Docs.** The reference states the rule.
- **ADR 0120 — A2: one E0402 per conflicting `push`; E0701 shows the arms
  to add.**
  - **E0402.** A `push` conflicting with a loan is reported once ("cannot
    grow"), not also as "cannot modify".
  - **E0701.** It notes the missing arms, with `_` for each payload value.
- **ADR 0119 — A2: a note for an unimported `std` function; no false E0409
  in a failed call.**
  - **The `std` note.** E0200 for a `std` function names `use std::f` and
    `std::f(...)`.
  - **Recovery arguments.** The argument loops of a failed *function*
    call check a `&x` argument as a borrow, so it gets no false E0409.
    Built-ins and variant constructors keep E0409.
- **ADR 0118 — A2: E0602 says when an item is private; a note for
  `to_bytes("…")`.**
  - **E0602.** It notes when the item exists but is not `pub`.
  - **`to_bytes`.** With a literal argument it names the bind-first idiom.
  - **Docs.** The reference states per-item visibility and that fields have
    none.
- **ADR 0117 — A2: a note for a call result used as a place, and no
  `&<error>` cascade.**
  - **The note.** E0315 on a call expression says to bind the result
    first.
  - **No cascade.** `expect_ty` ignores types built from the error type.
  - **Docs.** The stale `crypto` "no hashing yet" line is corrected.
- **ADR 0116 — A2: module listings in linear time.**
  - **The cause.** `offset_line_col` and `doc_above` rescanned the file for
    each declaration, which made `--inspect <module>` quadratic.
  - **The fix.** A `LineIndex` built once per listing.
  - **Evidence.** 6000 declarations in JSON went from 1.16 s to 0.048 s,
    with byte-identical output.
- **ADR 0115 — CLI: a closed output pipe is a quiet exit 141, not a panic.**
  A panic hook plus `catch_unwind` turn std's EPIPE print panic into a quiet
  exit 141. Other panics are unchanged, and the code stays safe Rust.
- **ADR 0114 — A2: `--inspect` messages name the built-in modules.**
  `--inspect` with no value, and an unknown module's out-of-scope detail,
  list the built-in modules. The usage error no longer says only
  `alias::name` is accepted.
- **ADR 0113 — A2: a note for a field of a sequence element, and a fuller
  E0315 explanation.**
  - **The note.** E0315 for `rows[i].field` on a sequence of structs names
    the element borrow (`let r = &s[i]`, then `r.field`).
  - **The explanation.** `explain E0315` covers all the code's meanings.
- **ADR 0112 — A2: a note for `break`/`continue`, and a checked read-loop
  example.**
  - **The note.** E0200 for `break`/`continue` gives the flag idiom.
  - **The example.** The reference gains a "Reading a whole file" example,
    which the suite extracts and runs.
  - **Not adopted.** `break` itself, and a public zeroed-buffer helper.
- **ADR 0111 — A2: a note for a bare `Ok(..)`, `Err(..)` or `Some(..)` call.**
  E0200 for these names says to write `Result::Ok(...)` (or
  `Option::Some(...)`) after `use std::Result` (or `use std::Option`). It is
  a note, not a fix.
- **ADR 0110 — A2: a note for a string literal where `&str` is wanted.**
  - **The note.** E0300 (literal passed for `&str`) and E0315 (`&"…"`) carry
    "a string literal is an owning `str` value … bind it first, then pass
    `&s`". It is a note, not a fix.
  - **Origin.** The A2 sqlite evaluation, where this was the only error kind.
- **ADR 0109 — A2: context bundles list other-module types.**
  - **The fields.** `external_types` holds the sorted qualified type paths
    the module's public API uses. `external_how_to` says to resolve them
    with `--from <id> --inspect`.
  - **Pages and budget.** Both fields are constant across pages, so ADR
    0091's exact budget still holds.
  - **Not followed.** `complete` covers only the module's own declarations.
- **ADR 0108 — A2: doc comments in `--inspect`.**
  - **The field.** `--inspect` output (one symbol, or a module listing) gains
    `doc`: the contiguous `///` lines directly above the declaration, or
    `null`. It is read from source text and is additive; the schema stays 2.
  - **Untrusted.** It is author text, not a verified contract.
  - **Unchanged.** Export, context and search manifests.
- **ADR 0107 — A2: a note when an unseen module is loaded elsewhere.**
  - **The note.** E0600 and E0601 get a note when exactly one file of that
    module name was loaded through another module, for example a
    dependency's own sibling. It names the file and id, and the `--dep`
    binding (or, under Quarry, the dependency declaration) that would reach
    it.
  - **Not applied.** It is a note, not a fix: a `--dep` binding is global.
    There is no note when two files of that name were loaded.
  - **Help.** `cave <command> --help` prints the help for `check`, `build`,
    `ir`, `analyze` and `capabilities`.
  - **Origin.** Both came from the A2 multi-module evaluation.
- **ADR 0106 — A2: module-scoped queries from any module the load reaches.**
  - **What it adds.** `--from <id>`, an id from `--workspace`, makes
    `--inspect`, `--export` and `--context` resolve their alias in that
    module's scope, using the loader's rules. Every module the graph shows
    can now be queried, except an entry named like a built-in (`tls__2`),
    whose name always resolves the built-in.
  - **Guarantee.** For every other recorded import binding, the query from
    the importing module finds exactly the bound module.
- **ADR 0105 — A3: a relocatable Records release, backup and deployment.**
  - **Staging.** `packages/records/package.sh` stages `bin/records` with
    `smoke.sh`, an example systemd unit, DEPLOY.md, a runtime library list,
    BUILD-INFO and a checksum manifest. Libraries are not bundled.
  - **Backup.** `records backup` uses `VACUUM INTO` into an exclusively
    created file and checks the copy.
  - **Verification.** Relocation, restart, backup and restore are tested in
    the suite. The stage was rehearsed on a clean Debian 13 host, with the
    unit checked by `systemd-analyze`.
  - **Not established:** portability between distributions.
- **ADR 0104 — A3: records owned by users in Records.**
  - **Ownership.** `records.owner_id`, and every query binds the signed-in
    user's id. A user is the tenant; multi-member tenants and roles are
    deferred to A4.
  - **Deny by default.** A GET or POST under `/records` without a signed-in
    user is 303 to `/login`, a JSON 401, or a 401.
  - **Another user's record** answers exactly as a missing one (404), and is
    audited as `authz_denied`.
  - **Migration.** A pre-0104 table is migrated with unowned rows, keeping
    the AUTOINCREMENT mark. `records claim` assigns the rows.

  This completes ADR 0098's slice order.
- **ADR 0103 — A3: users, sign-in and sign-out in Records.**
  - **Users.** `records adduser` takes the password on stdin and stores it with
    `password::hash`.
  - **Sign-in and sign-out.** `POST /login` checks the CSRF gate, then the
    per-username backoff (after 5 failures, 1, 2, 4, … up to 900 s; 429;
    per username only, so a known user can be kept locked out until the
    backoff is keyed by client as well as username, as the ADR's amendment
    records), then runs exactly one Argon2id verify (against a dummy hash
    for an unknown user). Success rotates the session. `POST /logout` deletes
    the session and clears the cookie.
  - **Session capacity.** At the cap, the least recently seen anonymous
    session is evicted (503 only if every session is signed in), and each user
    keeps at most 10 sessions.
  - **Audit.** A bounded audit table records events without secrets.

  This partly supersedes ADR 0101's cap rule and completes slice 5 of
  ADR 0098.
- **ADR 0102 — A3: the `password` built-in.** It provides Argon2id password
  hashing through OpenSSL 3.2+ `EVP_KDF`, stored as canonical PHC strings
  (`$argon2id$v=19$m=19456,t=2,p=1$…`), with a 16-byte salt from `crypto`.
  - `verify` parses strictly, bounds the stored parameters, recomputes, and
    compares with `crypto::equal`; `needs_rehash` is also provided.
  - Building against an older OpenSSL fails at compile time. A missing KDF at
    run time is `Unsupported`, never a weaker hash.

  This is the first half of slice 5 of ADR 0098.
- **ADR 0101 — A3: anonymous sessions and CSRF in Records.** Records form
  pages create a server-side session lazily, setting `__Host-sid`. A
  `sessions` table stores only `sha256(id)` and a per-session CSRF token.
  Sessions expire after 30 minutes idle or 12 hours in all. Expired rows are
  swept on creation, and a cap of 10,000 live sessions gives 503. Create,
  update and delete need a live session, an absent or own `Origin`, and a
  matching `csrf` field under `crypto::equal`; otherwise 403 with no change.
  The cap is a denial-of-service lever, so slice 5 must not make login depend
  on it. This is slice 4 of ADR 0098.
- **ADR 0100 — A3: Granite session-cookie and CSRF helpers.** Granite gains
  `request_session_cookie` (absent, present or invalid, classified from the
  raw `Cookie` field; it never adopts a malformed or repeated value), `set_session_cookie` and `clear_session_cookie`
  with the fixed `__Host-sid` attributes, `csrf_matches` (using `crypto::equal`)
  and `origin_allowed`. They are stateless: the application stores sessions.
  This is slice 3 of ADR 0098.
- **ADR 0099 — A3: the `digest` built-in.** It provides `sha256`, `hmac_sha256`
  and `to_hex` through OpenSSL libcrypto (`EVP_Digest`, `HMAC`). It links
  `-lcrypto` only when used, and implements no new cryptography. This is slice 2
  of ADR 0098.
- **ADR 0098 — A3: sessions, CSRF and passwords (design and slice order).** The
  design:
  - server-side opaque sessions in `__Host-sid` cookies, stored only as SHA-256
    digests, with idle and absolute expiry and rotation on login;
  - a synchronizer CSRF token per session, plus an `Origin` check;
  - Argon2id through OpenSSL `EVP_KDF`, with attempt limits;
  - deny-by-default, tenant-scoped authorization.
  
  It defines six slices, the first of which is ADR 0097. The living plan is in
  `docs/ai/SECURITY.md`.
- **ADR 0097 — A3: the `crypto` built-in.** It provides `random_bytes`, `token_hex`
  and the constant-time `equal`, using OS randomness (`getrandom(2)`, with no
  fallback) through a header-checked shim. It links no library, and it implements
  no cipher, hash or key derivation; those will come from an audited library in
  later slices.
- **ADR 0096 — A2: the workspace graph of one load.** `cave analyze <entry> --workspace`
  (and `quarry analyze --workspace`) reports every module a load reaches: how each alias
  resolved, its file, source fingerprint and public names. It also reports every import
  binding. The facts are recorded by the build's own loader, and the graph is reported
  even when the program has errors.
- **ADR 0095 — A2: read-only queries resolve modules in the loader's order.**
  `--inspect`, `--export` and `--context` resolve an alias as the build does: built-in,
  scoped edge, global `--dep`, then a sibling `<alias>.cave` in the entry's directory.
  The app's own modules become inspectable, and a dependency named like a built-in no
  longer yields facts the build contradicts. Supersedes the read-only precedence note
  from `caa4143`.
- **ADR 0094 — Foreign-syntax diagnostics from one documented reading (A-series).**
  Accepted by the owner (option A, 2026-12-07). Each source file is parsed once, under the
  documented grammar. Parser rules remain only for forms that grammar never accepts (`let mut`,
  `name++`, `name :=`). `and`/`or`/`not`, `elif`, `for … in`, macro and method syntax get
  their clearer messages by refining a diagnostic the documented check already produced at
  that construct. A program valid under the documented grammar therefore keeps its meaning
  and gets no foreign-syntax report, and refinement never yields a zero-error report.
  Repair candidates follow ADR 0086 certainty rules: no fix for a word used as a name, at a
  line end, or for an edit that leaves the statement unparsable. Supersedes the
  audited-range parser rules and the rejected two-reading compatibility layer.

- **ADR 0091 — A2: `--budget` bounds the whole context response (pagination) (A-series).**
  Refines ADR 0090. The context bundle's `--budget` now bounds the **entire JSON response**, not
  just the declarations: the previously-unbounded `omitted` list (one entry per dropped
  declaration, which could push the response past the budget on a large module) is replaced by a
  fixed-size `omitted_count` plus a deterministic `page` `{offset, returned, total, next_offset}`.
  Re-running with `--skip <next_offset>` returns the next contiguous slice (declared order is
  stable → the whole API is walked once). `how_to_request` gives both the next-page command and the
  single-declaration path (`--inspect <alias>::<name>`). A `--budget` too small for the minimum
  response, or for even the next declaration to page, is a clear **usage error** stating the
  minimum bytes — so paging never stalls at a zero-result page. Unbounded + complete without
  `--budget`. **Verified**: `context_bundle_is_bounded_and_grounded` (e2e, rewritten) — whole
  response ≤ budget, complete:false with omitted_count>0 + numeric next_offset, `--skip` continues
  from the cursor and finishes, budget 50 → non-zero usage error; + an acceptance eval
  (`docs/ai/evaluations.md`: under a tight budget an agent saw the bundle was incomplete and
  retrieved the omitted `Options`/`timeout_ms` by name). Deferred: token (vs byte) budget,
  relevance-ordered paging, module/workspace bundle. 522 tests.
- **ADR 0090 — A2: bounded, task-scoped project context (A-series).**
  `quarry analyze --context <alias> [--budget <bytes>]` (over `cave analyze --context`) returns, for
  one **declared** dependency, a `context-bundle`: `binding` (alias → resolved root + source_file),
  `source_fingerprint`, `declarations` (public funcs then referenced struct/enum types, shared
  per-item renderers with export) included as a **deterministic prefix** up to `budget_bytes`,
  `used_bytes`, a `complete` flag, an `omitted` list (`{kind,name}` of what was dropped), and
  `how_to_request` (raise `--budget`, or `--inspect <alias>::<name>`). A bigger budget is a strict
  superset; nothing is dropped silently; unbounded without `--budget`. The binding grounds the
  bundle in the app's declared dependency (not a stray file). Read-only. Listed in `capabilities`.
  **Verified**: `context_bundle_is_bounded_and_grounded` (e2e: full → complete, binding+fingerprint,
  get present, omitted empty; `--budget 600` → complete:false, used ≤ 600, get in omitted,
  how_to_request → `--inspect fetch::<name>`) + an acceptance eval on the dashboard's Fetch
  integration (`docs/ai/evaluations.md`: a fresh agent saw the bundle was incomplete, requested the
  omitted get/Options directly to find the GET signature + `timeout_ms`, and distinguished the app's
  declared fetch from an unrelated loose manifest by binding/fingerprint — no source read). Deferred:
  task-relevance ranking, module/workspace bundles, transitive type following, token budgets,
  freshness. 522 tests.
- **ADR 0089 — A2: offline search over exported manifests (A-series).**
  `cave search [--symbol <name>] [--package <name>] <manifest.json>...` (forwarded by `quarry
  search --compiler <cave> …`) does exact-name search over exported API manifests (ADR 0088),
  reading only the supplied files — no compiler, source, or network. Returns `{schema_version 1,
  query, count, results:[{package, kind, name, signature, defined_at, source_fingerprint,
  manifest}], unsupported_manifests}`. Every match in deterministic order (by package, name, kind,
  manifest), so two packages exporting `get` both come back for the caller to choose. No match →
  `count:0, results:[]`; a non-manifest or unsupported `schema_version` → listed in
  `unsupported_manifests` with a reason (never silently dropped). Each hit carries the manifest's
  `source_fingerprint` (the snapshot); search makes no freshness claim (no source to compare). A
  minimal dependency-free JSON reader (`crates/cave-cli/src/json.rs`) parses the manifests. Listed
  in `capabilities`. **Verified**: `search_over_exported_manifests_resolves_by_name` (e2e: both
  `get`s returned deterministically with signatures + fingerprints; `--package` filter; no-match
  explicit; `schema_version:99` → unsupported; quarry forwards) + an offline acceptance eval
  (`docs/ai/evaluations.md`: an agent resolved which of two `get`s supports GET-with-timeout from
  the exported signatures/types alone — `Options.timeout_ms` + `FetchError::Timeout` — no source,
  no network). Deferred: fuzzy/prefix search, ranking, cross-manifest type resolution, a persistent
  index, freshness. 521 tests.
- **ADR 0088 — A2: exported API manifests (A-series).**
  Opens A2. `quarry analyze --export <alias>` (over `cave analyze --export`) generates a
  deterministic, fingerprinted API manifest for a declared package module from the same compiler
  data as `--inspect` (shared `collect_public_api`): `{schema_version 1, kind:"api-manifest",
  package, source_file, source_fingerprint, functions, structs, enums, unsupported}`. Artifact
  framing vs `--inspect alias`: `source_file`/`defined_at.file` are the module file's **basename**
  (not an absolute path), and `source_fingerprint` is `fnv1a64:<hex>` of the module source — so an
  offline consumer knows which snapshot it describes and can detect staleness. Deterministic:
  regenerating from unchanged input is byte-identical (sorted, declaration-ordered, no absolute
  paths/timestamps). Read-only, builds nothing; unresolved alias → `resolved:false`. Listed in the
  `capabilities` index. **Verified**: `quarry_export_api_manifest_is_deterministic_and_fingerprinted`
  (e2e: byte-identical regeneration; basename paths; fingerprint = FNV-1a of source; get/Options/
  FetchError present, private helpers out; matches live `--inspect`; builds nothing; changed source
  → new fingerprint + updated API) + an offline fresh-agent eval (`docs/ai/evaluations.md`: from the
  manifest file alone, no compiler/source, an agent read get/Options/FetchError + metadata, matching
  live inspection). Deferred: package search over manifests (next A2 slice), multi-module
  aggregation, signing/provenance, a registry format. 520 tests.
- **ADR 0087 — A1: a read-only capabilities query (A-series).**
  Closes A1 with a self-describing index. `cave capabilities [--json]`, forwarded as `quarry
  capabilities --compiler <cave> [--json]` (no manifest — it describes the tool), reports the
  agent-facing queries (`inspect`, `check`, `explain`): each query's `schema_version`, a summary,
  the exact `quarry` invocation, and `read_only:true`; plus a `repair_candidates` section (where
  they appear, supported case, delimiter set, fnv1a64 fingerprint/staleness rule, ambiguous →
  `fix:null`, `auto_apply:false`). **Derived, not hand-maintained**: schema versions come from the
  live constants (`INSPECT_SCHEMA_VERSION`/`CHECK_SCHEMA_VERSION`/`analyze::SCHEMA_VERSION`) and the
  delimiter list from the parser's `TokenKind::repair_insertion`, so it can't drift. `quarry`'s
  bare usage lists `capabilities`, so the index is reachable from a cold start. **Verified**:
  `capabilities_lists_the_agent_queries` (e2e) + an acceptance fresh-agent eval
  (`docs/ai/evaluations.md`): given only the binaries and a manifest, no command briefing, an agent
  discovered the queries, used `inspect` to find the dependency's GET signature (no source read),
  and used `check` to diagnose and apply the offered repair until the project passed — the A1
  workflow discoverable end to end from the tool. Deferred: `context`/`validate` verbs, a schema
  for the capabilities doc itself, JSON-RPC/LSP transport. 519 tests.
- **ADR 0086 — A1: one machine-readable repair candidate (A-series).**
  Extends ADR 0085: where the compiler is *certain* of the precise edit — an unambiguous missing
  closing delimiter (`)`/`]`/`}`) the parser expected — `check --json` attaches a `fix` to the
  diagnostic: `{rationale, file, fingerprint, edits:[{start_line,start_col,end_line,end_col,
  replacement}]}` (a zero-width edit is an insertion). `cave_diagnostics::Diagnostic` gained
  `fix: Option<Fix>`; the parser's `expect` attaches it only for `TokenKind::repair_insertion`
  (closing delimiters). The `fingerprint` is `fnv1a64:<hex>` of the target file's bytes, so an
  agent can reject a stale candidate (apply only if the file still hashes the same). Schema **v2**;
  query stays read-only, builds nothing. **E0500 (use-after-move) is the deliberate negative
  case**: it keeps naming the invalid use + the move but proposes `fix: null` (the compiler can't
  know which value to keep). **Verified**: `check_json_emits_repair_candidate_and_leaves_ambiguous_
  alone` (e2e) — missing `)` → E0100 with an insertion fix whose fingerprint equals FNV-1a of the
  original; applying it clears the diagnostic (re-check ok, exit 0); a changed file is stale;
  E0500 → `fix:null`. Acceptance fresh-agent eval (`docs/ai/evaluations.md`): from the JSON alone
  an agent confirmed the fingerprint matched, applied the edit, and re-checked to green. Deferred:
  more repair producers, multi-edit/confidence levels, non-certain suggestions, auto-apply
  (compiler proposes, never edits). 518 tests.
- **ADR 0085 — A1: structured diagnostics for `quarry check` (A-series).**
  Extends A1 from discovering an API to recovering from a mistake. `cave check --json` (alias
  `--format=json`), forwarded by a new `quarry check --compiler --manifest [--json]` subcommand,
  renders the compiler's diagnostics as one JSON object `{schema_version, ok, errors,
  diagnostics:[{code, severity, message, primary, related, notes}]}`, over the manifest's resolved
  package graph (shared `collect` walk + `--dep-edge`, ADR 0077). Each span is 1-based
  `{file,line,col,end_line,end_col}`; `related` carries the diagnostic's secondary labels (e.g.
  the move that invalidated a later use), `notes` the free-text notes. Script-useful exit status
  (0 clean, non-zero on errors); JSON on stdout, a short note on stderr. `check` builds nothing
  and leaves `quarry-out` untouched. Diagnostic contents are the compiler's existing facts,
  unchanged. **Verified**: `quarry_check_reports_structured_diagnostics` (e2e) — a use-after-move
  Fetch app reports `E0500`, primary "use of `body` after it was moved", related "`body` moved
  here", exit 1, no artifact; repaired → `ok:true` exit 0; build then re-check leaves quarry-out
  byte-identical. Acceptance fresh-agent eval (`docs/ai/evaluations.md`): from the JSON alone an
  agent found the invalid use + the causing move, removed the move, re-checked green, built — and
  the repaired program still sent the exact binary payload (`00 ff 2a 07`) and hit the typed
  `Timeout` (verified independently). Deferred: machine-readable repair candidates, workspace-wide
  check, warning streams, JSON-RPC/LSP transport. 517 tests.
- **ADR 0084 — A1: list a module's public API (A-series).**
  Extends ADR 0083: `--inspect alias` (a bare module alias, no `::`) lists the resolved module's
  whole public API — `functions` (signature/params/ret/kind/span), `structs` (fields), `enums`
  (variants with payload types) — reusing the same package-scoped resolver, so an agent can start
  from just a dependency name, find a function, and learn the types to call it. Deterministic:
  functions/structs/enums each sorted by name, fields/variants in declaration order. Private
  helpers excluded; undeclared package → out-of-scope. An unrenderable declaration is listed in
  `unsupported` (never silently dropped). `schema_version` 2 (the single-symbol response keeps its
  shape at v2). **Verified**: the e2e test now also asserts `--inspect fetch` lists `get` + its
  signature, `Options.timeout_ms`, `Response`, `FetchError.Timeout`, excludes `pack_headers`/
  `do_request`, empty `unsupported`, deterministic order, quarry-out untouched; plus an acceptance
  fresh-agent eval (`docs/ai/evaluations.md`) — from the bare `fetch` alias, no source opened, an
  agent discovered the whole API and wrote a GET-with-timeout program that compiles (passes
  `cave check`). Seam to A2 (the listing is what an API manifest will serve). 516 tests.
- **ADR 0083 — A1: read-only package-symbol inspection through Quarry (A-series).**
  First implementation slice of the adoption program. `cave analyze <entry> --inspect alias::name
  [--json]`, forwarded by `quarry analyze --inspect`, resolves a **public symbol** in a declared
  dependency — through the same package-scoped `--dep-edge` graph a build uses (ADR 0077), and
  **before** the app imports it — and returns its signature + defining source span (`file:line:col`)
  in versioned JSON (`schema_version` 1). Read-only: never loads the entry's placement, never
  builds, emits no object, leaves `quarry-out` byte-identical. Definitive and hallucination-
  resistant: a query always answers and never fabricates a signature; resolution consults only the
  caller's declared bindings, so a made-up symbol → `not-found`, an undeclared package →
  `out-of-scope`, and two packages exposing the same module stay distinct (no global lookup). It
  reports a `pub fn`/`pub extern "C" fn`'s reconstructed signature (params + types as written,
  return type) from the resolved module's parsed source. Documented for agents in
  `docs/ai/INTERFACE.md`. **Verified**: `quarry_inspect_resolves_a_declared_api_and_resists_
  hallucination` (e2e) pins `fetch::get` → true signature at `fetch.cave:148`, made-up → not-found,
  undeclared → out-of-scope, same-alias guard, and quarry-out untouched; plus a fresh-agent eval
  (`docs/ai/evaluations.md`) — an agent found Fetch's GET signature + definition from the query
  alone, no source opened. Seam from A1 into A2. Deferred: module-wide API listing, structs/enums/
  generics, ownership/effect facts, repair/validate verbs. 516 tests.
- **ADR 0082 — A0: adoption-program inventory and first-slice plan (A-series).**
  Opens the owner-approved AI-native application program (CLAUDE.md §§17–18) with its A0 gate: a
  reconciliation of every A-gate against the actual repo, recorded as the living inventory
  `docs/ai/ROADMAP.md` (reusing `evaluations.md`/`features.json`/STATUS/DECISIONS, not duplicating).
  Findings: the agent-facing surface that exists is `cave analyze` (memory/borrow/`--explain`/
  `--compare`, JSON v7) and `quarry analyze` through a real manifest (0077); absent are symbol
  inspection, `capabilities`/`repair`/`validate`/`impact` verbs, API manifests, package/symbol
  search and context bundles — so A1 has a partial foundation and A2+ are unbuilt; the ecosystem
  (Granite/Magma/Fetch/Quartz/SMTP/IMAP/SQLite) is real but has no auth, migrations toolkit,
  Postgres, jobs, billing, storage, observability, or capability enforcement. Reference founder
  app = the mail dashboard (0074), working end-to-end **unauthenticated**; its **first missing
  prerequisite for authenticated use is secure password hashing in `std`** (none exists; OpenSSL
  is linked via `std/tls` but its KDFs are unexposed), with session cookies in Granite as the
  immediate dependent. Selected first slice (A1): **machine-readable inspection of a real package
  API through Quarry** — manifest + symbol name → true signature + defining source location from
  the resolved package graph, read-only, versioned JSON (e.g. a real `fetch` function and its
  `packages/fetch/src/fetch.cave:<line>`); confirmed missing. This ADR starts the program and
  plans one slice; it implements no gate. 515 tests (docs-only).
- **ADR 0081 — Magma: partial writes, a slow-reader guarantee, and a measured comparison (M7).**
  Extends ADR 0080. The loop now carries explicit per-connection state for partial **writes** as
  well as reads: a `phase` (reading/writing) + a `wrote` offset drain a shared response with
  non-blocking `send`, switching the connection to wait for write-readiness via a new `std::net`
  primitive `epoll_mod(epfd, fd, write)` (`EPOLL_CTL_MOD` EPOLLIN↔EPOLLOUT) when a slow reader
  can't take more — so a slow *reader* can't block a ready connection any more than a stalled
  *sender* can (`Conn` stays copyable: the response is shared, only the offset is per-connection).
  A comparison harness (`packages/magma/bench`) serves one fixed plaintext route two ways —
  `worker` (Granite-style single worker, blocking accept/recv/send, one connection at a time =
  `prefork(1)`) and `magma` (the readiness loop) — identical in everything but the I/O model; it
  is a harness, not a flag inside `granite.cave` (that needs the deferred per-request handler).
  **Verified**: `magma_slow_reader_does_not_block_a_ready_connection` (e2e) — a client reading a
  ~40 KB response slowly does not delay a second client, both served; and `bench/magma_compare.py`
  — **fast load** (no stalls): worker ~12k req/s / p95 ~4.5 ms vs magma ~11k / ~6.0 ms (blocking
  worker a touch faster); **stall load** (4 slow readers): worker ~21 req/s / p95 **~9.7 s** vs
  magma ~7.2k / p95 **~3.3 ms**, similar peak RSS (~1.7 MB). Magma helps exactly where an async
  model should. 515 tests. Deferred: the in-Granite opt-in flag (needs the handler interface),
  keep-alive/bodies, TLS, multiple workers, EAGAIN-vs-error `recv`/`send`.
- **ADR 0080 — Magma: a single-worker readiness event loop (M7, first slice).**
  Starts Magma, Cave's native I/O runtime Quarry, with the smallest question: can one worker
  wait on many connections at once, so a stalled client does not hold up a ready one? Adds the
  minimum readiness primitive to `std::net` (all libc, no `-l`): `set_nonblocking` (O_NONBLOCK),
  `epoll_create`/`epoll_add`/`epoll_del`, and `epoll_wait1(epfd, timeout_ms) -> i64` returning one
  ready fd (`>= 0`), `-1` timeout, or `-2 - errno` (one fd per call → array-free FFI; level-
  triggered). The event loop is native Cave (`packages/magma`): `serve_until` keeps a `[Conn]`
  table (copyable `{fd, deadline, crlf, state}` — no per-connection buffer, since an owning
  element cannot be moved out by index; a CRLF-CRLF state machine handles chunk boundaries),
  multiplexes through one epoll instance, waits only until the nearest deadline, serves a complete
  request with a fixed response (**served**) and closes a connection that misses its deadline
  (**expired**). Plaintext, one worker, fixed response. Verified by
  `magma_one_worker_serves_ready_client_while_another_stalls` (e2e): with an 800 ms budget, a
  client sending half a request stalls while another sending a complete request is served in
  < 500 ms (≈0.2 ms measured), the stalled one is expired and closed, both sockets released
  (`served=1 expired=1 released=2 errors=0`). Deferred: a per-request handler, keep-alive/bodies,
  TLS, multiple workers/thread sharing; next step is to integrate into Granite behind a flag and
  measure against the process-worker model. 514 tests (one pre-existing, unrelated IMAP env
  failure).
- **ADR 0079 — A small Linux developer preview (experience/packaging).**
  Frames the near-term deliverable: make Cave **easy to try from a clean Linux checkout**,
  led by two one-command experiences that already exist and are verified — the full-stack
  dashboard demo (ADR 0074) and the "show me why" placement walkthrough (ADR 0075–0078). The
  top-level `README.md` now **leads** with both, right after the intro: (1)
  `examples/dashboard-demo/run.sh` builds and runs the whole mail-dashboard pipeline and checks
  a fixture; (2) `quarry analyze … --explain … --compare …` asks the compiler why a buffer got
  its backing and whether another strategy would move it, then `bench/` scripts measure whether
  a move helps. Linux first (`cargo`, `cc`, `openssl` CLI, `libssl`/`libsqlite3`/`libcurl`). New
  analysis flags and package-manager features are **parked** (not cancelled) while the
  clean-checkout experience is made easy and kept reliable. No renamed roadmap milestone, no new
  semantics or flags — documentation and sequencing over existing, tested features. Verified by
  running `run.sh` end to end (counts `3 2 1 1 0`, `OK`, exit 0) and the README's verbatim
  step-2 command (dashboard buffer → heap, mut-borrowed, would NOT move). 513 tests.
- **ADR 0078 — Placement comparison in `cave analyze` / `quarry analyze` (M4/AI).**
  Extends ADR 0075–0077: `--explain FILE:LINE` now reports the allocation under the **current
  build** strategy (`Strategy::Heap`, the shipped default), and `--compare <strategy>` adds a
  **hypothetical** second result for the same allocation under an explicitly requested strategy
  (`heap`/`data-stack`/`data-stack-all`). Both come from the same planner (`placement::plan`);
  the two plans share slot ids, so the hypothetical is paired by slot. Text adds a
  `hypothetical` line and a `would move?` verdict (`WOULD move … heap -> data-stack` / `would
  NOT move it (ineligible: <reason>)`); JSON adds a `hypothetical` object `{strategy, backing,
  selection, selection_reason, moves}`, present only when comparing (schema **v7**). `--compare`
  requires `--explain`, plans but never builds (no object written), and `quarry analyze`
  forwards it through the manifest. Answers "would changing the strategy move this buffer?".
  Two cases: the dashboard buffer stays on heap under both (ineligible, mut-borrowed → would
  NOT move); an eligible bounded loop temporary moves to the data stack under `data-stack`
  (cost-model-data-stack → WOULD move). Placement selection otherwise unchanged. 513 tests.
- **ADR 0077 — `quarry analyze`: manifest integration for `cave analyze` (M4/M8/AI).**
  Adds a `quarry analyze` subcommand that accepts the same manifest as `quarry build`,
  resolves the identical package-scoped dependency graph (same `collect` walk), and forwards
  the query to `cave analyze` as `--dep-edge` bindings — so a package entry file with `use`
  imports is analyzed from one command with no hand-written `--dep` flags. `cave analyze` now
  accepts `--dep-edge <importer-dir> <alias> <root>` (the form `cave build` already took), so
  analysis resolves modules exactly as a real build does rather than via a flat global `--dep`
  map. `--explain`/`--json` are forwarded verbatim; `analyze` adds no `-o` and no `--link`, so
  it emits no object and leaves any existing `quarry-out` byte-identical, even on failure.
  `build` rejects `--explain`/`--json` and vice versa. Placement behavior unchanged (wiring
  slice). Verified: `quarry analyze … --explain main.cave:3` on a dashboard-shaped project
  (buffer handed out by `&mut`) reports heap/mut-borrowed and the borrow site (text + JSON
  schema v6) from a different cwd with no `--dep`; an invalid dependency gives the usual
  Quarry diagnostic before the compiler runs; the executable is untouched after both a good
  and a failed analyze. 513 workspace tests.
- **ADR 0076 — Source locations for every ineligibility reason in `cave analyze --explain`
  (M4/AI).** Refines ADR 0075: `--explain` now points at the source use(s) responsible for
  *any* data-stack ineligibility, not only `escapes-frame`. `SeqDecision.escape:
  Option<EscapeSite>` becomes `sites: Vec<ReasonSite>` (`ReasonSite{span, kind}`; `SiteKind`
  = returned/passed-to-call/moved-out/mut-borrow/call-origin). Per the component's reason:
  `mut-borrowed` → **every** `&mut` borrow (captured at the `Borrow{kind:Mut}` instr; text
  labels "N sites" when >1); `foreign-buffer` → the store that brought the buffer in
  (`call-origin`), **only when traceable** (a parameter has no store/site), and such a
  buffer (no local `seq_new`) is made queryable by its binding line; `escapes-frame` → the
  escaping use(s), unchanged. Captured during the existing scan; placement behavior
  unchanged. JSON `escape` object → `sites` array (schema **v6**). Docs corrected: the
  reasons are framed as *Cave's current placement rule* (data-stack admits only
  non-escaping, non-`&mut`-borrowed, frame-local buffers); ADR 0075's "heap never relocates"
  framing for mut-borrowed was stronger than the compiler establishes (heap can reallocate
  too). Verified: a buffer with two `&mut` borrows lists both sites (text + JSON); a foreign
  buffer gets a call-origin site; escape/eligible unchanged. **The dashboard question is now
  one command:** `--explain …:186` reports `send_json` `body` as heap, mut-borrowed, caused
  by main.cave:187:19 — straight at `build_json(c, &mut body)`. 512 workspace tests.
- **ADR 0075 — `cave analyze --explain`: why did this buffer go to the heap? (M4/AI).**
  Extends `cave analyze --memory` so a person/agent can ask about one allocation by
  `FILE:LINE` (or bare `LINE`) and get the compiler's answer to a single question —
  *why did this buffer go to the heap?* Reports, per matching allocation: the allocation
  site (file:line:col, elem type, fn), data-stack **eligibility** (yes / no + reason:
  escapes-frame / mut-borrowed / foreign-buffer), the selected **backing and why** (the
  `Selection` reason as a sentence), and — when ineligibility is `escapes-frame` — the
  **escape site** (the use that let it leave the frame, tagged returned / passed-to-call
  / moved-out). Reuses `placement::plan`; the only new facts are two spans per decision
  (`alloc_span`, `escape: EscapeSite{span,kind}`). Text + JSON (schema v5, new `explain`
  object `{query, parsed, matches:[…]}`). `cave analyze` also gained `--dep name=dir` so
  a package entry (e.g. the dashboard app) with `use` imports can be analyzed. Verified:
  returned → escapes-frame + `return` site; passed-by-value → call site; non-escaping
  local → eligible/heap/no escape site; no-allocation line → clear message; FILE:LINE by
  basename. First real case: the dashboard's `send_json` `body` (main.cave:186) → heap,
  mut-borrowed (`&mut`-borrowed by `build_json`). 512 workspace tests. Deferred: borrow/
  origin locations for mut-borrowed/foreign, non-sequence allocations, Quarry-manifest
  deps for `--explain`.
- **ADR 0074 — Reproducible full-stack dashboard demo (M8).** A one-command demo
  (`examples/dashboard-demo/run.sh` + README) builds and runs the whole Cave
  mail-dashboard pipeline from a clean checkout — a checked-in synthetic Postfix log →
  Maillog (count) → dashboard (store in SQLite) → Granite over **loopback TLS** (serve
  `/counts`) → the counts TUI (fetch over TLS, display) — and verifies the displayed
  counts equal the fixture (sent=3, deferred=2, bounced=1, malformed=1, oversized=0). To
  make the stack TLS end-to-end, the TUI gained a TLS fetch path (`fetch_counts` takes a
  `ca`: non-empty → `https://` verifying against it, empty → plaintext), an interactive
  trailing `[ca]` arg, and a headless `counts-tui show <port> <ca> [timeout]` that prints
  the five counts for scripting/verification. Everything runnable is native Cave built
  with Quarry (the only non-Cave parts are std's OpenSSL/SQLite/libcurl shims and a
  one-shot `openssl` CLI cert). Verified by `dashboard_demo_tui_shows_fixture_counts_over_tls`
  (e2e): end2end stores `3 2 1 1 0`, served over TLS, and `counts-tui show` over HTTPS
  prints `3 2 1 1 0` = the fixture. 511 workspace tests. Groundwork for the "show me why"
  agent evaluation. Deferred: a Cave demo orchestrator binary, packaging, non-loopback.
- **ADR 0073 — Credential hardening: stdin as the password path, reject control chars
  (M8).** Makes stdin (`-`) the documented `imap-check` password path and deprecates the
  positional password (which now prints a stderr warning but still works). In the library,
  `login` validates `user`/`pass` with `safe_credential` and returns the new `BadCredential`
  (code 13) **without sending anything** if either contains CR (13), LF (10), or NUL (0) —
  an IMAP quoted string cannot hold them, and allowing them would risk CRLF command
  injection; validation lives in `login`, so every consumer is protected. Verified with the
  fixture's command log: a CR (via stdin), NUL (via stdin), and LF (embedded in the
  positional arg) each → exit 13 with **no LOGIN received** (the log records command words
  only, never arguments); a valid password with `"`/`\` on stdin authenticates (exit 0,
  LOGIN sent). 510 workspace tests. This is the last IMAP change before **pausing IMAP
  feature work**; the read-only workflow (resolve → verify TLS → auth/preauth → CAPABILITY/
  EXAMINE/UID FETCH header) is complete and documented. Deferred (paused): AUTHENTICATE/SASL,
  LOGINDISABLED, mailbox writes, full-message/ranged FETCH, terminal prompt/credential
  stores.
- **ADR 0072 — Password input via stdin for imap-check (M8).** A process's arguments are
  world-readable (`ps`, `/proc/<pid>/cmdline`), so passing the LOGIN password as an argument
  (ADR 0070) can leak it. `imap-check` now reads the password from **stdin** when `<pass>`
  is `-` (one line, up to the first LF, a preceding CR stripped), via `fs::read(0, …)` (no
  new std surface); the username stays an ordinary argument, and a literal password still
  works for fixtures. Stdin over an env var (which `/proc/<pid>/environ` exposes and
  children inherit) or a password file (a path to manage). Verified by
  `imap_password_from_stdin_keeps_it_out_of_argv` (password with `"`/`\` piped on stdin →
  authenticates; never in argv). 508 workspace tests. **Real-account compat (read-only):**
  re-ran against `box.theultr.com:993` with the password on stdin (argv had only the
  username and `-`) → EXAMINE INBOX `EXISTS=0 UIDVALIDITY=1795802070 UIDNEXT=2`, exit 0
  (empty mailbox, so no FETCH; nothing appended). Deferred: env/file inputs, terminal
  prompt, credential stores.
- **ADR 0071 — Attribute the FETCH literal from the whole record (UID after the literal)
  (M8).** Refines ADR 0068: IMAP FETCH data items may appear in any order, so a record can
  carry the `BODY[HEADER]` literal first and the `UID` after it. The reader is restructured
  around a record (`read_record`): it consumes one untagged FETCH record in full (a line
  ending in `{N}` is followed by N octets, then continues; a line with no trailing literal
  ends the record), accumulating the record's structure (every line minus literal octets)
  and HOLDING the first literal as the header. Only once the record is complete is the UID
  read from the whole structure (via `fetch_uid`), so it matches whether it precedes or
  follows the literal; the held header is kept iff the record's UID equals the requested
  one, still returned only after the matching tagged `OK` (else `NoMatch`). Bounds unchanged
  per record (oversized → ReplyTooLong before reading, close mid-literal → Transport, one
  deadline covers the record). Header octets are excluded from the structure, so content
  can't be mistaken for a UID. Verified: a record whose UID follows the literal → matched,
  exact bytes; the same with an unrelated trailing UID → NoMatch; all earlier fetch checks
  unchanged. 507 workspace tests.
- **ADR 0070 — Authenticated read-only IMAP access (LOGIN) (M8).** Adds `LOGIN` so the
  IMAP client can authenticate to a server that greets `* OK`, then do its read-only work.
  `connect_auth` shares the TLS dial with `connect_implicit` (factored into an internal
  `dial`) but accepts an `* OK` (or `* PREAUTH`) greeting (`* BYE`/other → `Protocol`);
  `login(s, user, pass)` sends `LOGIN <user> <pass>` with both as IMAP quoted strings
  (`put_quoted` wraps in `"` and backslash-escapes `"`/`\`), a tagged `OK` succeeds and a
  tagged `NO`/`BAD` is the new `AuthFailed` (code 12). Credentials are sent only within
  the verified TLS channel and never logged. `imap-check` gained optional trailing
  `[user] [pass]`; a non-empty user selects the auth path. Everything after login
  (CAPABILITY/EXAMINE/UID FETCH) is unchanged and read-only. Verified against an `* OK`
  fixture (expected password has a `"` and `\`, exercising quoting): authenticated EXAMINE
  → metadata; authenticated UID FETCH → exact header; wrong password → AuthFailed. 505
  workspace tests. **Real-account compat check (read-only):** the Cave client ran against
  `box.theultr.com:993` (Dovecot) — DNS resolve, implicit TLS verified vs the system trust
  store, `* OK`, LOGIN, EXAMINE INBOX → `EXISTS=0 UIDVALIDITY=1795802070 UIDNEXT=2`, exit
  0 (empty mailbox, so no FETCH; nothing appended). Deferred: AUTHENTICATE/SASL,
  LOGINDISABLED, mailbox writes, full-message FETCH.
- **ADR 0069 — Non-loopback connection support (resolve-and-connect) (M8).** Adds
  `net::connect_host(host, port)`: `cave_net_connect_host` resolves `host` with
  `getaddrinfo` (`AF_UNSPEC`, `SOCK_STREAM`) and connects, trying every resolved address
  in turn (so a name resolving to both IPv6 and IPv4 reaches a server on either); returns
  the fd, `-1` on resolution failure, `-errno` if none connected. No new library (libc).
  The IMAP `connect_implicit` now calls `connect_host(hostname, port)` instead of
  `connect_loopback(port)` — the one `hostname` is both the connect target and the cert
  name, so `127.0.0.1` behaves as before, `localhost` resolves locally, a DNS name over
  the network. `connect_loopback` stays for the SMTP client/Granite; loopback-first is
  unchanged (resolution is opt-in per call). Verified: a preauth fixture bound to
  `127.0.0.1` driven via `localhost` (resolves to 127.0.0.1, cert now has a `DNS:localhost`
  SAN) connects and runs; an unresolvable name → `Connect`, no hang. 502 workspace tests.
  Deferred: authenticated access (next slice), non-blocking resolution, happy-eyeballs,
  SMTP non-loopback.
- **ADR 0068 — Attribute the fetched literal to the requested UID (M8).** Refines ADR
  0067: the command is now `UID FETCH <uid> (UID BODY.PEEK[HEADER])` and the header is
  returned only from the `FETCH` record whose `UID` equals the one requested — the tagged
  `OK` confirms completion, the `UID` confirms ownership. `fetch_uid(line)` reads the
  `UID <n>` data item (the number after `UID ` where it follows `(` or a space); since the
  UID is on the intro line before the literal, ownership is decided first — a matching
  record's octets are read into the result, any other record's literal is read into a
  throwaway to stay byte-aligned. Returned only on the matching tagged `OK` **and** only
  if a record named the UID; a completed command that never named it is the new `NoMatch`
  (code 10). Size/truncation/deadline checks unchanged and apply to every literal. Verified
  with an unrelated `FETCH (UID 99)` before the requested `(UID 100)` record (decoy skipped,
  UID 100 bytes returned exactly) and an `OK` that never names UID 100 (`NoMatch`). The
  `imap-check` usage exit moved to 11. 501 workspace tests. The `(UID …)` form matches real
  Dovecot. Closes the UID FETCH design from ADR 0067.
- **ADR 0067 — Read-only UID FETCH of a bounded header block (M8).** Adds
  `uid_fetch_header(s, uid, max_bytes) -> Result<bytes, ImapError>` to the `imap` Quarry:
  `UID FETCH <uid> BODY.PEEK[HEADER]` (`BODY.PEEK` keeps it read-only — no `\Seen`). A
  fetched header is an IMAP **literal**, not line-framed: the untagged line ends with
  `{N}` and exactly `N` octets follow (CRLFs, blank lines, `.`/`)` lines). The reader
  detects the trailing `{N}` (`literal_size`: count, `-1` none, `-2` malformed), rejects
  a declared length past `max_bytes` as `ReplyTooLong` **before** reading, then
  `read_exact` reads exactly `N` octets (draining the carry buffer first, leaving extra
  octets for the next line); a close before `N` → `Transport` (truncated), the deadline →
  `Timeout` (told apart by the clock since `cave_tls_recv` returns `<= 0` for both). The
  bytes are returned **only** on the matching tagged `OK` (a tagged `NO`/`BAD` →
  `Protocol`, no bytes; an `OK` with no literal → empty). One whole-response deadline
  (ADR 0066). `imap-check` gained a `<uid>` arg (`0` = metadata path, else fetch →
  stdout). Verified: split literal reassembled exactly; literal+completion in one read;
  oversized → ReplyTooLong; truncated → Transport; tagged NO after literal → Protocol/no
  bytes; trickled literal (≈900 ms) vs 600 ms budget → Timeout under one deadline. 499
  workspace tests. Cross-checked against a real Dovecot server (its `UID FETCH
  BODY.PEEK[HEADER]` is `* 1 FETCH (UID 1 BODY[HEADER] {104}` + octets + `)` + tagged OK —
  the exact shape parsed; EXAMINE `UIDVALIDITY 1795802070` exercised the 32-bit range).
  Deferred: AUTH/non-loopback (so a real server can't be driven yet), mailbox writes,
  full-message/body-part/multi-item/ranged FETCH.
- **ADR 0066 — Typed EXAMINE mailbox metadata and a whole-response deadline (M8).**
  `imap`'s `examine` now returns `Result<Mailbox, ImapError>` with typed summary fields
  — `EXISTS`, `UIDVALIDITY`, `UIDNEXT`, each present-or-absent (`has_*`/value, accessed
  via `mailbox_*`; absent is distinct from `0`). The reader scans each untagged `* `
  line for exactly those fields (`* <n> EXISTS`, `[UIDVALIDITY <n>]`, `[UIDNEXT <n>]`),
  ignoring all others (FLAGS/RECENT/PERMANENTFLAGS/…), so order and interleaving do not
  matter; numbers are IMAP 32-bit unsigned (`0..4294967295`) and a malformed,
  unterminated, or out-of-range number is rejected with the new `BadMetadata`
  (`err_code` 9). Metadata is returned **only** after the matching tagged `OK`; a tagged
  `NO`/`BAD` yields `Protocol` and no metadata. Separately fixes the reply deadline: the
  TLS shim's monotonic clock `cave_tls_now_ms` is made non-static and declared in Cave,
  so a command computes **one** absolute deadline (`now + timeout`) and `read_line`
  passes the *remaining* time into each `cave_tls_recv` — the budget shrinks across
  lines and is never renewed per line (ADR 0065 reset it per receive). Applies to the
  greeting and every command response. `imap-check` emits the metadata on stdout
  (`EXISTS=<n|none> …`); its usage exit moved to 10. Verified: all-present; missing →
  `none`; reordered+interleaved; tagged NO → Protocol with no metadata; malformed /
  overflow → BadMetadata; and a trickled response (3×300 ms vs a 600 ms budget) → Timeout
  under one whole-response deadline (a per-line budget would have completed). 493
  workspace tests. Shim change rebuilds the compiler; no Cave compiler semantics change.
  Deferred: AUTH, mailbox writes, FETCH/SEARCH/IDLE/UID, a general response-code parser.
- **ADR 0065 — Read-only IMAP client over implicit TLS (M8).** A second mail-protocol
  Quarry (`packages/imap`), independent of `smtp`, reusing only `std`'s `net`/`tls` — to
  exercise the shared TLS transport with a different wire protocol. Read-only and
  preauthenticated: `connect_implicit` reads the greeting and requires `* PREAUTH` (a
  `* OK`/login-required greeting → `NotPreauth`; this slice does no AUTH), then
  `capability`, `examine` (read-only mailbox open — `EXAMINE`, never `SELECT`/`\Seen`/
  expunge), `logout`. IMAP is **tagged**, not numeric like SMTP: each command gets a
  per-session tag (`A1`, `A2`, …) and the reply reader consumes untagged (`*`) and
  continuation (`+`) lines until **the line tagged with that command's tag** (matched by
  the tag + space, so `A1` ≠ `A10`), then requires `OK` (`NO`/`BAD` → `Protocol`).
  Replies are bounded (each line ≤ 64 KiB, each response ≤ 256 lines). `Session { fd,
  tls, timeout, carry, tagnum }` over the TLS record layer (ADR 0060/0061) under one
  absolute deadline; implicit-TLS only, so `tls` is always set (no STARTTLS/plaintext
  dispatch). `err_code`: 1 Connect / 2 CertUntrusted / 3 HostMismatch / 4 Timeout / 5
  Transport / 6 Protocol / 7 ReplyTooLong / 8 NotPreauth. Verified against an isolated
  preauth server: happy path (CAPABILITY/EXAMINE/LOGOUT, each tag-matched, reading past
  untagged responses); stalled reply → Timeout (bounded); non-PREAUTH greeting →
  NotPreauth; untrusted cert → CertUntrusted and wrong host → HostMismatch, each before
  any command (the shared transport verifies the peer for this protocol too). 487
  workspace tests. No compiler change. Deferred: AUTH/credentials, mailbox writes,
  FETCH/SEARCH/IDLE/UID, typed CAPABILITY/EXAMINE data, DNS.
- **ADR 0064 — Library-enforced TLS boundary for the SMTP envelope (M8).** Moves the
  "TLS before any envelope or message data" guarantee from the `smtp-send` CLI flow
  into the `smtp` library. `mail_from`, `rcpt_to`, and `send_data` now check
  `encrypted(s)` (`s.tls != 0`) first and return the new `SmtpError::NotEncrypted`
  **without touching the socket** on a plaintext session — so a caller that connects
  plaintext and forgets to upgrade, or ignores a failed `starttls`, cannot leak the
  envelope or body in the clear. `err_code(NotEncrypted) == 9`. Verified by
  `tls_smtp_library_refuses_envelope_without_tls`: a new `noupgrade` app mode drives the
  library directly (greet, EHLO, then the envelope on a plaintext session); the library
  returns exit 9 and the STARTTLS-capable server receives **EHLO but no MAIL FROM, RCPT
  TO, or body**. 483 workspace tests. Deferred unchanged from ADR 0063.
- **ADR 0001 — Workspace layout and M1 scope.** Five-crate Cargo workspace
  (`cave-diagnostics`, `cave-syntax`, `cave-sema`, `cave-codegen-c`,
  `cave-cli`); `cave-ir`/CFG deferred to M2; M1 subset = scalars + control flow
  + functions; no external dependencies; `#![forbid(unsafe_code)]` in compiler
  crates.
- **ADR 0002 — Integer overflow and literal typing.** Wrapping two's-complement
  arithmetic (provisional; checked mode planned), trapping division by zero,
  bidirectional non-negative literal typing, no implicit `i32`/`i64` conversion.
- **ADR 0003 — A portable C backend first.** Emit UB-free C11, invoke `$CC`/`cc`;
  inline runtime prelude; identifier mangling via unique binding ids.
- **ADR 0004 — Five-axis memory-model separation.** Ownership, reference/alias,
  physical location, allocation, and reclamation are independent axes with a
  one-way (downward) dependency. Ownership/aliasing produce facts; placement/
  allocation/reclamation consume them and may not change observable semantics.
  Placement never repairs an unsafe program. Keeps Cave from collapsing into
  "Rust with different syntax" and makes adaptive allocation (M3/M4) possible.
- **ADR 0005 — The typed CFG IR (`cave-ir`).** Basic blocks + terminators;
  hybrid model of mutable slots (`Load`/`Store`) and block-local SSA values;
  short-circuit `&&`/`||` lowered to branches; spans on every instruction;
  `StorageLive`/`StorageDead` and a `Placement` annotation as the first
  memory-model fact layer. Verifier + textual printer; the C backend consumes
  the IR.
- **ADR 0006 — Aggregates: structs and fixed arrays (M2.2).** Nominal structs
  (recursion rejected), structural fixed arrays `[T; N]`; value-copy semantics
  (all copyable); no uninitialized reads by construction; places with field/
  index projections; runtime bounds checks; C structs + array wrapper structs.
- **ADR 0007 — References and the M2.3 borrow model.** Shared `&T` (copyable)
  and exclusive `&mut T` (non-copyable) references; conservative, lexical,
  non-escaping; a CFG gen/kill borrow checker with projection-sensitive overlap
  (disjoint fields and constant indices; dynamic indices conservatively
  overlap). No reference returns/aggregates/reborrow/`var` refs (documented
  conservative restrictions). References lower to plain C pointers (no
  `restrict`). Introduces Go-style automatic statement termination so that
  statements like `*r = v` are not absorbed into the previous line.
- **ADR 0008 — Reference provenance invariants.** Documents the conceptual
  reference model (origin, referent, capability, validity region, invalidation)
  and the invariants the dereference-skip relies on. Rather than implement full
  provenance dataflow now, the verifier *mechanically enforces* the invariants
  (no reborrow, no reseating, storage liveness). No future feature may weaken
  these without replacing them with a verified mechanism.
- **ADR 0009 — Differential execution.** A reference interpreter over the typed
  IR (`cave-ir::interp`) is the executable semantic oracle; differential tests
  require the interpreter and every backend / optimization level to agree on
  observable behavior.
- **ADR 0010 — M3 architectural plan.** Data-stack milestones M3.0–M3.6, the
  logical-frame-vs-physical-backing distinction, the `may_invalidate` effect,
  and an M4-extensibility review. (Plan; proposed.)
- **ADR 0011 — Ownership, moves, destruction, initialization (M3.0).** Copyable
  vs move-only and needs-drop as independent type properties; moves transfer
  ownership (not a copy/allocation); a CFG definite-initialization/move checker
  (`cave-ir::initck`); exactly-once destruction with no double/uninit drop;
  traps run no destructors; **partial moves conservatively rejected**. IR gains
  explicit `Move`/`Drop`. Move-only does **not** imply heap allocation.
- **ADR 0012 — Placement-agnostic owning sequences; heap baseline.** The dynamic
  sequence's semantics are independent of backing strategy; owned-heap backing
  is the correctness baseline (not the permanent default); data-stack backing is
  specified alongside and must ship in M3 for a restricted non-escaping subset;
  no runtime allocator dispatch when placement is static; `may_invalidate` and
  relocation safety implemented from M3.2; M4 does adaptive *selection*.
- **ADR 0013 — Dynamic sequence `[T]` spec.** Move-only, needs-drop owning
  sequence; `seq_new`/`push`/`len`/indexing builtins; doubling growth with
  capacity-overflow and allocation-failure traps; exactly-once drop; `[T]`
  element type copyable in the first slice; conditional ownership rejected
  (`E0505`); `may_invalidate(s)` on growth; heap and data-stack backings.
- **ADR 0014 — Data-stack backing for `[T]`.** Second backing (axis 4), chosen
  statically with no runtime dispatch. One bump-arena **frame per function**;
  buffers grow **in place** at the frame top else **relocate-and-abandon** —
  only the growing sequence's own buffer ever moves, so unrelated live
  references stay valid; collective reclamation at function exit. Eligible
  subset is conservative and non-escaping (not returned, not passed by value,
  not `&mut`-borrowed, frame-local buffer); ineligible sequences fall back to
  heap (not an error). Selected via the experimental option
  `--experimental-placement`, no source syntax. Nested-scope frames and
  resource-bearing elements are deferred.
- **ADR 0015 — Strings and binary data (`u8`, `bytes`, `str`).** Four
  representations: owning `bytes` and `str`, borrowed byte/string views. `u8` is
  a new unsigned 8-bit integer (wrapping, no implicit conversion). `bytes` is an
  **alias for `[u8]`** (no duplicated allocator), carrying no encoding
  invariant. `str` (deferred) is a distinct type over the same storage with an
  enforced UTF-8 invariant, built only from literals or validated conversion;
  invalid UTF-8 never silently replaced. Byte-indexed, O(1) length, no hidden
  char indexing; slice views need a reference-model extension and are deferred.
  Implemented bytes-first: M3.3a = `u8` + `bytes`.

- **ADR 0170 — A type parameter wins over a type of the same name
  (2026-12-10).** Inside a generic function or enum, a bare name matching a
  type parameter means the parameter, even when a struct or enum of that
  name is in scope; E0205 is a warning at the parameter (Cave's first
  non-fatal diagnostic). Settled before beta.1 because
  `first::<i32>(T { v: 7 })` was accepted with the type argument ignored.

## Proposed (not yet implemented)

- **ADR 0246 — `--inspect` describes public constants by checked type and
  value** (tooling; proposed 2026-12-14, implemented on the unmerged local
  branch `dev/inspect-constants`). `kind: "const"` with `type` and a
  `value` string written as `print` writes it; a module listing's
  `constants`; `not-checked` when there is no value. Types with a named
  array length (ADR 0241) are shown with the checked length (branch
  `dev/inspect-named-lengths`). `--export` and the context bundle are
  unchanged.

- **ADR 0222 — hash flooding in `ByteMap` and `Map`** (std; option B
  chosen by the owner 2026-12-12 for detailed design; not implemented):
  the fixed FNV-1a index is quadratic on chosen keys. B is bounded
  probing with a deterministic fallback (no secret). Before
  implementation: specify lookup, growth and removal across both
  indexes, keep the observable entry order, and benchmark ordinary
  workloads.

- **Unused generic functions** (owner direction 2026-12-12; no ADR yet):
  for 0.2, check at declaration the errors that do not depend on the
  type argument (unknown names and types, for example), and keep
  type-dependent checks at instantiation. This can reject source that
  is accepted today, so it needs an ADR and a migration note.

- **Decision L1, literal-only integer arithmetic** (owner direction
  2026-12-12; no ADR yet): favour contextual typing in a later beta. An
  ADR must specify range and overflow behaviour and keep the meaning of
  every expression that is valid today.

- Typed ownership/region IR and CFG as a dedicated `cave-ir` crate (M2).
- Checked/trapping arithmetic mode and its link to `@no_panic` cost contracts.
- Explicit integer conversions and literal type suffixes.
- Cranelift backend for fast builds; LLVM backend for optimized releases.

## Rejected / superseded

- *Direct C signed arithmetic* — rejected (UB); superseded by ADR 0002 helpers.
- *Relying on `-fwrapv` for soundness* — rejected (correctness must not depend on
  a compiler flag); superseded by ADR 0002.

## Conventions

- Direct user instructions govern the task; adopted specs (`docs/spec/`) govern
  language semantics; proposed ideas override neither.
- Diagnostic codes are append-only and never renumbered (`cave-diagnostics`).
- **ADR 0017 — Module system (M5).** One file is one module; declarations are
  private unless `pub`; `use m::item` imports an exported name and `m::item`
  works directly; import/local collisions are errors; **type identity includes
  the defining module**. The bootstrap compiler loads local sources and
  explicitly-supplied dependency roots (`--dep name=dir`), linking modules into
  one qualified-name program; this is the interface Quarry (M8) will drive.
  Glob imports, re-exports, manifests, dependency solving, lockfiles,
  registries, and publishing are deferred (Quarry stays Cave-native, M8).
- **ADR 0018 — Tagged unions (M5).** `enum` types: a value is exactly one
  variant, each carrying zero or more positional, copyable payload fields.
  Construction is always enum-qualified (`Enum::Variant[(...)]`); consumption is
  an exhaustive `match` **statement** (every variant exactly once, no wildcard,
  positional binders scoped to the arm). Type identity includes the defining
  module, and `pub enum` exports the type with all its variants. IR gains
  `MakeEnum`/`EnumTag`/`EnumField`; the C backend lowers to a `{ tag; union }`
  struct and the interpreter models `Enum(variant, fields)`. Diagnostics
  E0700–E0704. This is the concrete use case motivating generics; deferred:
  match expressions, wildcard/nested patterns, owning payloads, and generic
  enums (`Option<T>`/`Result<T, E>`).
- **ADR 0019 — Generics via monomorphization (M5).** Generic `enum`/`fn`
  declarations, applied types (`Option<i32>`), explicit type arguments
  (turbofish `f::<T>(...)`), and inference (function type arguments from argument
  types; enum type arguments from payload arguments or the expected type).
  Resolved entirely in the checker by monomorphization — each `(generic,
  concrete types)` pair becomes a concrete enum/function with an injective,
  length-prefixed instance name, leaving the IR, C backend, and interpreter
  untouched. `Option<T>`/`Result<T, E>` are now ordinary library enums.
  Diagnostics E0705–E0707; type arguments and payloads must be copyable.
  Deferred: turbofish on construction, generic structs, trait/where bounds, and
  a standard-library prelude with `?` propagation.
- **ADR 0020 — The `std` module and `?` error propagation (M5).** `Option<T>`
  and `Result<T, E>` ship as `pub` generic enums in a built-in `std` module
  (source embedded via `include_str!`, injected by the loader when `std` is
  referenced), imported explicitly (`use std::Option`) ahead of an automatic
  prelude; type identity still includes the module, so one `std` type passes
  across module boundaries. Postfix `?` on a `std::Result<T, E>` evaluates its
  operand once, yields the `Ok` payload, or returns `Result::Err(e)` early from
  an enclosing function that returns `std::Result<_, E>` with the same `E`. It
  lowers entirely to existing enum/branch/return IR, so the backends are
  unchanged and drop elaboration already drops live owning locals exactly once
  on the error path. A generic *function*'s type arguments are still inferred
  from value arguments only (the return type never drives them; a return-only
  type parameter needs turbofish). Diagnostics E0708 (`?` outside a `Result`
  function), E0709 (error-type mismatch), E0710 (operand not a `Result`).
  Deferred: automatic prelude, `?` on `Option`, `From`-style error conversion,
  move-only payloads, trait bounds.
- **ADR 0021 — `?` error propagation on `std::Option` (M5).** Extends `?` to a
  canonical `std::Option<T>` operand: `Some(v)` yields `v`, `None` returns
  `Option::None` early from a function returning `std::Option<_>`. There is no
  error type, so the operand payload `T` and the return payload `U` are
  independent (`Option<i32>?` is valid in a function returning `Option<bool>`).
  The existing enum/branch/return lowering is generalized so the early-return
  arm carries a payload only when the early variant has one (`Result::Err(e)`
  does; `Option::None` does not); drop elaboration still drops live owning
  locals exactly once on the `None` path, and the backends are unchanged. A
  user enum named `Option`/`Result` in another module is a distinct nominal
  type and is not accepted. Diagnostics: E0711 (`?` on an `Option` outside an
  `Option`-returning function), E0710 broadened to "operand is not a canonical
  `std::Result`/`std::Option`". Deferred (separate decisions): automatic prelude
  (name resolution) and `From`-style error conversion (conversion semantics).
- **ADR 0022 — Move-only enum payloads (M5).** An enum variant may carry an
  owning (move-only) payload (`Option<str>`, `Option<[i32]>`). Construction
  moves the payload into the enum; a by-value `match` consumes the enum and
  moves the active payload to the arm binder; `?` follows the same rules; an
  unmatched owning enum drops only its **active** payload at scope end, exactly
  once on every path. Type properties became enum-aware
  (`EnumTable::{is_copyable,is_move_only,needs_drop}` recurse through the table),
  and `match`/`?` lowering reuses the existing `Move`/`Drop`/`EnumField` IR (a
  move-only subject/operand is read with `Move`, consuming its slot, so drop
  elaboration does not double-drop it; a copyable one with `Load`). The C
  backend emits a per-enum `cave_drop_*` that switches on the tag and drops the
  active variant's owning fields; the interpreter is unchanged. References are
  not valid payloads (E0407); an owning enum may not be a struct field, array
  element, or sequence element (E0506/E0507), keeping drop confined to enums and
  sequences. Deferred: owning enums inside aggregates, and move-only generic
  *function* type arguments.
- **ADR 0023 — Move-only generic function type arguments (M5).** A generic
  function's type arguments may now be move-only (owning), e.g. `str`, `[i32]`,
  `Option<str>` — not only copyable ones. No new ownership rule: after
  monomorphization (ADR 0019) each instance is an ordinary concrete function, so
  Cave's existing copy/move/drop rules apply to the substituted type directly. A
  copyable type argument is copied (the caller retains it); a move-only one is
  moved into the call (reuse is E0500) and the returned owner is consumed and
  dropped exactly once. The only change is removing the copyability gate on a
  generic function's type arguments in the checker; the per-instance body check
  already applies the ownership rules, and the IR, C backend, and interpreter are
  unchanged. No diagnostic code is added or renumbered. Deferred: owning enums
  inside aggregates, trait/where bounds, and implicit error conversion.
- **ADR 0024 — C FFI, first slice (M5).** `extern "C" fn name(...) [-> ty]`
  declares a foreign function with no Cave body. Only the fixed-width integers
  `i32`/`i64`/`u8` (and a `void` return) cross the boundary — the mapping to
  `int32_t`/`int64_t`/`uint8_t` is identity, so nothing is marshalled. The
  declared (unqualified) name is the raw C link symbol; the Cave name is
  module-qualified as usual. A call lowers to the existing `Call` IR with a new
  `CallTarget::Foreign(symbol)`; the C backend emits an `extern` prototype and a
  direct call, and `cave build`/`run` take a repeatable `--link <file|flag>`
  passed to the C toolchain (libc is linked automatically). The reference
  interpreter has no FFI and traps clearly on a foreign call rather than
  fabricating a result. Diagnostics E0712 (unsupported ABI), E0713 (unsupported
  type), a clear link-failure message for a missing symbol, and the interpreter
  trap. The first wrapper built on it is a built-in `fs` module (ordinary Cave
  over libc descriptor calls). Deferred: pointers and borrowed buffers, foreign
  ownership, `bool`/enum/struct marshalling, callbacks, varargs, symbol
  renaming, and errno.
- **ADR 0025 — C FFI, borrowed-buffer slice (M5).** An `extern "C"` parameter
  may be a borrowed byte buffer — `&bytes`/`&str` (read-only) or `&mut bytes`
  (writable) — each lowered by the C backend to a `(const uint8_t */uint8_t *,
  size_t)` pointer+length pair read straight off the buffer header (no copy).
  `&mut str`, non-`u8` buffers, and buffer *returns* are rejected (`E0713`,
  `E0412`). Safety reuses the existing borrow checker with no new machinery: a
  buffer argument is an ordinary `&`/`&mut` borrow, so `f(&buf, &mut buf)` is a
  conflict (`E0401`), the owner stays live for the call, and the reference
  cannot escape; the foreign side must respect the length and not retain the
  pointer. An empty buffer crosses as `(NULL, 0)`. The IR, verifier, drop
  elaboration, and interpreter (still traps) are unchanged. A **target
  guarantee** makes the `i64`↔`off_t`/`ssize_t` and length↔`size_t` assumption
  explicit: programs with any `extern "C"` include `<sys/types.h>` and
  statically assert those are 8 bytes, so a non-LP64 target fails to compile
  rather than miscompiling. Built on this, the `fs` module gains
  `pub extern "C" fn read(fd, &mut bytes) -> i64` and `write(fd, &bytes) -> i64`
  (`fs::read`/`fs::write`) with documented partial-transfer / EOF(0) / error(-1)
  semantics. Deferred: foreign ownership, open-by-path (NUL rules), non-`u8`
  buffers, slice views, callbacks, varargs, symbol renaming, errno.
- **ADR 0026 — C FFI: open-by-path, header-checked libc shims, extern link
  names (M5).** Cave no longer emits its own prototype for a libc symbol: the
  `fs` module routes every libc call through a C shim (`std/fs_shim.c`) that
  includes the real headers and calls libc through its actual declaration
  (crucially `open`, which is variadic), exposing fixed-width `cave_fs_*`
  symbols Cave binds to. Equal width alone did not prove a generated prototype
  matched libc's declaration; the shim makes each call compiler-checked against
  the real headers. The shim is embedded and appended to the generated C
  (single self-contained TU; no `--link`), and any `extern "C"` program emits
  `#define _POSIX_C_SOURCE 200809L` as its first line. An `extern` declaration
  may carry a link-name clause `= "symbol"` decoupling the link symbol from the
  Cave name (reusing the existing `symbol` field), used so `fs::read`/`fs::write`
  (public buffer bindings that cannot be wrapped — `&mut` is not reborrowable)
  link to the shim. `fs::open(path: &str) -> i32` does read-only open with path
  validation in ordinary Cave: reject an interior NUL (`-2`, before any
  syscall), append a trailing NUL in a fresh owned buffer, borrow it for the
  call; returns a descriptor (closed with `close_fd`) or `-1` on OS error. No
  new diagnostic codes. Deferred: foreign ownership, `open` creation
  flags/modes, non-`u8` buffers, errno/`Result`.
- **ADR 0027 — Typed filesystem errors and exclusive file creation (M5).** A
  copyable `pub enum FsError { InteriorNul, Os(i32) }` in the `fs` module, with
  `Os` carrying the libc `errno`. The shim captures `errno` immediately after a
  failed `open` and encodes it in the single `i32` return — a descriptor is
  `>= 0`, a failure is `-errno` (`< 0`) — so one call carries both with no cast
  on the Cave side (`Os(0 - r)`). `fs::try_open(path) -> Result<i32, FsError>`
  (read-only) and `fs::create_new(path) -> Result<i32, FsError>`
  (`O_WRONLY|O_CREAT|O_EXCL`, mode 0644) share the type; `create_new` fails with
  `Err(Os(EEXIST))` if the destination exists, **leaving its contents intact**.
  `Result::Ok(fd)` infers `E = FsError` from the return type (no turbofish). The
  existing `fs::open` is unchanged (collapses OS errors to `-1`, keeps `-2` for
  interior NUL). Every call returning a descriptor (`open`/`try_open`/
  `create_new`/`dup_fd`) transfers it to the caller to `close_fd`; descriptor
  ops do not. No new diagnostic codes. Deferred: foreign ownership / an owning
  file-handle type, creation flags/modes beyond this pair, symbolic `errno`.
- **ADR 0028 — Owning file handles (`fs::File`) (M5).** A built-in move-only,
  needs-drop type `File` (`Ty::File`) whose runtime representation is its `i32`
  descriptor, which it closes **exactly once** on scope exit. Being move-only +
  needs-drop, it reuses the existing machinery: move checking (`E0500` on reuse
  after move/close), drop elaboration (close on ordinary and early returns),
  owning enums (`Result<File, FsError>`, `?` moves the handle out), and the
  aggregate ban (`E0506`). Three intrinsics (`file_adopt`/`file_fd`/
  `file_release`) bridge `File`↔descriptor (`File` never crosses FFI); the C
  backend emits `cave_drop_file` (one `cave_fs_close`, no retry — the descriptor
  is released even on `EINTR`), with extern prototypes emitted before type decls
  so it can call the foreign closer. `fs` gains `open_file`/`create_file ->
  Result<File, FsError>` (owning), `fd(&f) -> i32` (borrow for raw read/write),
  and `close(f) -> i32` (consume, close, report); the raw descriptor APIs stay.
  The shim functions are now **weak**, so a test fixture overrides
  `cave_fs_close` to count closes (exactly-once check). **Boundary close-out**:
  the normal I/O path is `read_file(&f, buf)`/`write_file(&f, buf)` (direct
  bindings where `&File` crosses as a descriptor pointer — no raw `i32`
  exposed); the `file_adopt`/`file_fd`/`file_release` intrinsics are gated to the
  `fs` module (`E0200` elsewhere); `into_fd(f) -> i32` is the explicit consuming
  ownership transfer; and `fd(&f) -> i32` remains as a documented escape hatch
  (borrow only — don't `close_fd` it). The raw descriptor APIs are unchanged.
  No new diagnostic codes. Deferred: foreign *buffer* ownership / allocator
  pairing, extra open flags/modes, symbolic `errno`. **Superseded detail**:
  ADR 0029 removed the `fs::fd(&f)` escape hatch and its `file_fd` intrinsic —
  the copyable descriptor outlived the borrow (a reuse hazard), and the
  borrowing `read_file`/`write_file` plus the consuming `into_fd` cover the need.

- **ADR 0029 — Explicit integer conversions (`as`) (M5).** `expr as T` converts
  between the integer types `u8`/`i32`/`i64` (operand and target alike); nothing
  else participates. `as` binds looser than unary/postfix and tighter than
  `* / %`, and chains left-associatively. The conversion is **value-preserving
  or traps**: a value outside the destination range (including a negative value
  to `u8`) hits the `cave_trap` path (`integer conversion out of range`, exit
  134) rather than truncating or wrapping. Implicit conversions stay disabled.
  The checker rejects a non-integer operand or target with **E0714** (`BAD_CAST`;
  an integer-to-itself cast is a no-op and allowed). Lowering: `TExprKind::Cast`
  → `InstrKind::Cast { dst, src, from, to }` (a pure scalar value op, transparent
  to borrow/move/drop); the C backend emits a plain cast for widening/identity
  and a range-checked helper (`cave_cast_i64_i32`/`cave_cast_i32_u8`/
  `cave_cast_i64_u8`) for the three narrowing conversions, and the reference
  interpreter performs the identical range checks — verified to agree across the
  boundary values. Unblocks byte parsing (read-count narrowing to an index, byte
  widening in arithmetic; the manifest checkpoint now uses both). Deferred:
  `bool`↔int and other casts, and `From`/`Into` conversions.

- **ADR 0030 — Synchronous process execution (`proc::spawn_wait`) (M5).** A
  built-in **`proc`** module (injected and shim-linked like `fs`) with one
  synchronous operation `spawn_wait(path: &str, argv: &bytes) -> ProcResult`,
  scoped to what Quarry needs to invoke the compiler. It runs the executable at
  `path` with an argument vector, **inherits** stdin/stdout/stderr, and **waits**,
  built on a header-checked **`posix_spawn` + `waitpid`** shim
  (`std/proc_shim.c`). `execv`-style (no `PATH` search), **no shell** — arguments
  reach the child verbatim (spaces/metacharacters literal). `argv` is a
  caller-owned **packed byte buffer** (each argument, possibly empty, followed by
  a NUL; `argv[i]` points in place), standing in for the missing list-of-buffers
  type; it is the whole argv **including `argv[0]`** (so `argv[0]` and the
  executed `path` may differ). `proc::arg_append(&mut bytes, &bytes) -> bool`
  builds it with Cave-side validation (rejects an interior NUL, preserves an
  empty argument); the shim also validates the buffer before building `argv`.
  Outcomes are kept separate: `enum ProcResult { Exited(i32), Signaled(i32),
  SpawnError(i32), WaitError(i32) }` — a launch failure (errno) distinct from the
  child's exit code and from a terminating signal. The shim encodes its outcome
  as one non-negative `i64` (`tag*1000 + payload`), decoded in Cave with `/`/`%`
  (no bit ops, no FFI extension); `waitpid` retried on `EINTR`. The interpreter
  traps on the foreign call (native-only). No new diagnostic codes, no language
  change. Acceptance: a Cave driver builds an app with a local `--dep` (paths and
  args containing spaces, passed literally) and runs the nonzero-exiting result.
  Deferred: async spawning, output capture/pipes/redirection, environment and
  working-directory control, `PATH` search, a first-class argv type, and
  directory enumeration (`opendir`/`readdir`) for source discovery.

- **ADR 0031 — Command-line arguments (`args`) (M5).** A built-in **`args`**
  module: `count() -> i32` (argc, incl. the program name) and `get(i: i32, out:
  &mut bytes) -> bool`, which **copies** argument `i`'s bytes into a caller-owned
  buffer (false if out of range). Ownership is simple — the program owns the
  copy, nothing borrows across the FFI boundary. Arguments are **raw bytes**
  (argv need not be UTF-8); `get` is ordinary Cave over three header-checked shim
  primitives (`cave_args_count`/`len`/`byte`), copying one `i32` byte at a time
  widened with `as u8`. When a program uses `args`, the C backend emits `int
  main(int argc, char **argv)` and publishes them into file-scope globals the
  appended shim reads (non-`args` programs stay `int main(void)`); the interpreter
  traps on the foreign call (native-only). **UTF-8 policy**: a path needed as a
  `str` from an argument is validated with `is_utf8` first and reported on failure
  rather than trapping in `to_str` (which is unchanged). No new diagnostic codes,
  no language change. Quarry (`quarry/quarry.cave`) becomes a CLI —
  `quarry build --compiler <path> --manifest <path>`, replacing the `quarry.in`
  bootstrap file — with usage-on-error and the non-UTF-8-path rejection; verified
  including the actual build path under sanitizers. Deferred: environment
  variables, a borrowed (zero-copy) argument view, directory enumeration.

- **ADR 0032 — Package-scoped dependencies / transitive local deps (M5).** Adds a
  compiler interface for *scoped* dependency bindings so Quarry can resolve a
  transitive local-dependency graph while the compiler enforces the boundary.
  `cave build … --dep-edge <importer-src-dir> <alias> <dep-src-root>` (three
  separate args, so paths may hold spaces/`=`/`:`) scopes resolution to the
  importing module's **source directory**: built-in → scoped edge → global
  `--dep` → same-dir sibling; an alias that does not resolve in the importer's
  scope — an undeclared dependency — is caught as E0600/E0601 (the directory/edge
  visibility check and **E0605** were retired by ADR 0034). The global `--dep`
  stays for direct builds.
  Quarry (ordinary Cave) reads each package's manifest transitively (a dep's
  manifest sits at `<package>/quarry.manifest` beside its `<package>/src` root; a
  non-`src`/manifest-less root is a leaf), resolves relative paths against the
  declaring manifest's directory, emits one edge per graph edge, and reports —
  before the compiler runs — a missing dependency source (naming the declaring
  manifest + resolved path) and a cycle (the alias chain). The traversal is a
  recursive collector returning `Result<bytes, _>` (edges via the return, chains
  by shared ref), shaped around Cave's no-`&mut`-reborrow constraint. Cycle
  detection uses **canonical package identity** (each package's source dir,
  filesystem-resolved — ADR 0033), so a cycle that returns to the same package
  under a *different* alias is caught; the reported chain keeps the aliases.
  Verified with a committed `app → greet → format` chain built from a different
  working directory, plus a different-alias cycle (app → P via `pa` → Q → P via
  `pb`). `--dep-edge` is additive. Deferred: directory discovery, version solving,
  and registries.

- **ADR 0034 — Package-scoped module identity (M5).** A module's identity is its
  **canonical package root** (the module's directory, symlink-resolved via
  `std::fs::canonicalize` in the loader) **plus its name** — not the alias an
  importer uses, and not the canonical source *file* (two distinct roots that
  symlink to the same file stay distinct, each resolving its own bindings; a
  symlinked *directory* still resolves to one root, so a diamond's leaf unifies).
  Each distinct identity gets one
  **qualifier** (source name when free, else `name__2`, …) used for loader dedup,
  **nominal type identity**, and generated C symbols. The alias stays with the
  importer: the loader records `import_map[(importer qualifier, alias)] = target
  qualifier`, and the linker qualifies every cross-module reference through it
  (replacing ADR 0032's directory/edge `Scope`; **E0605** retired in favour of
  resolution-based enforcement via E0600/E0601 — no new diagnostic codes). So the
  **same package** reached under two aliases or through a **symlink** is one type,
  while two **distinct** packages with a same-named module stay distinct
  types/symbols; diagnostics keep the source-level alias. Non-colliding programs
  are unchanged (qualifier = source name), so all prior tests pass untouched.
  Verified end-to-end through Quarry: a **diamond** handing a public struct across
  a symlinked branch builds and prints `7` (one shared `leaf::Pt`); two
  **same-named `util` modules** with different `Thing` layouts build and print `3`
  then `110` (each used its own); and a **source file symlinked into two distinct
  roots** with different `helper` bindings prints `1` then `2` (a file-keyed
  identity would merge them and print `1` twice). Deferred: directory discovery,
  version solving, and registries.

- **ADR 0035 — Local enum round-trip data-stack eligibility (M4).** Extends ADR
  0014's sequence placement: a sequence **moved into a locally-constructed enum**,
  carried only through in-frame enum slots, **consumed by a `match`** (never
  dropped), and **moved back out into a local sequence slot** no longer loses
  data-stack eligibility. A move is a header copy, so the origin and the extracted
  binder alias one buffer and are joined into one placement component. The
  recognizer (in `crates/cave-ir/src/placement.rs`, on the existing IR — no IR or
  backend change) clears the `MakeEnum`-induced escape **only** when the carrier
  enum provably does not leave the frame: never returned, passed to a call,
  `&mut`-borrowed, nested in another aggregate, dropped (the per-enum destructor
  frees payloads as heap buffers), or reached by an ambiguous control-flow join —
  any failure keeps the pre-ADR heap behavior, so it is a pure, opt-in relaxation
  with the old behavior as fallback. The cost model is unchanged, so the recovered
  `Option`/`Result` round-trip goes to the data stack only as a reclaimed loop
  temporary, where the measured win repeats (`wrap_option` 31 ms → 21 ms,
  4,000,000 → 4 allocator calls, matching the bare control). `identity<T>` (a
  value moved by ownership into a *call*) stays on the heap — a genuine cross-frame
  move needing interprocedural analysis, deferred. Verified: placement unit tests
  (positive + returned/call/dropped/nested/ambiguous bail cases), interpreter/native
  parity under both placements, and ASan/UBSan/LeakSanitizer clean under both.

- **ADR 0036 — Mutable reborrowing for ordinary calls (M2.3 extension).** Lifts
  ADR 0007's "no reborrowing" restriction: `&mut *r` / `&*r` are now allowed in
  `let` and call-argument positions, so a helper holding `&mut T` can pass a
  shorter borrow to another Cave function and use the value again after it
  returns. The safety argument is replaced, not dropped: every `*r` access first
  loads `r`, so the borrow checker models a reborrow as a whole-slot loan on the
  reference slot `r`, and the existing read/write/overlap checks then enforce that
  `r` is unusable while the reborrow is live (E0403/E0401) and usable again once
  it ends. `&mut` through a shared `&` is rejected (E0408); escape is still
  impossible (references cannot be returned/stored, E0412). The IR verifier
  accepts a dereferenced borrow root only in the attributable form `Deref(load of
  a bare ref slot)`. No backend change (`&(*v)` is `v`), no new diagnostic codes;
  E0409's reborrow message is removed. Quarry's `push_arg(&mut bytes, &bytes)`
  helper (refactored onto `proc::arg_append`) is the acceptance case. Verified:
  reuse-after-reborrow, sequential and shared reborrows run; overlap, use-while-
  reborrowed, `&mut`-while-shared, `&mut`-through-`&`, and escape rejected;
  Quarry local-dependency builds and ASan/UBSan/LeakSanitizer clean under both
  placements.

- **ADR 0037 — Read-only byte slices (M3 extension).** Adds a first-class
  read-only byte slice: a borrowed `(ptr, len)` view over a contiguous `u8`
  range, formed by the half-open range expression `base[start:end]` (`base` is
  `bytes`/`[u8]`, possibly behind `&bytes`). The range is checked at runtime
  (`0 <= start <= end <= len`, empty allowed) and traps identically in the
  interpreter and native backend. Forming a slice takes a **shared loan** on the
  owner (a new `SliceNew` IR instruction, modeled in the borrow checker exactly
  like `&buf`), so the owner cannot be mutated (E0402) or moved while the slice
  is live. `len(s)` and `s[i]` (checked `u8` read) work on a slice. The type is
  written **`&[u8]`** (distinct from the whole-buffer reference `&bytes`), so an
  ordinary Cave function can take a slice parameter; the borrow is **call-scoped**
  (a slice can't be returned, `E0412`). A slice may be passed where an
  `extern "C"` function takes a read **`&bytes`** buffer (same `(ptr, len)` ABI,
  ADR 0025) — but **not** a foreign `&str` (a slice has no UTF-8 guarantee and may
  split a multibyte character), nor `&mut bytes`, nor an ordinary Cave `&bytes`.
  C representation `struct { const uint8_t *ptr; size_t len; }`. `fs::write_all`
  advances a slice `buf[start:total]` with no per-pass copy, and Quarry matches a
  manifest `dep` key directly from a slice. Acceptance: a native fixture accepting
  3 bytes/call delivers the complete output in order; a second fixture that
  accepts one chunk then errors confirms `write_all` reports failure and makes no
  further write. No new diagnostic codes. Verified: interpreter/native parity
  (incl. both OOB traps and a slice parameter), the ownership-rule rejections, the
  `&str` rejection, both fixtures end-to-end, Quarry builds, and ASan/UBSan clean.
  Deferred: mutable slices, `str` slicing, non-`u8` slices.

- **ADR 0038 — Owning fields in structs (M3 extension).** A struct may now own
  `[T]`/`str`/`File` fields (and nested owning structs/enums); such a struct is
  move-only and needs drop iff any field is (recursion through the move/drop
  oracle, which gains the struct field types). Construction moves each owning
  field in; a whole-struct move transfers every field at once (use-after-move is
  `E0500`); a generated per-struct destructor `cave_drop_<struct>` drops each
  needs-drop field exactly once on scope exit; replacing an initialized struct
  drops the previous value first (ADR 0011). The C representation is unchanged, so
  a move stays a representation copy. **Still restricted:** owning *array*
  elements (arrays stay value-copy, `E0506`) and *partial* field moves (a field
  is read/borrowed but moved only as part of the whole struct) — kept deferred so
  the first slice has one clear ownership rule. Quarry parses a `dep:alias=root`
  value into one owning `Dep { alias, root }` via `split_dep`, replacing a pair of
  parallel locals. No new diagnostic codes. Verified: whole-struct move, drop (no
  leak / no double free), replacement-drops-previous, use-after-move, interpreter/
  native parity, and ASan/UBSan/LeakSanitizer clean under both placements.

- **ADR 0039 — Owning sequence elements (M3 extension).** A sequence `[T]` may now
  hold **owning** elements (a move-only struct/enum). `push(s, v)` moves `v` in
  (reuse is `E0500`); dropping the sequence drops each element exactly once, then
  frees the backing; growth (heap `realloc` or data-stack relocation) is a shallow
  header copy, so every element's ownership is preserved across a reallocation.
  `&s[i]` / `&mut s[i]` (new `SeqElemRef` IR instruction) borrows an element and
  loans the whole sequence, so growing/moving it while an element reference is
  live is `E0402`/`E0401` — the reference cannot dangle. **Deferred:** removal by
  value and element replacement (`let x = s[i]` / `s[i] = v` on an owning element
  are `E0315` — "borrow it with `&s[i]`"), partial field moves, and nested
  owning-buffer elements (`[Dep]` works, `[bytes]` does not). Quarry collects
  parsed `dep` records into an owning `[Dep]` and detects duplicate aliases by
  inspecting elements by reference, replacing the packed `seen` byte buffer. C
  representation unchanged; no new diagnostic codes. Verified: push-with-growth
  preserves then frees every element (LeakSanitizer, both placements), inspection
  by reference, grow-while-borrowed `E0402`, reuse-after-push `E0500`, value-read
  `E0315`, and interpreter/native parity.

- **ADR 0040 — `pop` from an owning sequence (M3 extension).** `pop(s)` removes and
  moves out the **last** element of an owning sequence, yielding `std::Option<T>`
  (`Some(last)`, or `None` if empty). A non-empty pop shrinks `len` by one and moves
  `data[len]` out (a shallow copy = move); the sequence's destructor no longer
  touches that slot, so the popped value is the caller's to drop. `pop` needs a
  `var` sequence and is a **write** for the borrow checker (new `SeqPop` IR
  instruction), so popping while an element is borrowed is `E0402`. The result is
  `std::Option<T>`, which must be in scope (`use std::Option`); an owning result
  that is discarded is `E0509` (bind it). Removal from the end is the first removal
  rule because it leaves no hole. **Deferred:** indexed removal (`let x = s[i]`) and
  replacement (`s[i] = v`) on owning elements stay `E0315`, plus partial field moves
  and nested owning-buffer elements. No new diagnostic codes. Verified with `[Dep]`:
  grow (realloc), pop, inspect the popped record **after the sequence's scope ends**,
  remaining + popped each dropped exactly once (ASan+UBSan+LeakSanitizer, both
  placements); empty pop `None`; reverse-order repeated pops; pop-while-borrowed
  `E0402`; interpreter/native parity. `cave analyze --memory` reports the sequence
  eligible for the data stack but cost-model-placed on the heap.

- **ADR 0041 — Nested owning-buffer sequence elements (M3 extension).** A sequence
  `[T]` may now hold an **owning buffer** element — `str`, `bytes`, or a nested
  sequence `[U]` — so `[bytes]`, `[str]`, and `[[i32]]` are legal. The ownership
  rules are ADR 0039's: `push` moves the inner buffer in (reuse `E0500`); the outer
  drop drops every inner buffer (freeing each backing) then frees its own; growth
  copies each element header (a move), preserving every inner buffer; an element is
  inspected by reference (`&s[i]`), and `pop` (ADR 0040) moves one out so it
  outlives the outer sequence. A reference element is `E0407`; a `File` element and
  move-only enum element are `E0506` (deferred). The fix was isolating sequence
  elements into their own resolution context (`SeqElem`), distinct from a fixed-
  array element (which must stay copyable, ADR 0022); the IR/interpreter/checkers/
  backend already handled a `Ty::Seq` element uniformly. **Placement:** an inner
  buffer pushed into a sequence escapes its frame, so the escape analysis keeps it
  on the **heap** (no change needed). Quarry's cycle detection now uses typed
  storage: the ancestor path is a pair of `[bytes]` stacks (canonical roots and
  aliases), each recursion pushing then popping (ADR 0040), replacing two packed
  NUL buffers; the reported alias chain is unchanged. Verified: `[bytes]`
  push/grow/pop/drop leak- and double-free-clean (ASan+UBSan+Leak, both
  placements), interpreter/native parity, `[[i32]]` runs, `[File]`/`&`-element
  rejected, and the ordinary/alternate-alias/symlink cycle cases report the correct
  chain and are sanitizer-clean.

- **ADR 0063 — Required STARTTLS for the SMTP client (M8).** A second TLS mode:
  connect plaintext, upgrade in-band, refuse to proceed unless the upgrade succeeds
  and the peer verifies. The new wrinkle is that one session is plaintext for its first
  lines and TLS afterward, so `Session` now holds `{ fd, tls, timeout, carry }` (tls==0
  = plaintext) and reads/writes **dispatch** on it — plaintext over `net`, else the TLS
  record layer (the same seam as Granite's `Conn`, flipping mid-session).
  `connect_plaintext(port, timeout)` opens plaintext; `ehlo` now returns the advertised
  capabilities and the consumer **requires** `STARTTLS` via `has_cap` (else
  `NoStarttls`); `starttls(s, ca, host, timeout)` sends STARTTLS (require `220`; refusal
  → `Protocol`), **discards buffered plaintext** (RFC 3207 injection defense), then
  does the client handshake with cert+hostname verification under one absolute deadline
  (the handshake deadline is a distinct `connect_tls` code `-5` → `Timeout`), setting
  `s.tls`; the client then re-EHLOs over TLS. Upgrade policy in Cave, deadline-aware
  transport in `std`. `smtp-send` gained a leading `<mode>` arg (implicit|starttls).
  Verified against a mode-driven STARTTLS server that logs every command: upgrade +
  deliver the exact message; not-offered → NoStarttls; refused(454) → Protocol; stalled
  handshake → Timeout (bounded); bad CA → CertUntrusted; wrong host → HostMismatch; and
  in **every failure case the server receives no MAIL FROM / RCPT TO / message data**.
  Implicit delivery unchanged. 482 workspace tests. No new diagnostic codes. Deferred:
  opportunistic STARTTLS, AUTH, retries/queueing, multi-recipient, DNS/non-loopback.
- **ADR 0062 — Cave-native SMTP client, implicit TLS (M8).** An SMTP client Quarry
  delivering one message over implicit TLS (TLS from the first byte); transport in
  `std`, SMTP dialogue/parsing/framing in Cave; auth/retries/queueing/STARTTLS
  deferred. `std`: `net::connect_loopback` (re-added), `tls::client_ctx(ca_path)` (a
  client context with peer verification; empty CA = system store), `tls::connect_tls
  (ctx, fd, hostname, timeout_ms)` (handshake verifying the cert chain AND hostname
  (also SNI), under one absolute deadline; distinct codes `-3` hostname / `-2` other
  cert / `-4` handshake). Record I/O and deadlines are the server's (ADR 0061).
  `packages/smtp`: a `Session` + `connect` (mapping TLS codes to `CertUntrusted`/
  `HostMismatch`/`Connect`), `greet`/`ehlo`/`mail_from`/`rcpt_to`/`send_data`/`quit`;
  replies read line-by-line over TLS into a carry buffer and parsed for the 3-digit
  code, **multiline** replies consumed; a read past the deadline is `Timeout`; DATA
  framing in Cave (CRLF normalize, dot-stuff a `.`-leading line, `.CRLF` terminator);
  typed `SmtpError` + `err_code`. First consumer `packages/smtp/app` (`smtp-send`).
  Verified against an isolated local implicit-TLS server capturing the message: one
  delivery (EHLO multiline / MAIL / RCPT / DATA / QUIT) where the server receives the
  **exact message after framing is removed** (un-dot-stuffed, terminator stripped,
  CRLF + a `.`-leading line byte-exact); untrusted cert → `CertUntrusted`; hostname
  mismatch → `HostMismatch`; a stalled reply → `Timeout` within a bound (no hang).
  477 workspace tests. No new diagnostic codes. Deferred: STARTTLS, AUTH, retries/
  backoff/queueing, multi-recipient/pipelining, DNS/non-loopback, capability-driven
  behavior, BDAT.
- **ADR 0061 — TLS handshake and I/O under one absolute deadline (M8).** Hardens ADR
  0060 before SMTP. ADR 0060 bounded TLS with the socket's receive timeout — a
  PER-READ timeout a trickling client resets on every byte, so the handshake (and TLS
  reads) had no whole-phase deadline. Fix: TLS connections are driven **non-blocking**
  with a poll loop against one absolute deadline, in the `tls` shim.
  `accept_tls(ctx, fd, timeout_ms)` loops `SSL_accept`, polling for readiness with the
  time remaining to `now + timeout_ms` — the whole handshake must finish within the
  budget; the socket is left non-blocking. `cave_tls_recv`/`cave_tls_send` gain a
  `timeout_ms` and do the same for `SSL_read`/`SSL_write`. Granite passes its
  **remaining per-phase budget** (already recomputed before each read/write for the
  whole-header/body/response deadlines) into `c_recv`/`c_send`, so a TLS read/write
  honors the same HTTP phase deadline as plaintext (the dispatch differs only in
  plaintext setting `SO_RCVTIMEO`/`SO_SNDTIMEO` vs TLS carrying the budget into the
  poll loop). The dashboard passes the serve timeout as the handshake budget; no
  separate socket timeout for TLS. Readiness/deadline handling stays in `std`; HTTP
  policy stays in Granite. Verified on loopback: a single worker whose handshake is
  trickled (valid 4096-byte record header + a byte every 100 ms) closes it at its
  ~500 ms budget — measured, well past an immediate rejection and nowhere near the 8 s
  trickle — then serves a trusted Fetch; and over a completed TLS connection a stalled
  header read is cut off within the budget (408/close) while a slow reader of the
  1 MiB `/bulk` gets only a bounded prefix before the write deadline closes it. ADR
  0060's and the plaintext deadline tests still pass (the budget change is
  behavior-preserving for plaintext). 473 workspace tests. No new diagnostic codes.
  Deferred: public binding is now unblocked; mTLS, SNI/multi-cert, TLS for non-cached
  modes, SMTP/IMAP remain.
- **ADR 0060 — TLS for Granite (M8).** Server-side TLS over OpenSSL behind a narrow
  `std` module, serving the dashboard's `/counts` on loopback; HTTP framing,
  deadlines, and connection policy stay in Granite. The hard constraint — a plaintext
  Granite program must still build with **no TLS dependency** — rules out Granite
  importing a `tls` module (importing links the library for every consumer), and Cave
  has no interfaces/closures to abstract the transport. Solution: a built-in `tls`
  module (`std/tls.cave` + shim) wraps OpenSSL (server_ctx / accept_tls / close_tls /
  free_ctx; opaque i64 tokens; `-lssl -lcrypto` only when referenced; no HTTP).
  Granite gains `Conn { fd, tls }` (0 = plaintext); its I/O takes `&Conn` and
  dispatches the record layer: plaintext uses `net::recv`/`send`; TLS calls the C
  symbols `cave_tls_recv`/`cave_tls_send`, which Granite declares `extern "C"` but
  does NOT import — they resolve to the real `tls` shim when TLS is used, or to a
  fallback shim (`std/tls_fallback_shim.c`, no-ops) the driver appends when net is
  used but tls is not (`uses_net && !requires_tls`), so the single TU never has both
  and plaintext Granite links no TLS lib. Socket timeouts act on the shared `fd`, so
  one receive-timeout bounds a TLS read (and the handshake) as it bounds a plain read.
  Dashboard `serve` gains optional cert/key: each worker builds a TLS context after
  fork and runs the cached accept loop over TLS (bound the handshake by the socket
  timeout; `close_tls` before closing the `fd`; a stalled handshake fails and frees
  the worker). Verified on loopback: Fetch reads the exact `/counts` body with the
  test cert trusted (200 + byte-exact) and rejects the self-signed cert under the
  default store (typed Transport error); a stalled-handshake client holds one worker
  while a spare serves a healthy client; and the echo app (plaintext Granite) links
  neither libssl nor libcrypto. The full Granite/dashboard/echo/TUI suite passes after
  the `Conn` refactor. 471 workspace tests. No new diagnostic codes. Deferred:
  non-loopback binding, mTLS, SNI/multi-cert, TLS for the other serve modes, SMTP/IMAP
  over this transport.
- **ADR 0059 — Quartz: bounded parse depth and escaped-key policy (M8).**
  (Escaped-key policy superseded by ADR 0204.) Hardens
  the Quartz reader (ADR 0058) before reuse. (1) **Bounded depth**: `max_depth()` is
  a documented limit (**64**, counting the top-level object as depth 1); a `depth` is
  threaded through `skip_value`/`skip_object`/`skip_array`, and a container that would
  open `max_depth()+1` returns **`TooDeep`** (with the container's byte offset)
  BEFORE recursing — so a small input packed with nested arrays/objects can't exhaust
  the stack. A document exactly at the limit parses; one deeper fails cleanly. (2)
  **Escaped top-level keys**: Quartz extracts member names as raw bytes and does not
  decode escapes, so a literal `"sent"` and an escaped `"sent"` would be distinct
  keys — bypassing duplicate detection. A top-level key whose raw bytes contain a `\`
  escape is now rejected with **`EscapedKey`** (byte offset); the documented contract
  is that top-level member names must be literal. Nested-key and string-value escapes
  are still skipped correctly. `ParseError` gains `TooDeep` (kind 6) and `EscapedKey`
  (kind 7). Verified (viewer `parse` verb + PTY): depth exactly at the limit parses,
  one deeper → `TooDeep`, a top-level escaped key → `EscapedKey`, a literal+escaped
  spelling → `EscapedKey` (no silent coexistence); and a refresh returning a too-deep
  body fails cleanly (no stack exhaustion) with the viewer keeping its previous counts
  (FAILED). 468 workspace tests. No new diagnostic codes. Deferred: decoding escapes
  in keys/values, serialization, the general value tree.
- **ADR 0058 — Quartz, a Cave-native JSON reader (M8).** A small JSON **reader**
  Quarry, `quartz`, with the counts viewer as its first consumer — because reading
  fields by text scan, even by name, can still mistake a counter name nested inside
  another object or a string for a top-level field, miss trailing garbage, and let
  duplicate keys and overflow through. `parse(src: &bytes) -> Result<Doc,
  ParseError>` consumes the **entire** document with a recursive-descent parser: the
  top-level value must be an object; strings (with `\` escapes), numbers (full JSON
  grammar), objects, arrays, and `true`/`false`/`null` are validated, nested
  structures walked so their keys aren't confused with top-level ones; each top-level
  member is recorded (value as a nonnegative integer, or `-1` if not one); a
  **duplicate** top-level key is `Duplicate`, an over-long top-level integer is
  `Overflow`, and non-whitespace after the top-level value is `Trailing`.
  `ParseError` is a typed enum whose every variant carries the **byte offset**
  (`NotObject`/`Syntax`/`Overflow`/`Duplicate`/`Trailing`), copyable, with
  `error_kind`/`error_offset` accessors. `get_u63(doc, name) -> i64` returns a
  top-level member as a nonnegative integer or `-1`. `Doc` stores member keys/values
  as parallel sequences (the first package to hold sequences in a struct). The viewer
  now parses `/counts` with Quartz (`parse_body` → `get_u63`), keeping its last good
  counts on any parse error or missing/non-integer counter; the `parse` verb prints
  the values or the typed error's kind+offset. Verified (viewer `parse` verb + PTY):
  reordered fields map correctly, a nested-only counter name isn't top-level
  (incomplete → exit 1), duplicate→`Duplicate`(4), overflow→`Overflow`(3),
  trailing→`Trailing`(5), non-object→`NotObject`(1), missing value→`Syntax`(2); and a
  refresh returning counter names only inside a nested object leaves the table's
  previous values intact (FAILED). Written in ordinary Cave, no new `std` primitive.
  467 workspace tests. No new diagnostic codes. Deferred: serialization, a general
  value tree / string-array-nested access, floats-as-values, `\uXXXX` decoding in
  string values, schema, streaming.
- **ADR 0057 — Reusable table + keyboard navigation; parse counts by field name
  (M8).** The first reusable widget in the `tui` Quarry — a selectable, scrollable
  table — plus arrow-key decoding, with the five dashboard counters as its first
  rows. `Table { count, selected, top }` holds only navigation STATE (no row
  content, no rendering): `table_new`/`table_set_count` (clamps selection),
  `table_up`/`table_down` (clamp at ends), `table_selected`/`table_top`/
  `table_count`, `table_scroll(viewport)` (adjust `top` so the selection is visible,
  scrolling only as far as needed), and `table_render(out, t, rows, start_row,
  viewport)` (draw the visible window of a per-frame row list, selected row marked
  `> `). Because state is separate from content, a consumer preserves a selection
  across refreshes and reuses the table for any list. `read_event(timeout_ms)`
  returns a byte or `key_up`/`key_down`/`key_left`/`key_right`; arrow sequences
  (`ESC [ A/B/C/D`) are reassembled with a bounded 250 ms continuation wait, so a
  sequence **split across reads** still decodes. The viewer holds one `Table` over
  the five counters (selection survives refreshes), maps Up/Down, computes the
  viewport from the terminal height, scrolls, and renders with `table_render`; and
  `parse_body` now reads each counter **by field name** (`field_value`), so a JSON
  reorder can't swap labels and a malformed/incomplete body fails the parse (last
  good counts kept). A `parse` diagnostic verb exposes the parser. Verified on a
  pseudo-terminal: an arrow split across two writes moves the selection, Up/Down
  clamp at first/last, shrinking to 8 rows scrolls to keep the selected last row
  visible while the top rows scroll off, a refresh preserves the selection; a 200
  with a non-counts body keeps the previous counts (FAILED); and the `parse` verb
  returns fixed-order values for natural AND reversed JSON and rejects malformed
  bodies. 467 workspace tests (+3). No new diagnostic codes. Deferred: full-row
  highlight/color, more widgets, Left/Right/Home/End/PageUp-Down, multi-column
  tables, mouse.
- **ADR 0056 — TUI viewer on Fetch, with a bounded refresh and Ctrl-C (M8).** Move
  the counts viewer's `/counts` fetch from the ADR-0055 inline `net` client to the
  Fetch Quarry, and handle Ctrl-C in raw mode. `fetch_counts` now builds
  `http://127.0.0.1:<port>/counts` and calls `fetch::get` with `Options.timeout_ms`
  (default 2000, overridable via a 3rd CLI arg); on `Ok` it checks `status==200` and
  parses the body's five digit runs, on `Err` (transport/**timeout**) or non-200 it
  keeps the last good counts with a FAILED status. The app now depends on `fetch`
  (links libcurl); the `tui` library does not. The inline client and the stop-gap
  `net::connect_loopback` (added in ADR 0055, no other user) are **removed** — `net`
  is back to its server-only surface. The key loop treats byte `3` (Ctrl-C) exactly
  like `q`: in raw mode `cfmakeraw` clears `ISIG`, so Ctrl-C is a byte not a signal,
  and `running=false` lets `tui::leave` restore the terminal — no signal handler
  needed. Verified on a real pseudo-terminal (gated cc+sqlite+libcurl+python3): the
  render/resize/refresh/restore path still passes with the Fetch-based fetch (libcurl
  → Granite); a stub that answers once then accepts-and-hangs makes a refresh hit the
  per-fetch timeout under budget while the previous counts persist (FAILED) and the
  viewer still quits; and Ctrl-C quits like `q` (leaves the alternate screen, shows
  the cursor, restores the slave termios, exits 0). 464 workspace tests (+2). No new
  diagnostic codes. Deferred: a general Cave HTTP client, richer widgets + the table/
  keyboard-nav APIs, SIGWINCH resize, color.
- **ADR 0055 — `term` primitives and the TUI Quarry (M8).** A built-in `term`
  module (narrow terminal syscalls), a Cave-native `tui` library over it, and a
  first consumer: a one-screen counts viewer that reads the dashboard's `GET
  /counts` (Granite, loopback) and renders the five counters with refresh/quit/
  resize. `term` (`std/term.cave` + shim, wired like `net`, no `-l`): `raw_enable`/
  `raw_restore` (`cfmakeraw` on fd 0, prior termios saved in a static), `size`
  (`TIOCGWINSZ`, packed `rows*65536+cols`, `-1` if not a tty), `read_key(timeout_ms)`
  (`poll`+`read`: byte / `-1` timeout / `-2` EOF / `-3` error), `write_out(&bytes)`
  (whole-frame write). No escape sequences or layout in `std` — all rendering/
  interaction live in Cave. Also added `net::connect_loopback(port)` (a loopback TCP
  client) so a Cave consumer can fetch a local endpoint over `net` with no new
  dependency. `packages/tui` wraps `term` with `enter`/`leave` (raw + alternate
  screen + hide/show cursor), `rows`/`cols`, frame builders (`clear`/`move_to`/`put`/
  `repeat`/`num`/`crlf`), `render` (atomic one-write flush), `poll_key`.
  `packages/tui/app` (`counts-tui <port>`) fetches `/counts` (tiny inline HTTP/1.0
  client over `net`), renders the counters + a size footer, and loops r/q/resize;
  **a failed refresh keeps the last good counts** with a FAILED status. Verified on
  a real pseudo-terminal (Python PTY harness, gated on cc+sqlite+python3): counters
  render, a TIOCSWINSZ resize re-renders (80x24→100x30), `r` refreshes, `q` exits 0
  leaving the alternate screen and showing the cursor, the slave termios is
  restored; and a mid-session server kill shows FAILED while the last counts persist.
  462 workspace tests (+2). No new diagnostic codes. Deferred: richer widgets/input,
  SIGWINCH resize, color, a general HTTP client.
- **ADR 0054 — Granite bounded fixed-length POST bodies (M8).** Read a single,
  bounded, `Content-Length` request body in Granite, demonstrated by a loopback echo
  app so the read-only dashboard stays untouched. New `read_request_body(fd,
  timeout_ms, idle_ms, first, max_body, &mut carry, &mut method, &mut target, &mut
  body)` shares the header machinery with `read_request` (recv loop factored into
  `fill_header`, request-line scan into `parse_request_line`; `read_request`
  unchanged) and for a single valid `Content-Length` within `max_body`: parses the
  value (`single_content_length`; non-numeric/absurd → `400`), **checks the size
  limit before reading or allocating** (oversized → `413`, nothing read), reads the
  body under **one absolute deadline** (`read_body_exact`, remaining budget per
  `recv`), consumes **exactly** `Content-Length` bytes, and **preserves** any
  trailing bytes (a pipelined next request) in `carry`. Returns `206` (body read,
  keep-alive eligible) / `207` (body read, close) / `200`/`205` (bodyless) / `413` /
  `431`/`408`/`400` / `0` (idle, peer close, or a truncated body → close, no
  handler). Ambiguous framing stays `400` (ADR 0053); a lone `Transfer-Encoding`
  (chunked) is `400` here — chunked decoding is out of scope this slice (and
  `read_request` still treats it as `205` for the dashboard). First consumer:
  `packages/echo` (`echo serve <portfile> [timeout] [max_body] [max_reqs] [idle]`),
  granite-only, echoes the body verbatim. Verified on loopback: a binary body
  (NUL/CR/LF/0xFF) split across reads, a body + next request in one write, oversized
  → 413 (nothing read) + close, invalid/conflicting/chunked → 400 (smuggled second
  never served), a truncated body (EOF) → no response + close, a stalled sender →
  `408` at the body deadline (handler never runs) + close, and recovery of the next
  client. 460 workspace tests (+4). No new diagnostic codes. Deferred: chunked
  decoding, richer routing, SO_REUSEPORT, TLS, non-loopback.
- **ADR 0053 — Keep-alive framing boundary and per-worker cached statement (M8).**
  Two coupled hardening steps before request bodies. (1) **Framing boundary**: a
  new `header_count` lets `read_request` classify body framing from header *counts*,
  not presence — conflicting `Content-Length` (`cl_n>1`) or `Transfer-Encoding` with
  `Content-Length` is **ambiguous**, rejected with `400` and the connection closed
  WITHOUT serving the resource, so a smuggled pipelined request in `carry` is never
  parsed; a single unambiguous framed body is still served-then-closed (`205`).
  Case-insensitive names and comma-separated `Connection: …, close` tokens
  (already handled by `header_line_has`/`ci_contains`) get adversarial coverage.
  Scope stays bodyless GET. (2) **Per-worker cached statement**: `prepare_counts`
  compiles the `/counts` SELECT once per worker (after fork); `load_counts_stmt`
  binds, steps, reads, and **always resets** (hit, miss, or error), so the next
  request re-reads the latest commit — including another process's. `serve` mode
  `3` (reuse connection + cached statement) is the **new default** (modes 0/1/2
  remain for benchmarking; mode 1's SQL is byte-identical). Verified on loopback:
  the framing boundary (mixed-case/comma close served-then-closed; conflicting CL
  and TE+CL each one `400`, closed, smuggled second never served) and cached-
  statement correctness (reset between reads → second read on the same statement
  sees another process's commit; clean finalize/close). Benchmark (8 persistent
  clients, `/counts`): cached is a **repeatable +12–15% throughput** with lower p95
  at 1/2/4 workers (19.2k→22.0k, 37.2k→42.6k, 71.5k→79.8k), closing ~⅓ of the gap
  to the no-SQLite ceiling — landed as default. 456 workspace tests (+2). No new
  diagnostic codes. Deferred: request bodies (POST)/chunked decoding, SO_REUSEPORT,
  TLS, non-loopback.
- **ADR 0052 — Granite bounded HTTP/1.1 keep-alive (M8).** Opt-in, bounded
  keep-alive for bodyless GETs, following ADR 0051's finding that the ~14k req/s
  ceiling was the connection path, not SQLite. `read_request` now works on a
  persistent per-connection `carry` buffer that **retains bytes of a pipelined
  next request** (served without another `recv`), applies an **idle timeout** for
  the wait between requests (then the whole-header deadline once bytes arrive), and
  returns `200` (keepable bodyless HTTP/1.1 GET), `205` (serve then close: a framed
  body, HTTP/1.0, or `Connection: close`), `431`/`408`/`400`, or `0` (idle/closed).
  `respond` gained a `keep` flag (`Connection: keep-alive` vs `close`), and
  `accept_conn` sets **`TCP_NODELAY`** (new `net::set_nodelay`) — without it a
  kept-alive connection hits the ~40 ms Nagle/delayed-ACK stall (measured: ~27
  req/s). Policy lives in the dashboard: `serve`'s `max_reqs` (default 1 = the
  prior one-request-then-close) caps requests per connection and `idle_ms`
  (default 5000) caps idle between them, so one client cannot hold a worker;
  errors, 404s, `/bulk`, framed bodies, and reaching the cap all close. Verified on
  loopback: two requests on one socket (incl. both in a single write), idle expiry
  then recovery, a framed-body request answered with `Connection: close` and
  closed, and `max_reqs=1` preserving the exact prior behavior (all earlier tests
  pass). Persistent vs new connection (8 clients): **1.6–6.3× throughput and
  ~10–50× lower p95** (fixed 15k→96k, counts 15k→64k at 4 workers) — keep-alive
  blows past the connection-path ceiling; prepared-statement caching left out to
  isolate HTTP-layer reuse, so the `counts` vs `fixed` gap (64k vs 96k) is again
  the ~26 µs SQLite statement work. No new diagnostic codes. Deferred: a per-worker
  cached prepared statement, request bodies, SO_REUSEPORT, TLS, non-loopback.
- **ADR 0051 — Isolating the per-request SQLite cost; connection reuse (M8).** A
  differential "show me why" exercise following ADR 0050's ~14k plateau. Three
  `/counts` routes differing by one factor, byte-identical bodies, same loopback
  load and worker counts, selected by a server `mode`: (0) open a SQLite
  connection per request, (1) reuse one connection per worker opened after fork,
  (2) a fixed response with no SQLite. Routes 0 and 1 use the **identical**
  statement preparation (both `load_counts_conn`, now factored out), so they
  differ only by the per-request open/close. Single-client throughput decomposes
  the cost: Granite path + response ~101 µs (fixed), +~26 µs statement work
  (reuse), +~123 µs open/close (open) — **the per-request open/close is the
  dominant cost (~5× the statement work)**. At one worker under eight clients,
  reuse lifts throughput ~5,500 → ~13,100 req/s (~2.4×), meeting the fixed-
  response ceiling (~13,700): with reuse SQLite is no longer the bottleneck, and
  the fixed route does not plateau at the open route's point, so open/close was
  genuinely the cost. **Landed reuse as the default serving route** (`mode 1`);
  modes 0/2 remain for benchmarking. Verified: a reused connection sees another
  process's commit (fresh implicit read transaction each request: `sent=2` → an
  external commit to `99` → the same connection reads `99`) and closes cleanly
  (exit 0), covered by an e2e test; all prior Granite/dashboard tests pass with
  reuse default. The shared ~14k ceiling (the fixed route hits it too) is the
  connection setup/teardown/accept path — the next lever (keep-alive), which would
  need a sampling profiler (`perf` unavailable here) and Cave source-mapping to
  investigate. No new diagnostic codes. Deferred: keep-alive, a per-worker cached
  prepared statement, a profiler + source-mapping, TLS, request bodies,
  non-loopback.
- **ADR 0050 — Granite bounded concurrency (prefork workers) (M8).** A prefork
  pool of process workers sharing the listening socket. `std`'s `proc` gains
  `fork()`, `set_pdeathsig_term()` (`prctl(PR_SET_PDEATHSIG, SIGTERM)`),
  `self_pid`/`parent_pid`, `wait_any` (blocking `waitpid(-1)`), `exit_now`, and
  `sleep_ms`. Granite's `prefork(n, arm_delay)` — called once after listening —
  returns a role: a worker (`1..n`, run the accept loop on the shared inherited
  socket) or the supervisor (`0`, run `supervise(lfd)`); `n <= 1` is the ADR 0049
  single process. The kernel hands each connection to one idle worker; no shared
  state crosses the fork. Two lifecycle gaps are closed: the fork/arm race — a
  worker orphaned between `fork` and arming the death signal re-checks
  `parent_pid()` against the pre-fork server pid and exits itself — and live
  reaping, since `supervise` loops on `wait_any()` to collect a worker that dies
  mid-run (no zombie) while the rest keep serving. On shutdown workers die with
  the server (even under SIGKILL) and are reaped by the supervisor or the init
  subreaper. The dashboard's `serve` takes an optional `workers` arg (each worker
  its own per-request SQLite connection) and a test-only `fork_delay_ms`. Closeout
  of ADR 0049's write deadline confirmed: header and body writes share one
  deadline (whole response bounded by one `timeout_ms`). Verified on loopback
  through Quarry: a spare worker serves `/counts` in ≈0.8 ms during a stall;
  killing the supervisor inside a widened pre-arm window leaves no orphans; killing
  one worker is reaped with 3 still serving; a 4-worker server reaps all 4 on
  shutdown. Benchmark with a headroom multi-process generator: 2 workers ≈ double
  (~5.6k → ~11.2k req/s at 8 clients, p95 1.57 → 0.80 ms), 4 workers ~14k (~2.5×),
  then throughput plateaus ~14k and 8-client p95 grows (2.1–2.7 ms) — the
  per-request SQLite open/teardown is the next bottleneck, not worker count;
  memory ~linear (supervisor + ~2.7 MiB/worker). No new diagnostic codes.
  Deferred: worker respawn, persistent per-worker SQLite handles, SO_REUSEPORT,
  and (from ADR 0049) keep-alive, TLS, request bodies, non-loopback; a general
  thread-sharing model stays out of scope.
- **ADR 0049 — `net` TCP primitives and the Granite webserver Quarry (M8).** A
  built-in `net` module (`std/net.cave` + header-checked `std/net_shim.c`) with
  narrow loopback TCP primitives — `listen_loopback` (port 0 = ephemeral),
  `local_port`, `accept`, `recv`, `send` (with an `(off, n)` window for partial
  writes), `close`, `ignore_sigpipe`. Unlike `http`/`sqlite`, `net` links no
  external library (plain libc sockets), so using it adds no `-l` flag.
  `packages/granite` is the webserver Quarry, written entirely in Cave over
  `net`: `read_request` accumulates across `recv`s until the CRLF CRLF that ends
  the header block, bounds it at 8 KiB (`431` when exceeded or ended beyond it,
  `400` on a short/garbled request, `200` otherwise, filling method and target);
  `respond` writes a complete HTTP/1.1 response (status line, `Content-Type`,
  computed `Content-Length`, `Connection: close`, body) with a partial-write
  loop; plus public `append_str`/`append_bytes`/`append_decimal` body helpers.
  One request per connection on loopback. The dashboard's `serve` verb consumes
  Granite through Quarry to expose one read-only `GET /counts` endpoint returning
  the five stored counts as JSON (`404` if no row; `400`/`431` for a malformed/
  oversized request); it writes the OS-assigned port to a file so a client can
  find it. Verified over a real loopback TCP connection through Quarry: a
  byte-exact `200`, a request split across two writes, a missing row `404`, a
  malformed request `400`, and an oversized header `431`; plus a standalone `net`
  echo round-trip. Slice 2 adds **bounded I/O**: `net` gains `monotonic_millis`
  (CLOCK_MONOTONIC) and `set_recv_timeout`/`set_send_timeout` (SO_RCVTIMEO/
  SO_SNDTIMEO), and Granite enforces **one absolute deadline for the whole header
  read** — the deadline is fixed once and each `recv` bounded by the remaining
  budget, so a slow trickle cannot keep resetting it — returning `408` on
  timeout, with a send-timeout bound on writes; `serve` takes an optional timeout
  argument (default 5000 ms). Verified over loopback: a stalled client (half a
  header) and a trickling client (one byte/100 ms) are both cut off `408` in
  bounded time (not the ~2.1 s a reset-per-byte budget would allow), the next
  client is still served `200`, and a client that disconnects without reading
  leaves the server running. Slice 3 extends the same absolute-deadline pattern to
  **response writes**: `respond` recomputes the budget remaining before each
  `send` (a per-send socket timeout alone would let a partial-write loop against a
  slow reader run unbounded), and `net` gains `set_sndbuf` so a capped send buffer
  makes a large write block and reach the deadline. Verified: a fast client gets
  the full 1 MiB `/bulk` body, a slow reader is cut off well under the body size
  while the next `/counts` client is served, and the single-worker loopback
  baseline (`GET /counts`, connection per request) saturates near ~5,600 req/s
  with latency growing linearly with concurrency (1→0.23 ms, 8→1.40 ms,
  16→2.84 ms) — the serial baseline for concurrency to improve. No new diagnostic
  codes. Deferred: keep-alive, TLS, request bodies, concurrency, non-loopback.
- **ADR 0048 — SQLite binding and the dashboard storage connector (M8).** A
  narrow, synchronous built-in `sqlite` module (`std/sqlite.cave` + a
  header-checked `std/sqlite_shim.c` over libsqlite3) — open/close, `exec`,
  parameterized `prepare`/`bind`/`step`/`column_int`/`finalize`, and transactions
  (`BEGIN`/`COMMIT`/`ROLLBACK` via `exec`). It is the second external-library
  module after `http`: the driver links `-lsqlite3` (and appends the shim) exactly
  when `sqlite` is referenced, so an ordinary program builds with no SQLite
  present. Handles cross the FFI as opaque `int64_t` tokens wrapped Cave-side in
  `Db`/`Stmt`; no Cave struct crosses the boundary. Handles do not close on drop
  (Cave has no user destructor hook) — `close`/`finalize` are explicit. Over it,
  `packages/dashboard` (native Cave, Quarry) persists Maillog's aggregate counts:
  a `counts(log PRIMARY KEY, …)` table with `CHECK(>=0)`, atomic `store_counts`,
  multi-write `store_pair`, and `load_counts`, each closing the database on every
  path. End-to-end (Maillog → SQLite → read back) verified, with persistence
  across process runs, transaction rollback of a rejected write (single and
  batch), and cleanup leaving the database usable; `PRAGMA integrity_check` ok.
  No new diagnostic codes. Deferred: reading TEXT columns, an owning handle that
  closes on drop, concurrency, and the HTTP readback endpoint.
- **ADR 0047 — Mail-log analyzer: first production pilot (M8).** `packages/maillog`,
  a read-only, offline Postfix delivery-event counter in native Cave (over `std`'s
  `fs`/`args`, no foreign code in the package), built with Quarry. `maillog
  <logfile> [chunk_size]` reads in chunks — reassembling lines across read
  boundaries, counting a newline-less final line — and prints `sent`/`deferred`/
  `bounced`/`malformed` as **events, not messages** (a delivery can defer more than
  once). A present-but-unreadable `status=` field is `malformed` (reported
  separately); an untracked status (e.g. `expired`), a line without `status=`, and
  empty lines are ignored. Verified against an independent reference parser over a
  synthetic fixture at chunk sizes 1/2/3/7/64/1000000 (all agree), and on the 2 GB
  `test/mail.log` the totals match independent `grep -c` exactly at a constant
  ~11 MiB peak RSS. Read-only/offline: no writes, no network, no delivery or queue
  state touched. Deferred: per-message correlation, latency/relay stats, windows,
  deferral reasons, follow, multiple/compressed files, a faster scanner.

- **ADR 0046 — Cave Fetch opt-in POST redirects (M8).** `post_redirecting(url,
  headers, body, opts, max_hops)` follows per status: `301`/`302` are **returned**
  (not followed), `303` is followed with **GET** (dropping the body and its
  body-related headers), `307`/`308` are followed with **POST** replaying the exact
  original body bytes. The `303` GET drops the body-related request headers —
  `Content-Type`, `Content-Length`, `Transfer-Encoding`, `Expect` (case-insensitive)
  — and keeps all others. It reuses GET's same-origin check, hop limit, and
  whole-chain timeout budget over the shared scheme-allowlisted transport; plain
  `post` is unchanged. Following `307`/`308` resends the body (documented security
  note). A
  cross-origin/unresolvable `Location`, other 3xx, or the hop limit returns the 3xx
  with the target uncontacted. Verified at the receiving server: `303` arrives as a
  bodyless GET, `307`/`308` preserve a binary POST body byte for byte, a
  cross-origin `307` is blocked with no destination request, and `301`/`302` are
  returned without a follow-up. Policy in Cave. **Deferred**: non-GET/POST method
  redirects, configurable `301`/`302` conversion, redirect history, cookie policy.

- **ADR 0045 — Cave Fetch opt-in redirects for GET (M8).** `get_redirecting(url,
  headers, opts, max_hops)` follows up to `max_hops` **same-origin** HTTP(S)
  redirects (resolving relative `Location`) under **one** whole-chain timeout
  budget, returning the final response's `Exchange`. The shipped `get`/
  `get_with_headers` are unchanged (a 3xx is returned as-is); a cross-origin,
  missing, or unresolvable `Location`, or the hop limit, stops and returns the 3xx
  (a cross-origin target gets **no** request); exhausting the budget is `Timeout`.
  Redirect policy (hop count, same-origin, budget) is in Cave; the URL resolution
  (`url_resolve`/`url_origin`, libcurl's URL API) and a monotonic `now_ms` clock
  are narrow `std/http` primitives. Verified through the Quarry test (relative
  follow to the final response, loop at the hop limit, cross-origin blocked with no
  destination request, budget-exhaustion `Timeout`, and plain `get` not following).
  **Scheme boundary (transport-enforced)**: the shared `std/http` transport rejects
  any non-HTTP(S)/unparseable URL with `BadRequest` **before any I/O**, so every
  entry point (`get`, `post`, `get_with_headers`, `post_with_headers`,
  `get_redirecting`) shares the allowlist (all four plain/header paths verified).
  An *invalid request* (`BadRequest`, nothing sent) is distinct from a *declined
  redirect* (returns the 3xx `Ok`); a scheme change on a `Location` (incl. an
  HTTPS→HTTP downgrade) is a different origin and is declined, the target
  uncontacted (both verified). **Deferred**: POST/non-GET redirects (until
  method-change and body-replay rules are specified), redirect history, cookie-aware
  policy.

- **ADR 0044 — Cave Fetch and the built-in `http` transport (M8).** A synchronous
  HTTP/HTTPS client as Cave's first standalone package, built over a narrow libcurl
  transport that lives in `std` (per the constitution: a package is native Cave;
  foreign bindings live in `std`). Two pieces: (1) `std/http` — a built-in module
  (like `fs`/`proc`) exposing `perform`/`take_body`, with all libcurl handles and
  callbacks in `std/http_shim.c`; the body is buffered on the C side (bounded,
  8 MiB) and handed to Cave in a second call sized to the actual length, every
  allocation paired, libcurl global state cleaned via `atexit`. (2) `packages/fetch`
  — **pure Cave** over `http`: `get`/`post`, request headers (`&[bytes]` of
  `"Key: Value"` lines) and a byte body, `Response { status, body }` (a non-2xx like
  404 is a normal `Ok`; the body is owned), `Options { timeout_ms, ca, insecure }`,
  typed `FetchError { Transport, Timeout, TooLarge, BadRequest }`. **libcurl is
  linked only when a program uses `http`** — the driver adds `-lcurl` just then — so
  an ordinary program builds with no libcurl, while a Fetch consumer links it
  transitively and a missing libcurl gives the actionable "native library `curl`"
  diagnostic (ADR 0043). **Capability boundary**: a capability a package needs that
  `std` lacks is added to `std` behind a narrow interface, not implemented in
  another language inside the package; the trust that attaches to foreign code is on
  the `std` shim and the library it links. Verified end to end through Quarry
  against a local server: GET, POST with a binary body, a header echoed, a 404
  normal, a `Timeout`, the 8 MiB `TooLarge` limit, and TLS trusted (CA pinned → 200)
  vs. untrusted (default store → `Transport`); the shim is ASan+UBSan+Leak clean; an
  ordinary program builds without libcurl and an http build without libcurl names
  `curl` (both via a `cc` wrapper). The **transport invariant** (each request owns
  its own response bytes) is pinned under leak detection: a held response stays
  intact while a later request fails and another succeeds, with no stale body. The
  package ships a `README.md` (GET + binary POST, the Quarry command, the libcurl
  prerequisite). **Deferred**: async, streaming, redirects, cookies, connection
  reuse, a tunable size limit, registry. **Response headers** are a separate
  opt-in API (`get_with_headers`/`post_with_headers` → `Exchange`), so the preview
  `get`/`post`/`Response` are unchanged and no `FetchError` variant is added (the
  header limit reuses `TooLarge`): final-response headers in received order with
  repeated fields preserved (`Set-Cookie`), case-insensitive lookup, byte values,
  interim `1xx` excluded (reset-on-status-line), storage bounded separately from
  the body (64 KiB). Chunked-transfer **trailers are also excluded** (the shim
  marks the initial block done at its blank line), so `Exchange` is scoped to the
  final response's initial headers; a trailer-reading API is reserved. Verified
  through the Quarry test (mixed-case, duplicates, `1xx` exclusion, a trailer not
  changing the lookup with the body intact, the limit) and the response-ownership
  invariant rerun with headers under leak detection.

- **ADR 0043 — Quarry native-link requirements (M8 readiness).** A Quarry manifest
  may declare `link:` entries — a linker flag passed as-is (`link:-lcurl`,
  `link:-L/opt/lib`) or a link-input file (`.c`/`.o`/`.a`) resolved against the
  declaring manifest's directory (`link:adapter.c`). They are collected
  **transitively** across the dependency graph (a dependency's native requirement
  reaches any app that uses it) and de-duplicated, then passed to the compiler as
  `--link <value>`. A missing system dependency (a `-l<lib>` the linker cannot
  find) now yields an **actionable error** naming the library and telling the user
  to install it — the compiler recognizes the "cannot find -l…" failure across GNU
  ld / lld / macOS ld — instead of the generic "C compiler failed on generated
  code". This is the package-with-a-native-library workflow the HTTP client (Cave
  Fetch) will rely on. Verified: an external-style package shipping a C adapter
  (`link:adapter.c`) is consumed by a separate app from a clean workspace and a
  different working directory and runs; a missing system dependency fails
  actionably with no executable; a failed native-link rebuild preserves the last
  working executable; the Quarry build path is sanitizer-clean. **Deferred**:
  registry, network fetch, version solving, automatic system-library discovery.

- **ADR 0042 — Replacing an owning sequence element (M3 extension).** `s[i] = v`
  on a sequence of owning elements now **drops the old element and moves `v` in**
  (drop-and-replace, like ADR 0011's owning assignment). Unlike an indexed move
  out, replacement leaves every slot initialized — no hole — so it needs no new
  move rule. Evaluation order: index and RHS are evaluated once, the index is
  bounds-checked, then the old element is dropped and the new one stored, so the
  old element is dropped only once the replacement is ready; an out-of-bounds
  index **traps** before any drop. An owning RHS is moved (reuse `E0500`);
  replacing while an element is borrowed is `E0402`; compound `s[i] += v` stays
  unsupported. No new IR — the existing `SeqSet` carries it; the C backend emits a
  `cave_drop_<elem>` before the store when the element needs drop, and the
  interpreter drops the old value by overwriting the slot. No new diagnostic
  codes. Verified with `[bytes]` and `[Dep]`: repeated replacement (interpreter/
  native parity), a `[Dep]` replacement dropping the whole old struct's buffers
  exactly once (ASan+UBSan+Leak, both placements), out-of-bounds trap in both
  backends, use-after-move of the RHS `E0500`, and replace-while-borrowed `E0402`.
  **Evaluation order is pinned**: index and RHS are evaluated once, and the RHS
  (with any side effect) runs **before** the index bounds check — so `s[i] =
  rhs()` runs `rhs()` even for an invalid `i`, then traps, the same order as
  copyable indexed assignment and an out-of-bounds read (a regression with an
  observable, printing RHS confirms it is identical in both backends for copyable
  and owning elements). **Deferred**: indexed moves, partial field moves, compound
  element assignment, `[File]`.

- **Owning-assignment fix (ADR 0011 correctness, M5).** `b = c` for an owning
  value previously copied the RHS and never dropped the old `b`, so the resource
  was double-freed (and the old value leaked). Fixed: the checker **moves** a
  move-only RHS into the destination (as for a `let`/`return`), and drop
  elaboration **drops the old value exactly once before the overwriting store**
  (after the RHS is evaluated); a store into a currently-unowned slot drops
  nothing. Verified for a sequence and an owning enum — repeated replacement,
  use-after-move (E0500), re-init of a moved-out destination — through the
  interpreter and native backend, sanitizer-clean under both placements.

- **ADR 0033 — Filesystem-canonical package identity (`fs::realpath`) (M5).**
  Tightens ADR 0032: package identity for cycle detection is the dependency's
  source directory resolved through the filesystem (`fs::realpath`, a new direct
  `fs` binding over POSIX `realpath(3)`), not a textual `.`/`..` normalization —
  so two paths that reach the same directory, **including through a symlink**,
  are one identity. A cycle through a symlink is caught; an acyclic chain that
  merely reuses an alias for two *different* directories is not a false cycle.
  The declared path and alias are preserved in diagnostics; a realpath failure
  reports the declaring manifest and the path tried. The C backend now also emits
  `#define _DEFAULT_SOURCE` (with `_POSIX_C_SOURCE`) for FFI programs, since glibc
  gates `realpath` on the default feature set. No new diagnostic codes.
  Regressions: a symlink cycle and an acyclic same-alias/two-package chain.
  Deferred (ADR 0032): diamonds and two packages providing a same-named module.
