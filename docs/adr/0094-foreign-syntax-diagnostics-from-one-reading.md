# ADR 0094 — Foreign-syntax diagnostics from one documented reading

- Status: Accepted (owner decision, 2026-12-07: option A)
- Builds on: [ADR 0085](0085-a1-structured-check-diagnostics.md),
  [ADR 0086](0086-a1-repair-candidates.md), `docs/spec/grammar.md`
- Supersedes: the foreign-syntax parser rules added in `033f98a`, `e606139`,
  `71fb868`, `1d0c48e` and `668ad2c` (in the audited range ending `60dfcc8`), and
  the two-reading compatibility layer on branch `promotion/compat-60dfcc8`
  (`14814c3` to `85353cc`)

## Context

The audited range added diagnostics for syntax borrowed from other languages:
`let mut`, `x++`, `x := e`, `for x in xs`, `elif`, the words `and`/`or`/`not`,
macro calls `name!(…)` and method calls `recv.f(…)`. They were parser rules:
the parser recognized the foreign form, reported it, and recovered as though the
intended Cave construct had been written.

Cave's grammar (`docs/spec/grammar.md`) makes a block a sequence of statements
with Go-style termination. Two statements may share a line. So several of these
forms are also valid programs when their words are names in scope:

| Foreign form | Documented reading when the words are bound names |
|---|---|
| `let c = a or true` | `let c = a`, then `or`, then `true` |
| `if c { … } elif c { … }` | an `if`, then `elif`, then `c`, then a block |
| `for x in xs { … }` | `for`, `x`, `in`, `xs`, then a block |
| `flag!(c)` | `flag`, then `!(c)` |
| `p.x (5)` | the field read `p.x`, then `(5)` |
| `let b = not x` | `let b = not`, then `x` |

The parser rules changed the meaning of such programs, which the old compiler
accepted.

A compatibility layer then checked each program twice, with and without the
rules, and merged the two reports. Three independent reviews rejected it
(`~/handoffs/cave-2026-12-07/corrected-candidate/INDEPENDENT-REVIEWS.md`). Every
merge rule left a case where a valid statement received meaning-changing advice:
statement boundaries guessed from lines, errors in the next statement, propagation
along a line, offsets compared across two module loads, and cycles hidden by one
reading. Reading the source twice also let `cave check /dev/stdin` report an
invalid program with zero errors.

## Decision

### 1. One reading

The front end parses each source file once, under the documented grammar, from
one snapshot of its bytes. There is no second reading and no merging of reports.
`check`, `build`, `run`, `analyze` and the read-only tools (inspect, manifest,
context) all use this one parse.

### 2. Rules that stay in the parser: forms the documented grammar never accepts

A parser rule is allowed only when the documented grammar rejects the input at
that point for every program, regardless of which names are bound. It then
replaces the generic parse error with a clearer one:

- **`let mut`.** `mut` is a keyword and cannot follow `let`.
- **`name++` at the start of a statement.** Cave has no unary `+`, so the second
  `+` cannot begin an operand.
- **`name :=` at the start of a statement.** `:` cannot follow an expression
  statement.

These rules keep their current messages and recovery. `let mut` keeps its
`var` fix.

### 3. Refinement of diagnostics the documented check already produced

For the other forms the parser has no special rule. After the single check, a
refinement step may rewrite a diagnostic that the documented check produced *at
the construct*. Here "at" means the diagnostic's primary span covers the
construct's word or the token the documented parser stopped on. The step never
adds an error where the documented check found none.

