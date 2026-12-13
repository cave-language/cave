# Cave 0.1.0-beta.1 — release notes

An archive is the `0.1.0-beta.1` release only if the `v0.1.0-beta.1`
tag in Cave's source repository names the commit in its `BUILD-INFO`.
Paths below are relative to the unpacked archive.

## What this beta is for

Command-line tools, local automation and small data-driven applications
on Linux x86-64, for developers who use coding assistants. The promise,
the platform and the compatibility rules are in ADR 0169
(`docs/release/0169-beta-0-1-release-contract.md` in the archive). What
0.1 does not do is in `docs/release/known-limitations.md`.

## Install

A prebuilt archive, `cave-0.1.0-beta.1-linux-x86_64.tar.gz`, built on
Debian 13: the compiler with `std` built in, Quarry, the Quartz and Fetch
packages as source, examples and documentation. It needs a C compiler and
no Rust. See `INSTALL.md`; `check-install.sh` checks an unpacked archive.

## In the box

- `cave`: `check` (human or `--json` diagnostics), `build`, `run`,
  `analyze`, `explain`, and the other commands in `cave --help`.
  `cave --version` names the source commit.
- `quarry`: local multi-package builds from a `quarry.manifest`, and
  compiler-derived package queries (`quarry analyze --inspect`).
- `LICENSE-MIT` and `LICENSE-APACHE`: Cave is available under either licence.
- `std`: text and bytes, `f64` numbers and math, files (`fs`),
  arguments (`args`), processes (`proc`), SQLite (`sqlite`), TCP to
  loopback or a resolved host name, with deadlines, and epoll (`net`),
  and more, as the language reference documents.
- Quartz (reading and writing JSON, escaping HTML) and Fetch (an HTTP/HTTPS client over libcurl).

## Compatibility notes

The 0.1 compatibility rules (ADR 0169, adopted as decision D2) start
with this release: within 0.1, a program that builds and runs keeps its
meaning (see `docs/release/known-limitations.md`). Development builds before this
release changed in the ways below. ADR numbers refer to the design
records in Cave's source repository; the archive ships only ADR 0169.

### Changes that may need an edit

- **E0010: a number directly followed by a letter** (ADR 0198). `1e3`,
  `0x10` and `5u8` were read as a number followed by a name; they are now
  errors, and the note names the fix (`1.0e3` for an `f64`; no suffixes,
  so `let x: u8 = 5`; no hexadecimal, so `16`).

- **Quartz JSON** (ADRs 0204, 0205, 0206). `parse` checks every string
  strictly at every depth: a bad string anywhere is `Syntax` at the
  offending byte. An escaped top-level member name is decoded, so
  `{"sent":1,"\u0073ent":2}` is `Duplicate`; a name that does not decode
  strictly is still `EscapedKey`. An integer of 19 or more digits no
  longer makes `parse` fail with `ParseError::Overflow` (the variant
  stays, so existing matches compile, but is not produced): the document
  parses, `lookup_u63` gives `Other` for that number, `get_u63` gives
  `-1`, and `lookup_f64` reads it.

- **TLS and SQLite refuse names that C would cut short.**
  `tls::connect_tls` with an empty hostname, or one containing a NUL
  byte, connected with no hostname check at all; it is now `-3`, a
  mismatch, so pass the server's real name. `tls::client_ctx` and
  `tls::server_ctx` refuse a path containing a NUL (`-2`, or `-3` for a
  key), where a CA path used to fall back to the system trust store.
  `sqlite::prepare` refuses SQL containing a NUL (`InteriorNul`), as
  `exec` already did. `tls::recv_tls` into an empty buffer is `-1`, as
  documented, not `0` (close-notify).

- **The SMTP client bounds each reply.** All of a reply's lines must
  arrive within one `timeout_ms` (before, each receive had its own
  `timeout_ms`, so a server sending a byte at a time was never cut off). A
  line over 64 KiB, or a reply of more than 256 lines, is `Transport`. A
  `timeout_ms` of 0 or less now gives `Timeout` at once; on a plaintext
  session it used to mean reads with no timeout.

- **`net::epoll_mod` write mode** no longer reports a peer that has only
  shut down its sending side (it made a drain loop spin); a full close or
  reset is still reported. Give each connection a deadline.

- **E0414: a slice never outlives its buffer** (ADR 0187). A slice copied or
  assigned into a binding that outlives its buffer was accepted and could
  read freed memory; it is now rejected. Reassigning a slice `var` ends its
  old borrow.

