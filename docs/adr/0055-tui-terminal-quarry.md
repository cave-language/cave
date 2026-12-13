# ADR 0055 — `term` primitives and the TUI Quarry

Status: adopted. Scope: a built-in `term` module (narrow terminal syscalls), a
Cave-native `tui` library over it, and a first consumer — a one-screen counts
viewer that reads the dashboard's `GET /counts` (Granite, loopback) and renders the
five counters with refresh/quit/resize. Granite already provides the dashboard API,
so chunked decoding can wait.

## Context

The roadmap's flagship stack wants a terminal UI. A TUI needs platform primitives
Cave did not have — raw mode, terminal size, key input, raw stdout writes — and a
Cave library for rendering and interaction on top. Keeping the split clean (syscalls
in `std`, everything else in Cave) mirrors `net`/Granite: the dashboard already
serves a real endpoint, so the TUI gets a real consumer from day one.

## Decision

### `term` built-in (std)

A new `term` module (`std/term.cave` + `std/term_shim.c`), wired into the driver
like `net` (no external library — libc termios/ioctl/poll; no `-l` flag):

- `raw_enable()` / `raw_restore()` — enter raw mode (`cfmakeraw` on fd 0), saving the
  prior `termios` in a single static; restore it (idempotent). A program must
  restore before exit.
- `size()` — `ioctl(TIOCGWINSZ)` on fd 1, packed as `rows*65536 + cols`, or `-1` if
  not a tty.
- `read_key(timeout_ms)` — `poll` then `read` one byte: `0..255`, `-1` timeout, `-2`
  end-of-input, `-3` error (EINTR-retried).
- `write_out(&bytes)` — write a whole frame to fd 1, looping over partial writes.

The module is deliberately narrow: it holds no escape sequences and no layout. All
rendering and interaction live in Cave.

Also added `net::connect_loopback(port)` — a loopback TCP client connect — so a Cave
consumer can fetch a local HTTP endpoint over the existing `net` module without a
new dependency.

### `tui` library (Cave)

`packages/tui` wraps `term` with the reusable rendering/interaction building blocks:
`enter`/`leave` (raw mode + alternate screen + hide/show cursor), `rows`/`cols`
(unpacking `size()`, with 24×80 fallback), frame builders (`clear`, `move_to`, `put`,
`put_bytes`, `repeat`, `num`, `crlf`), `render` (flush a whole frame in one write),
and `poll_key`. A frame is assembled in a `bytes` buffer and drawn with one `render`,
so the screen updates atomically with no partial-frame flicker.

### Counts viewer (first consumer)

`packages/tui/app` (`counts-tui <port> [tick_ms]`) fetches `GET /counts` from the
dashboard over `net` (a tiny HTTP/1.0 client: connect, send, read to EOF, scan the
JSON body's five digit runs), renders the five counters plus a status line and a
footer showing the live terminal size, and loops: `r` refreshes, `q` quits, a resize
re-renders (the size is re-queried each tick and the frame redrawn on change). **A
failed refresh keeps the last successful counts on screen** with a `refresh FAILED`
status, so a transient server hiccup never blanks the numbers. `tui::leave` restores
the terminal on exit.

## Verification

Through Quarry on a real pseudo-terminal (e2e tests, gated on a C compiler,
libsqlite3, and python3; the app needs a tty, which a pipe is not, so a Python PTY
harness drives it):

- **Render, resize, restore** (`tui_counts_screen_renders_resizes_and_restores`):
  the five counters appear (1577501 / 8737 / 1131), the app enters the alternate
  screen and hides the cursor, the footer shows `size 80x24`; after a
  `TIOCSWINSZ` resize it re-renders `size 100x30`; `r` bumps the refresh counter;
  `q` exits 0 having left the alternate screen and shown the cursor; and the
  **slave's `termios` is restored** (ECHO/ICANON back on) — terminal restoration on
  exit.
- **Keep last good on failure** (`tui_keeps_last_good_counts_when_refresh_fails`):
  after the dashboard is killed mid-session, `r` shows `refresh FAILED` while the
  last good counts stay on screen, and the app still quits cleanly.
- 462 workspace tests (+2); `term`/`net` additions leave all earlier tests
  unchanged.

## Consequences

Cave has terminal primitives and a small, reusable TUI library with a working
consumer against a real backend — the first piece of the full-stack TUI. The split
holds: syscalls in `std`, rendering and interaction in Cave.

## Deferred

Richer widgets and input (escape-sequence/arrow-key decoding, scrolling, multiple
screens); `SIGWINCH`-driven resize (the current poll-and-redraw tick is enough for
one screen); color/styling; and a general Cave HTTP client (the viewer's inline
HTTP/1.0 fetch is deliberately minimal). On the server side, chunked
`Transfer-Encoding` decoding, TLS, and non-loopback binding remain where ADR 0054
left them.