| Construct | Documented diagnostic that is refined | Refined message (E0100) |
|---|---|---|
| `a and b`, `a or b` | E0200 undefined name `and`/`or` with an operand ending before it and starting after it on the same line; or a parse error whose found token is that word. Never after `.` or `::` (a field or path segment) | Cave has no `and` operator; write `&&` (likewise `or` → `\|\|`) |
| `not x` | E0200 undefined name `not` followed on the same line by an operand; or a parse error on the token right after `not` | Cave has no `not` operator; write `!` |
| `… } elif c {` | E0200 undefined name `elif` whose previous token is the `}` closing an `if` or `else if` block (not a final `else` block) | Cave has no `elif`; write `else if` (on the line after `}`: … write `else if` on the same line as the closing `}`) |
| `for x in xs {` | E0200 undefined name `for` followed by an identifier and then `in`, all on one line | Cave has no `for` loops; use a `while` loop with an explicit index |
| `name!(…)`, `name![…]` | E0200 undefined name `name` immediately followed by `!` and then `(` or `[` | Cave has no macros; `name!` is not available |
| `recv.f(…)` | A parse error at `)` in `.f()` or at the `(`; or an unknown-field (or field-of-non-struct) error on `recv.f`. In each case `(` must immediately follow `f` with no space (`p.x ()` is a field read and a group) | Cave has no method calls; call `f` as a function and pass `recv` as an argument |

A refined diagnostic replaces exactly the diagnostic it refines. The only other
diagnostics it may remove are the same construct's own cascades:

- for `for x in xs`, the E0200s for `in` and for the loop variable at the
  header's own tokens (uses of the variable later, and parse errors such as `..`
  in `0..3`, are reported unchanged);
- for a macro, a parse error at one of its argument group's own top-level
  commas that follows a complete operand (`println!("{}", x)` fails at the
  comma; a parse error nested deeper, as in `m!(print(1 + ))`, or at a comma
  after a dangling operator, as in `m![1 + , 2]`, stays) and the documented reading's type error for applying
  `!` to that group (`expected bool …` whose span is the whole group or the
  expression inside it; an error nested deeper, as in `m!(f(1))`, stays);
- nothing else.

Every other diagnostic is reported unchanged. Refinement therefore never turns a
rejected program into an apparently accepted one.

### 4. Repair candidates (ADR 0086)

A fix is offered only when the edit is certain:

- `let mut` → `var` (adjacent tokens, no comment between), as before.
- Missing closing delimiters, kept only when the edited file parses, as before.
- The refined `and`/`or`/`not`, `elif`, `for`, macro and method diagnostics
  carry **no** fix. Their messages name the Cave form.

A word that the documented check rejects is always also removable: the words
around it are then separate statements or a different condition
(`let c = true or hit()` without `or` is `let c = true`, `hit()`, which runs
`hit()`; `if not a {` without `not` is `if a {`). Whether the author meant the
operator or something else is therefore never certain from the source alone.
Earlier revisions of this ADR offered the edit when syntactic checks (names in
the file, a reparse with the word deleted under combinations of the line's
other words, literal operands) suggested certainty. Successive independent
reviews found a new counterexample each time, so the edit is withheld instead.
An edit validated by a full type check of the edited program could be
reconsidered in a later ADR.

### 5. Single source snapshot

The driver reads each file once and passes the same bytes to parsing,
diagnostics and fingerprints, including for `/dev/stdin` and other non-regular
files.

## Obligations and acceptance tests

1. **Valid programs are unchanged.** A program the documented grammar accepts
   compiles with the same meaning and output as the old compiler (`176e4e4`) and
   gets no foreign-syntax diagnostic. The eight programs of
   `documented_grammar_programs_keep_their_meaning` are the base set.
2. **No zero-error report for an invalid program.** The error count after
   refinement is at least one whenever the documented check found an error.
   Tested for piped input (`/dev/stdin`) and for each refinement.
3. **No advice on valid statements.** Every program from the independent reviews must
   get no message or fix that changes a valid statement. That covers each round's
   high findings: same-line and next-statement errors; field reads `p.x (5)`
   followed by an error; propagation along a line; `or::Yes`; generic `<or>`;
   `true or` at a line end; `elif` after a comment.
4. **Right file, right bytes.** In multi-file programs every fix names the file
   and byte range it was computed from, and cycles (E0604) are reported in the
   same check as foreign-syntax diagnostics.