- **`break` and `continue`** (ADR 0171) are new statements for `while`
  loops, and keywords: a binding or function named `break` or `continue`
  is now a parse error.

- **`_ =>` in `match`** (ADR 0172) is a wildcard arm. An enum variant can
  no longer be named `_`.

- **A type parameter wins over a struct or enum of the same name**
  (ADR 0170). Inside `fn first<T>` with a `struct T` in scope, `T` now
  means the parameter, and E0205 warns at the parameter. Before, `T` meant
  the struct and an explicit type argument was ignored:
  `first::<i32>(T { v: 7 })` compiled; it is now E0300. Rename the
  parameter, or write `first::<T>(...)`. `T::V` and `T { ... }` inside
  such an item are now errors; inferred calls such as `first(T { v: 8 })`,
  which were E0705, now compile.
- **Type arguments on an enum variant are an error:**
  `Option::Some::<bool>(1)` compiled and built an `Option<i32>`, ignoring
  the type argument. It is now E0100; write
  `let o: Option<bool> = Option::Some(true)`.

- **Type arguments on a builtin are an error:** `seq_new::<bool>()` and
  the like compiled with the type argument ignored; they are now E0707.
  Annotate the binding instead: `let s: [bool] = seq_new()`.
- **An array literal cannot own its elements** (safety fix): an inferred
  `[t]` with a `str` or `bytes` binding `t` copied the buffer without
  moving it, and was a use-after-free once `t` was consumed; `[t; 2]`,
  `[Option::Some(t)]` and `[O { name: t }]` with an owning struct aliased
  or leaked owned values. These are now E0506, as `[T; N]` written out
  already was. Fixed tables of string literals now also produce E0506.
  Each evaluation allocated fresh strings that the array never freed.
  This includes nested tables, enum payloads such as
  `Option::Some(["a", "b"])`, and generic calls such as `id(["a", "b"])`.
  Earlier development builds ran the identity call and leaked its strings.
  The enum payload passed `check` and then failed during C compilation.
  Use a sequence and borrow its elements.

  ```cave
  var names: [str] = seq_new()
  push(names, "low")
  push(names, "high")
  let first = &names[0]
  ```

### Additions

- **Stack-clash protection** (ADR 0224): `cave build`, `run` and `test`
  pass `-fstack-clash-protection` to the C compiler. A function with a
  large stack frame, such as one holding a big fixed array, probes it a
  page at a time, so it hits the stack's guard page instead of jumping
  past it into other memory. Debian 13's GCC leaves this off by default.
  C from `cave build --emit-c`, compiled by hand, should use it too.

- **`net::send_status`** (ADR 0220): `send` with `-errno` failures: `-11`
  for a full non-blocking buffer, `-32` or `-104` for a dead peer. `send`
  still returns `-1` for both.

- **`f64`** (ADRs 0195–0202): float literals (`1.5`, `1.0e-7`),
  `+ - * /` and their compound assignments, IEEE comparisons, checked
  `as` conversions (float to integer truncates and traps on NaN or out of
  range), shortest round-trip printing, no implicit integer/float mixing.
  `std::append_f64`, `append_f64_fixed`, `parse_f64`, `sqrt`, `fabs`,
  `trunc`, `floor`, `ceil`, `round`, `fmin`, `fmax`, `sort_f64`,
  `sort_order_by_f64`; `f64` across the C FFI; SQLite `bind_f64` and
  `column_f64`; Quartz `lookup_f64` and `append_json_f64`.

- **Sorting by key** (ADR 0192): `std::index_order`,
  `sort_order_by_i64`, `sort_order_by_bytes` (stable, so sort by the
  second key, then the first).

- **A byte slice can be sliced** (ADR 0194): `s[i:j]` on a `&[u8]` is a
  narrower view of the same buffer.

- **Bytes and files:** `std::bytes_find` (ADR 0216); `std::bytes_from_str`
  (ADR 0218, copies text into a new `bytes` without consuming it; the
  E0500 and E0300 notes suggest it); `fs::write_str`; `fs::read_all_bytes`
  (a raw byte path); `fs::write_all` and the `Map`/`ByteMap` key
  parameters take `&[u8]`, so a slice can be passed;
  `std::map_index_or_put`.

