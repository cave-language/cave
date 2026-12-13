# ADR 0152 — Checked `sqlite` handles

**Status:** Adopted (2026-12-08). Fixes a safety hole; changes no valid
program.

## Context

`sqlite::Db` and `sqlite::Stmt` are plain copyable structs holding an
`i64` (ADR 0048), and the shim cast that integer straight to a C pointer
(`sqlite3 *`, or a `malloc`'d statement record). The review of ADR 0151
showed that safe Cave could therefore hand SQLite a dangling or invented
pointer:

- **Use after close.** `let c = sqlite::close(db)` followed by
  `sqlite::errmsg(&db)` compiled and ran. `close` takes `Db` by value, but
  a copyable value is not consumed, so SQLite then read a freed
  connection. ASan did not see it, because libsqlite3 is not
  instrumented.
- **Forgery.** `sqlite::Db { h: 4096 }` type-checks from another module,
  because field visibility is not enforced (ADR 0093 is Proposed). `exec`
  on it crashed.

This breaks the constitution's first rule: safe Cave must not permit
use-after-free or invalid references. The hole predates ADR 0151.

## Decision

The shim keeps a registry of live handles, one table for connections and
one for statements. A token is `(generation << 32) | (slot + 1)`, never a
pointer.

- **Registration:** `open` and `prepare` record the new object in a free
  slot and return its token.
- **Release:** a `close` that succeeds and every `finalize` free the slot.
  The slot keeps its generation; the next registration in it increments
  the generation, so an old token never matches a reused slot.
- **Wrap policy:** a slot whose generation reaches `0x7fffffff` is
  retired, never reused, so generations never wrap. Tokens stay positive.
- **Lookup:** every shim entry point looks its token up first. A closed,
  forged or reused token is a deterministic runtime error. It prints
  `cave: runtime error: sqlite database handle is closed or invalid …`
  (or `statement`) and exits with status 134, as an out-of-bounds index
  does. This includes a second `close` or `finalize`.
- **Unchanged:** `close` on a connection with live statements still
  returns `SQLITE_BUSY` (5) and leaves both usable.
- **Failure:** if the registry cannot grow, `open`/`prepare` release what
  they created and fail with `SQLITE_NOMEM`.
- **Concurrency:** the registry is process-global and, like the whole
  binding, single-threaded by contract. Concurrency (M7) must revisit it.

## Alternatives

- **Make `Db`/`Stmt` move-only owning handles, as `File` is (ADR 0028).**
  This catches the error at compile time, which is better. But it needs
  compiler support: `File` is a built-in type. It would also reject valid
  programs that copy a handle and close it once, so it changes which
  programs are accepted. That is an owner decision. It is recorded as an
  open question, and this ADR does not preclude it.
- **Enforce private fields (ADR 0093).** This stops forgery, but not use
  after close. It is still Proposed.

## Consequences

- A valid program (each handle from `open`/`prepare`, closed or finalized
  once, and not used afterwards) behaves exactly as before. Only programs
  that were already undefined behaviour, or that used a handle not
  obtained from `open`/`prepare`, change, and they now stop with a
  message. (A forged zero handle got SQLITE_MISUSE before; it now traps
  too.)
- The reference no longer says `close` and `finalize` consume the handle.
  It says that using a handle after them is a runtime error.
- Tests (`crates/cave-cli/tests/sqlite_columns.rs`):
  - `closed_or_forged_handles_are_runtime_errors` covers use after
    `close`, a forged `Db`, a stale statement token after its slot is
    reused, `close` with a live statement (BUSY) followed by a double
    `close`, and 100 live statements;
  - `handle_registry_sanitizer_clean` runs under ASan and UBSan with leak
    detection.