5. **Clear messages where the program is invalid.** Each construct in §3, when
   invalid, gets its refined message:
   - `if a and b {` with `a` and `b` bound and no `and`;
   - `let c = a or b` with no `or`;
   - `if not false {`;
   - `elif` with no `elif` name;
   - `for i in xs {`;
   - `println!(1)`;
   - `xs.len()` and `p.f(1)` on a struct without field `f`.
6. The `let mut`, `++` and `:=` diagnostics behave as at `60dfcc8`.

## Consequences

- A program valid under the documented grammar behaves exactly as with the
  compiler before the audited range.
- Invalid programs get the documented parser's error recovery rather than the
  foreign rules' recovery. Some may show more than one diagnostic where
  `60dfcc8` showed one, for example a parse error after `if a and b` followed by
  errors the documented recovery produces. The tests from the audited range are
  updated to the new reports. They keep asserting that the first diagnostic for
  each construct is the refined message and that the fix, where offered, repairs
  the program.
- Whether juxtaposed statements should require a separator remains a separate
  grammar decision for the owner. This ADR does not change the grammar.

## Alternatives rejected

- **Two readings with merged reports** (`14814c3`–`85353cc`): rejected by three
  independent reviews; see Context.
- **Removing the foreign-syntax diagnostics entirely**: safe, but it loses clear
  messages for genuinely invalid programs that this design keeps.
- **Keeping the parser rules and accepting the meaning change**: contradicts the
  owner's ruling that valid programs keep their meaning.

## Review record

- A fourth independent review (on `eb6e1ec`) found uncertain operator edits
  (`true or hit()`, `1 or 2`), cascade filters that were too wide (`m!(f(1))`,
  a `for` line followed by an `if` block), method advice for `p.x ()` and for a
  field named `not`, an enum variant missing from the name check, and a missing
  item hiding a module cycle. The rules above include the corrections. ADR 0017
  is unchanged: a qualified reference now records its module edge even when the
  item lookup fails.
- A fifth review (on `e9c20e2`) found an edit made certain only by repairing
  another word on the line, generic enum variants missing from the name check,
  integer operands, `for` headers ended by a keyword or split across lines, and
  a local `enum a` whose `a::X` loaded an unrelated module `a` (and its cycle).
  The rules above include the corrections. A qualified path in an expression
  naming a variant of the file's own enum (with no `use` of that name) is not a
  module reference.
- A sixth review (on `a618437`) found new counterexamples to the syntactic
  certainty checks (an `elif` edit on the same line making `||` look certain,
  parenthesized literals, a false "not a `bool`" explanation, a combination
  cutoff with an unsupported reason) and a `for` header swallowing a later parse
  error. §4 now offers no edit for these words, and a `for` loop's cascades are
  only its header's own `in` and loop variable. The local-enum rule in module
  loading applies only to expression positions: a qualified type (`&a::T`)
  always names a module item.
- A seventh review (on `6db7abc`) found a qualified struct literal
  (`sqlite::Db { … }`) treated as a local enum variant, a nested parse error
  dropped inside a macro group, a `use std::Option` repair offered for a
  variant `Option` does not have, and `and *p` not recognized as an operator
  position. Struct literals now count with types as references that always load
  their module, the macro's parse cascade is only its top-level commas, the std
  import repair requires a real `Option`/`Result` variant, and `*`/`&` begin an
  operand.
- An eighth review (on `e1233a5`) found a `use std::Option` edit offered for
  the struct literal `Option::Some {}`, a macro comma cascade that hid a
  dangling-operator error, `elif` advice after a final `else` block, and `?`
  missing as the end of an operand. Each is corrected as stated above.
- A ninth review (on `a0e613b`) found a comment defeating the struct-literal
  guard of the std import repair, a `for` header split by a comment's newline,
  `let not true` read as an operator, `a [0].f()` naming `[0]` as the receiver,
  and a struct literal not counted as a complete operand. The refinement now
  reads tokens rather than text where the parser does: the guard lexes past
  comments; a word after `let`, `var`, `fn` and other declaring keywords is a
  name; a receiver includes an indexed value across spaces and a called name,
  as the parser binds them; a struct literal's `}` in an operand position ends
  an operand. "On one line" compares source lines, so a comment containing a
  newline separates them.
