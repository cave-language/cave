# ADR 0153 — Checked `tls` handles

**Status:** Adopted (2026-12-08). Fixes a safety hole; changes no valid
program.

## Context

ADR 0152 found that the `sqlite` shim turned a copyable Cave integer
straight into a C pointer. An audit of the other shims found the same
pattern in `std/tls_shim.c` (ADR 0060). It is worse there: the `tls` API
hands contexts and connections to Cave as bare `i64` values, with no
wrapper struct at all. So `tls::close_tls(4096)` compiled, and it passed
4096 to `SSL_shutdown` and `SSL_free` as an `SSL *`. glibc aborted on the
bad free, with exit 134. A `close_tls` followed by `cave_tls_recv`, or a
second `close_tls`, reached OpenSSL with freed memory.

None of the other `std` shims cast a handle to a pointer. `fs`, `net` and
`proc` use file descriptors, and the kernel checks those.

## Decision

The decision is the same as ADR 0152.

- **Registry:** the TLS shim keeps two registries, one for `SSL_CTX` and
  one for `SSL`. A token is `(generation << 32) | (slot + 1)`, and
  generations retire instead of wrapping.
- **Lookup:** every entry point that takes a token looks it up first:
  - `accept_tls`, `connect_tls`, `close_tls` and `free_ctx`;
  - the record-layer `cave_tls_recv` and `cave_tls_send`.

  A closed, forged or reused token prints `cave: runtime error: tls
  connection handle is closed or invalid …` (or `context`) and exits
  with status 134.
- **Release:** `close_tls` and `free_ctx` free the slot.
- **Contexts and connections:** OpenSSL reference-counts a context, so
  freeing it while connections from it are live stays valid. The imap
  client relies on this.
- **Failure:** if the registry cannot grow, the new object is freed and
  the call returns `-1`, the existing allocation-failure code.
- **Names:** the registry's functions use the `cave_tls_` prefix. The
  `sqlite` and `tls` shims can be appended to the same translation unit,
  and the prefix keeps their names apart.
- **Fallback stubs:** the stubs used without TLS (`tls_fallback_shim.c`)
  never dereference a token, so they are unchanged.

## Alternatives

Opaque `tls::Ctx` and `tls::Conn` types, ideally move-only, would catch
misuse at compile time. That changes the public API of `tls` and of every
package that uses it: granite, smtp, imap and the dashboard. It is
recorded as an open owner question in `docs/STATUS.md` (with ADR 0152).

## Consequences

- Valid programs are unchanged.
- Only programs that passed a closed or invented token, which was
  already undefined behaviour, now stop with a message.
- Tests: `tls_handles_are_checked` (`crates/cave-cli/tests/e2e.rs`)
  covers a forged connection token, a forged context token, and a
  second `free_ctx` on a real context.
