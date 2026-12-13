# ADR 0056 — TUI viewer on Fetch, with a bounded refresh and Ctrl-C

Status: adopted. Follows ADR 0055 (the `term` module and the TUI counts viewer).
Scope: move the viewer's `/counts` fetch from an inline `net` client to the Fetch
Quarry (a tested, bounded refresh timeout), and handle Ctrl-C in raw mode the same
way as `q`.

## Context

ADR 0055 got the first screen working with a small inline HTTP/1.0 client over
`net::connect_loopback`. Two gaps:

1. **No bounded refresh.** The inline client's recv timeout was ad hoc, and a server
   that accepts a connection but never responds could stall the viewer. The Fetch
   Quarry already offers a real client (libcurl) with a total `timeout_ms` and a
   typed `Timeout` error — reusing it exercises both Quarries (Fetch + Granite/TUI)
   in one app and gives refresh a tested timeout.
2. **Ctrl-C.** In raw mode `cfmakeraw` clears `ISIG`, so Ctrl-C arrives as byte
   `0x03`, not `SIGINT`. If the viewer ignored it, a habitual Ctrl-C would do nothing
   (or, without raw mode, would kill the process without restoring the terminal).

## Decision

### Viewer fetches with Fetch

`fetch_counts` now builds `http://127.0.0.1:<port>/counts` and calls `fetch::get`
with `Options.timeout_ms` set (default 2000, overridable via a third CLI arg). On
`Ok` it checks `status == 200` and parses the body's five digit runs; on `Err`
(transport, **timeout**, …) or a non-200 it returns false, and the caller keeps its
last good counts with a `refresh FAILED` status. The app now depends on `fetch` (so
it links libcurl); the TUI library itself does not.

The inline client is removed, and with it the stop-gap `net::connect_loopback` added
in ADR 0055 (it had no other user) — `net` returns to its server-only surface.

### Ctrl-C quits like `q`

The key loop treats byte `3` (Ctrl-C) exactly like `q` (`113`): it sets `running =
false`, so `tui::leave` runs after the loop and restores the terminal (leaves the
alternate screen, shows the cursor, restores the saved termios). No signal handler is
needed, because raw mode delivers Ctrl-C as a byte, not `SIGINT`.

## Verification

Through Quarry on a real pseudo-terminal (e2e tests, gated on cc + libsqlite3 +
libcurl + python3; a Python PTY harness drives the app, now launched with a 1200 ms
per-fetch timeout):

- **Render/resize/refresh/restore** (unchanged from ADR 0055) still pass with the
  Fetch-based fetch against a real dashboard (libcurl → Granite).
- **Refresh timeout** (`tui_refresh_timeout_keeps_counts_and_exits`): a stub server
  answers the first request with valid counts, then accepts every later connection
  but never responds; a refresh hits the per-fetch timeout in under the budget, the
  previous counts stay visible with a `refresh FAILED` status, and the viewer quits
  cleanly afterward.
- **Ctrl-C** (`tui_ctrl_c_restores_terminal`): sending byte `0x03` quits just like
  `q` — the viewer leaves the alternate screen, shows the cursor, restores the slave
  termios (ECHO/ICANON back on), and exits 0.
- 464 workspace tests (+2); removing `net::connect_loopback` leaves all earlier tests
  unchanged (it had no other user).

## Consequences

The viewer runs on both Quarries — Fetch for the client, Granite/`term`/`tui` for the
screen — and refresh is bounded by a real, tested timeout. Ctrl-C is as safe as `q`.
`net` is back to its server-only surface.

## Deferred

A general Cave-native HTTP client (Fetch is libcurl-backed; `net` has only server
primitives); the richer TUI widgets/input and the reusable table + keyboard
navigation that the dashboard will drive next; `SIGWINCH`-driven resize; color. On
the server side, chunked decoding, TLS, and non-loopback remain where ADR 0054 left
them.