- A tenth review (on `f767213`) found an import edit for `OptionX::Option`,
  a field read `p.x` absorbed into the receiver of `(p).f()`, operator advice
  for a parameter named `not`, `not()` advised as `!()`, and a statement-initial
  struct literal not counted as an operand. The unknown-type repair now needs
  the whole bare name; a call joins a receiver only through a name that is not
  a field; no word is refined in a parameter list or struct/enum body, or
  before an empty `()`; a struct literal is an operand wherever the parser
  reads one, which excludes `if`/`while` conditions and `match` subjects
  outside parentheses and brackets.
- An eleventh review (on `21efb00`) found a comment hiding the `::` of a
  qualified type from the import repair, a `let`-to-`var` edit offered for a
  reference binding (which E0413 then rejects), a cast type and a block
  separated by a newline taken as receiver or operand, a generic enum body and
  `not(a, b)` refined as operators, and turbofish and literal receivers missed.
  The repair guards read the next real token; the `var` edit is withheld for
  reference bindings; a callee is a name in expression position, with optional
  turbofish arguments; a struct literal's name and brace share a statement;
  declaration lists include generic parameters; `not` before an argument list
  with a top-level comma is not refined.
- A twelfth review (on `85057aa`) found the `let mut` -> `var` edit offered
  for a reference binding, the std import edit offered at the wrong type-argument
  count, operator advice for a struct-literal field name and a type parameter,
  receivers taken from a cast type or missing a callee inside a struct literal,
  and a struct-literal receiver missed. The `var` edit is withheld whenever the
  binding draws E0413; the import edit requires `Option<T>` or `Result<T, E>`
  as written; type positions (after `as`, `->`, or an annotation's `:`), type
  parameter lists and struct-literal field names are not operator positions; a
  struct literal is a receiver.
- A thirteenth review (on `3291519`) found edits that left their construct
  invalid in ways text rules could not see: a `let`-to-`var` edit valid for
  one generic instantiation only, an import that changed a type parameter
  named `Option`, a trailing comma defeating the argument count, and
  `Option::Some(1, 2)`. Rather than predict certainty, the CLI now **checks
  it**: each machine-applicable edit is applied to the snapshot already read
  (never re-reading a file, so `/dev/stdin` works) and the program is checked
  again; the edit is kept only if its own diagnostic is gone and every
  remaining error was already reported (compared by code and message). Edits
  that span files, land outside user sources, or exceed a budget of 64
  validations per check are withheld. The same review found the loader
  reading `a::Y` as a module reference when the file's own `enum a` lacks
  `Y`; it now mirrors the linker, which resolves any expression `a::…` to the
  local enum. Type positions now extend through `&`, `&mut`, `[`, generic
  arguments and enum variant payloads; a bracketed cast type is not a
  receiver; `x?` is.
- A fourteenth review (on `8348df8`) showed the re-check could certify an
  edit without running the passes that would reject it: an unrelated error
  stops checking before the borrow check, and uninstantiated generic bodies are
  not checked. An edit is now certified only when the re-checked program has
  **no errors at all**, either with that edit alone or with all offered edits
  together (each of which must also remove its own diagnostic and add none
  alone). Edits inside, or repairing a diagnostic inside, a generic function
  or enum are withheld, and a type parameter named `Option`/`Result` blocks
  the import edit. Consequence: in a program with an error that has no
  certified edit, other edits are withheld too. The same review's refinement
  findings are fixed: type positions extend through `::` paths and variant
  payloads (`std::Option<not …>`, `V([not …])`, `as sqlite::Db (1)`), and a
  macro form `not!(…)` is refined as a macro.
- A fifteenth review (on `9ff158d`) confirmed that withholding every edit while
  an uncertified error remains is consistent with ruling 2. It found a
  generic function that becomes parseable only once repaired
  (`fn g<T>() { …` missing its `}`), whose edit was certified because the
  original program recorded no generic span for it; generic spans are now
  also taken from the edited program. Array lengths (`[1; not true]`) and the
  macro spelling `not!(…)` in a parse-error position are no longer refined as
  operators.
- A sixteenth review (on `0b36ae4`; a fresh Claude reviewer by the owner's
  decision, Codex being at its usage limit) found a parse error *at* `not`
  refined (the table allows only an E0200 at `not` or a parse error right
  after it; `x not in xs` keeps the parser's message), and `and`/`or` refined
  after a type, a return type, a parameter list or a match pattern. The left
  operand must now be a value: not in a type position, not a function's
  parameter list, and not in a match arm's pattern. It also found stray
  scratch files (`a.out`, `probe_tmp/`) committed in the candidate, now
  removed, and quadratic token lookup in refinement, now a binary search.
- A seventeenth review (on `3d41859`, fresh Claude reviewer) found that a
  re-check could reach a compiler fault (a lowering panic present on the base)
  through the *edited* program and abort the check of the original. A
  re-check then ran under `catch_unwind` (superseded in the twentieth round
  by a child process); a panic means the edit is not certified, and the
  original's diagnostics are reported. It also found `and`/`or`/`not` in later match-arm patterns refined:
  an arm now also begins after a line break or after the previous arm's
  `=> { … }` body, `not` is covered, and a pattern's own brackets
  (`Some(not i)`) are stepped out of.
- An eighteenth review (on `0f49331`, fresh Claude reviewer) found that a
  re-check can overflow the stack, which aborts the process and cannot be
  contained, and that stack use had grown so that deep valid programs
  overflowed below the base's limits. The CLI then ran the compiler on a
  thread with a 512 MiB stack (superseded in the twentieth round): 20,000-deep expression chains check and
  re-check where the base overflowed near 2,000. (Correction from the
  nineteenth review: the stack is virtual address space, committed page by
  page only under the default overcommit policy; it counts against
  `RLIMIT_AS` and strict overcommit.)
  `elif` on the line after `}` now advises writing `else if` on the `}` line.
- A nineteenth review (on `751d152`, fresh Claude reviewer) found that every
  command panicked when the 512 MiB stack could not be reserved (for example
  `ulimit -v` below about 530,000 KiB). The CLI now tries 512, 128 and 32 MiB
  stacks, then runs on the main thread; there, without headroom for a
  re-check, no edit is certified (all `fix` fields are null). Diagnostics are
  unchanged.
- A twentieth review (on `e4a3c45`, fresh Claude reviewer) found that any
  extra stack reservation trades one failure for another: just above each
  stack size's `ulimit -v` threshold the heap ran out and checking aborted
  (including tracked packages the base accepts); a re-check could still
  overflow on the 32 MiB stack; and on the main-thread fallback deep programs
  failed at about two-thirds of the base's depth. The stack thread is
  removed. The compiler runs on the main thread as the base does, and each
  re-check runs in a child `cave` process: any fault there (panic, stack
  overflow, allocation failure) only withholds the edit. The per-level stack
  growth was traced to frame sizes in unoptimized builds (`lower_expr`
  roughly 5.7 KB to 8.8 KB per level from the evaluation-order lowering,
  `check_stmt`, `parse_stmt` from the `x++`/`x :=` recovery); their larger
  arms now run out of line (`#[inline(never)]`), and every measured nesting
  kind on an 8 MiB stack reaches at least the base's depth (for example
  negation chains 2,639 against 2,309, nested `while` 2,250 against 1,841).
- A twenty-first review (on `aae0308`, fresh Claude reviewer) found that the
  parent's helper thread feeding the re-check child panicked when the process
  limit left room for the child but not the thread. The thread is removed:
  the child reads all of its input before writing, so the parent writes,
  closes the input and then reads the output; a failed write kills and reaps
  the child and withholds the edit.