- **Files and SQLite by raw byte path** (ADRs 0208, 0211):
  `fs::create_or_truncate_bytes` and the other `_bytes` writers;
  `sqlite::open_bytes`, `open_existing_bytes`, `open_read_only_bytes`.
  `sqlite::open_existing` and `open_read_only` never create a database
  (ADR 0193); `sqlite::last_insert_rowid` (ADR 0209).

- **`net::connect_host_within`** (ADR 0212): connect to a resolved host
  name with a deadline (`-110` once it passes; DNS itself is not bounded).

- **Quartz** `lookup_str` (ADR 0203) and `kind` (ADR 0207).

- **Whole buffers for slices** (ADR 0191): `f(&buf)` where `f` takes
  `&[u8]`; std's read-only byte helpers (`bytes_eq_str`, `bytes_find_str`,
  ...) now take `&[u8]`, so slices can be passed to them. Former calls
  still check.

- **Warning E0206** for a discarded `std::Result` (ADR 0190); write
  `let _ = f()` to ignore one on purpose.

- **String literal arguments** `f("abc")` for a `&str` parameter (ADR 0189;
  were E0300).

- **Open-ended slices** `b[i:]`, `b[:j]` and `b[:]` (ADR 0188; were parse
  errors).

- **`std::map_remove`** and `map_remove_str` remove a `Map` entry; the last
  entry moves into its index.

- **`for x in xs`** visits a sequence's elements (ADR 0186); `&xs` and
  `&mut xs` visit them by reference. A file that uses `in` as a name keeps
  only range loops.

- **`print` of a `bool`** prints `true`/`false` (ADR 0185; was E0303).

- **`std::Map<V>`** and inference from the expected type (ADR 0184):
  with `use std::Map`, `var m: Map<str> = std::map_new()`.

- **Recursive structs through sequences** (ADR 0183): `struct Node {
  kids: [Node] }` was E0313.

- **Generic structs** (ADR 0182), and generic functions with `&T`/`&mut T`
  parameters (`f(&x)` was E0409).

- **Drop flags** (ADR 0181): a value moved on only some paths compiles and
  is released on the other paths at the usual point; `E0505` is no longer
  reported.

- **Implicit reborrow** (ADR 0180): `add(c)` with `c: &mut T` now means
  `add(&mut *c)`; it was E0405.

- **`cave test`** (ADR 0179) runs a file's `test_` functions.

- **`for i in a..b`** (ADR 0178). `for` and `in` are still valid names.

- **`print` prints text** (ADR 0177): `print("done")`, `print(&s)`,
  `print(b[0:4])`.

- **`swap(s, i, j)`** (ADR 0176) exchanges sequence elements in place; a
  program's own `fn swap` still takes precedence. `std::sort_i32`,
  `sort_i64` and `sort_bytes` sort in place.

- **`std::ByteMap`** (ADR 0175): a `bytes` → `i64` hash map. `std` now
  defines `ByteMap` and the `byte_map_*` functions.

- **Character literals** (ADR 0174): `'a'` is the byte 97, typed like any
  integer literal. New error code `E0008`.

- **Bitwise and shift operators** (ADR 0173): `& | ^ ~ << >>` and `&= |=
  ^= <<= >>=`. A shift count outside the type's width stops the program.

## Evidence

At the readiness assessment (`98724bd`, Debian 13 reference machine) four
journeys passed: install and run an example; a persistent application
(Records) packaged, restarted and backed up; a separate repository
consuming a pinned package with a byte-identical rebuild; and a CLI
feature change by two models (Haiku and Sonnet), each 15/15 on a held-out
grader.

At `f7e4ef9`, the development archive passed the install check in a fresh
Debian 13 slim container with the documented prerequisites. The CLI and
SQLite examples passed their success and error cases. Records passed its
loopback restart and backup test, and two independent checkouts of the
pinned Quartz consumer built byte-identical executables.

Haiku and Sonnet each passed all 14 held-out checks for the two-module
`bouncestat` tool and all 12 for adding `export` to Records. Both Records submissions passed 51 of the 52 existing
tests. The remaining test expected the old usage text.

The ADR 0169 gates are run against each candidate archive after it is
built. An archive cannot contain its own checksum, so the results, with
the archive's source commit and SHA-256, are recorded afterwards in
`docs/release/beta-0.1-readiness.md` in Cave's source repository.

## Known gaps

- No "did you mean" for a misspelled library item (E0602, E0200).
- Quarry has no versions, lockfile or registry; pin by vendoring
  (`docs/release/pinning.md`).
- See `docs/release/known-limitations.md` for the language.
