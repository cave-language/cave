# Known limitations of the 0.1 beta

This page lists what Cave 0.1 does not do, so that a user or a coding
assistant does not have to discover it by trial. The authoritative list of
unsupported language features is the "Not yet implemented" section of
`docs/ai/language-reference.md`; this page summarises it with the platform
and tooling limits. Each language item below is a compile error, checked
against the compiler. What the beta does promise is in ADR 0169. Other ADR
numbers refer to design records in Cave's source repository; the archive
ships only ADR 0169.

## Platform

- **Linux x86-64 with glibc only.** The reference environment is Debian 13.
  The archive's binaries are built there; a binary built on a host that
  targets a newer x86-64 level may not run on an older CPU or glibc.
- **A C compiler is required** to build Cave programs: Cave compiles
  through C. gcc 14 is tested; clang is not.
- Programs that use `sqlite`, `tls`/`crypto` or `fetch` need the SQLite,
  OpenSSL and libcurl development packages.

## Language

Not in 0.1 (each is a compile error, not a silent difference):

- Integer ranges count up by one, with an exclusive (`..`) or inclusive
  (`..=`) endpoint. Sequence iteration also supports shared and exclusive
  borrows. Steps, other iterables and loop labels are unsupported. A file that uses `in`
  as a name has only range loops.
- Rotate operators. (Bitwise and shift operators exist; a shift count
  outside the type's width stops the program. Rotation and bit counts
  have been available as `std` functions since beta.2 (ADR 0228).)
- Floats other than `f64` (ADR 0195, for owner review): no `f32`, no
  `pow`, `exp`, `log` or trigonometry in `std` (it has `sqrt`, `fabs`,
  `trunc`, `floor`, `ceil`, `round`, `fmin`, `fmax`, `sort_f64`; libm's
  can be declared `extern "C"` and linked with `--link -lm`, ADR 0200).
  Quartz reads a top-level JSON number as `f64` (`lookup_f64`) and writes
  one (`append_json_f64`), ADR 0202. SQLite reads and binds `REAL` with `column_f64` and `bind_f64`
  (ADR 0201). Underflow to `0.0` and overflow to `inf` are
  silent, as IEEE arithmetic defines; `x as i32` traps when out of range.
- Closures, function values, traits or interfaces, trait bounds on type
  parameters (generic structs exist, ADR 0182, but a generic body can only
  move, copy and store its `T`).
- **A generic function, struct or enum that nothing instantiates is not
  checked at all** (ADRs 0019 and 0182). A misspelled type or an
  undefined call inside one is reported only once checked code uses it;
  until then `cave check` passes. Use it from `main` or a test to have it
  checked.
- A set, or a map with keys other than byte strings. `std::Map<V>` maps
  `bytes` keys to any value type (ADR 0184), and `std::ByteMap` to `i64`
  (ADR 0175). Their hash is not seeded, so they are not safe against keys
  chosen by an attacker. `std::map_remove` removes from a `Map`; `ByteMap`
  has no removal.
- `match` as an expression; nested patterns, range and string patterns,
  and guards. A final `_ =>` arm covers the remaining
  variants. Integers, `u8` and `bool` support literal patterns. Alternatives
  without bindings (`1 | 2 =>`, `A | B(_) =>`) are supported.
- Owning enums inside structs.
- **Struct fields are not private.** Any module that can name a public
  struct can read and assign its fields and build one with a literal
  (ADR 0093, proposed). A library's invariants on its structs (that a
  `Map`'s keys match its index, for example) are conventions, not
  enforced by the compiler.
- **Recursion has no depth check.** When it exhausts the stack (8 MB by
  default on Linux), the program is killed by `SIGSEGV` with no message:
  exit status 139 when the built program is run from a shell. `cave run`
  reports any death by a signal as 134, the same status as a runtime
  trap. Both commands name SIGSEGV (ADR 0231). The stack's guard page stops it before
  it can write elsewhere (ADR 0224). A large fixed array is a local
  value and lives on the stack. Without `--release`, the generated code
  needs about twice its size there, because it keeps a temporary copy of
  the initializer.
- Dropping a recursive structure recurses once per level: a tree or
  chain about a million levels deep overflows the program's stack when it
  is dropped (100,000 levels is fine). Keep very deep chains flat, as an
  index-linked sequence.
- Recursive enums are of little use: an enum that holds a sequence of
  itself owns data, so it cannot be a sequence element (E0506) or be
  matched through a reference. Recursive structs (`struct Node { kids:
  [Node] }`, ADR 0183) work.
- Owning elements in fixed arrays, including string-literal tables (E0506).
  Use a sequence of strings and borrow each entry with `&names[i]`.
- Type arguments on an enum variant (`Option::Some::<i64>(1)` or
  `Option::<i64>::Some(1)`): annotate the binding instead,
  `let o: Option<i64> = Option::Some(1)`.
- Conversions to `bool` and implicit numeric conversions. Use an explicit
  numeric cast, `b as i32` for a boolean, or `n != 0` for a truth test.
- A unit type `()`; an automatic prelude (`use std::Option` explicitly).
- Glob imports (`use m::*`) and re-exports (`pub use`).
- Attributes or annotations of any kind.
- Threads and async. `proc::fork` and `epoll` exist for processes and
  connections.

Restrictions that are part of the safety model rather than missing
features (see the language reference for each):

- References cannot escape a function, be stored in structs, or refer to
  other references.
- A copyable field of a sequence element can be read and assigned in place.
  To access an owning field or borrow a field, borrow the element first
  (`let r = &s[i]` or `let r = &mut s[i]`) and then use `r.f`.
- Integer overflow of `+`, `-`, `*` and unary `-` wraps (two's
  complement), and `MIN / -1` wraps to `MIN`, as `docs/spec/semantics.md`
  defines; none of them traps. There is no checked
  arithmetic mode yet.
- Out-of-bounds indexing and division by zero stop the program with
  `cave: runtime error: ...` (exit 134). None of these is undefined
  behaviour.

## Packages and tooling

- **In the beta:** `std` (built into `cave`), Quartz and Fetch.
- **Not in the beta,** included in the repository only as examples, with
  no API promise: Granite, Magma, TUI, Records, Dashboard, SMTP and IMAP.
- **Quarry** builds local projects from a `quarry.manifest`. It has no
  versions, lockfile, registry or download; see `pinning.md`.
- **No language server.** `cave fmt` formats whitespace and `cave fmt --check`
  checks formatting. `cave test` runs a
  file's `test_` functions (ADR 0179); it has no fixtures, no parallelism
  and no test discovery across files. `cave --help` lists the commands
  that exist (`check`, `build`, `run`, `test`, `fmt`, `ir`, `analyze`, `explain`,
  `capabilities`, `search`, `repair-preview`, `api-diff` and `verify`).
  `cave check --json`, `cave analyze` and `quarry analyze` are the
  machine interfaces (`docs/ai/INTERFACE.md`).
- **Diagnostics:** codes are stable and never reused; message wording and
  notes may change between betas.
- **`net` event loops:** in `epoll_mod`'s write mode a peer that has only
  shut down its sending side is not reported (a full close or reset is);
  give each connection a deadline so one that never reads again is
  dropped.

## Compatibility within the beta series

Within 0.1, a program that builds and runs keeps its meaning, except for
documented conformance fixes and safety fixes, each listed in the release
notes with an example and a rewrite (ADR 0169). The language may change in
0.2.
