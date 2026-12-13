# tui

A minimal terminal-UI library written entirely in Cave over the built-in `term`
primitives ([ADR 0055](../../docs/adr/0055-tui-terminal-quarry.md)). It provides the
reusable rendering and interaction building blocks; a consumer (such as the
[counts viewer](#counts-viewer-first-consumer), its first) supplies the screen
layout and the key handling.

All rendering (ANSI escape sequences, cursor motion, layout) and interaction (the
key loop) live here, in Cave. Only the platform syscalls — raw mode, terminal size,
key input, raw stdout writes — live in `std` (`term`), a narrow header-checked
binding that links no external library (libc termios/ioctl/poll), so a `tui` program
needs no `-l` flag.

## API (`src/tui.cave`)

- `enter() -> i32` / `leave() -> i32` — enter raw mode + the alternate screen,
  hiding the cursor; and leave: show the cursor, restore the normal screen, and
  restore the saved terminal mode. Call `leave` before exit, including the quit path.
- `rows() -> i32` / `cols() -> i32` — the terminal size (fallback 24×80 if
  unavailable), re-query each tick to react to a resize.
- Frame builders (append into a `bytes` buffer): `clear`, `move_to(row, col)`,
  `put(&str)`, `put_bytes(&bytes)`, `repeat(ch, n)`, `num(i64)`, `crlf`. `put` and
  `put_bytes` copy bytes raw, so escape sequences in them reach the terminal.
- `put_text(&bytes)` / `put_text_str(&str)` — append **untrusted** text (file names,
  log lines, mail headers, network data) with every terminal control replaced by `?`:
  C0 controls (including ESC, CR, LF, TAB), DEL, and C1 controls (`C2 80..9F`). Every
  byte that is not part of well-formed UTF-8 (a stray continuation byte, a truncated
  or overlong sequence, a surrogate, `F5..FF`) also becomes `?`, so the output is
  always valid UTF-8. The nine bidirectional embedding, override and isolate
  controls (U+202A..U+202E, U+2066..U+2069) become `?` too, so text cannot reorder
  how the rest of a line is shown; the marks U+200E, U+200F and U+061C are kept.
  Well-formed sequences are copied whole, so ordinary text such
  as `ß` (`C3 9F`) or `—` (`E2 80 94`) is unchanged. Rows passed to
  `table_render` are written raw, so build rows holding untrusted text with these.
- `render(&bytes) -> i32` — write the whole frame in one call, so the screen updates
  atomically with no partial-frame flicker.
- `poll_key(timeout_ms) -> i32` — the next raw key byte (`0..255`), `-1` on timeout,
  `-2` on end-of-input, `-3` on error.
- `read_event(timeout_ms) -> i32` — the next key, decoding arrow-key escape
  sequences: a byte `0..255`, or `key_up`/`key_down`/`key_left`/`key_right`, or
  `-1`/`-2`/`-3`. An arrow sequence (`ESC [ A/B/C/D`) split across reads is
  reassembled with a bounded 250 ms continuation wait.

### Table — a selectable, scrollable list

`Table { count, selected, top }` holds only the navigation **state** — not the row
content, not any rendering — so a consumer can preserve a selection across data
refreshes and reuse the table for any list.

- `table_new(count)`, `table_set_count(t, count)` (clamps the selection).
- `table_up(t)` / `table_down(t)` — move the selection, clamping at the first/last
  row; `table_selected`/`table_top`/`table_count` read it back.
- `table_scroll(t, viewport)` — adjust `top` so the selection stays visible within
  `viewport` rows (call with how many rows the terminal can show, so shrinking the
  terminal scrolls the view).
- `table_render(out, t, rows, start_row, viewport)` — draw the visible window of
  `rows` (a list of pre-formatted lines supplied each frame), marking the selected
  row with a leading `> `.

## Sketch

```
let _e = enter()
var dirty = true
loop {
    if dirty {
        var frame: bytes = seq_new()
        clear(&mut frame)
        move_to(&mut frame, 1, 3)
        let title = "hello"
        put(&mut frame, &title)
        let _w = render(&frame)
        dirty = false
    }
    let k = poll_key(300)
    if k == 113 { break }   // 'q'
}
let _l = leave()
```

## Counts viewer (first consumer)

`app/` is `counts-tui <port> [tick_ms] [timeout_ms] [ca]`: a one-screen dashboard for
Maillog's five aggregate counts. It fetches the dashboard's read-only `GET /counts`
endpoint ([Granite](../granite/README.md), loopback) with the
[Fetch](../fetch/README.md) Quarry ([ADR 0056](../../docs/adr/0056-tui-fetch-and-interrupt.md))
— so one app exercises both Quarries and refresh gets a bounded `timeout_ms` (default
2000) — renders the five counters as a selectable [table](#table--a-selectable-scrollable-list)
with a status line and a footer showing the live terminal size, and loops:
**Up/Down** move the selection (the viewport scrolls to keep it visible when the
terminal is too short), `r` refreshes, `q` (or **Ctrl-C**) quits, a resize
re-renders. The selection is preserved across refreshes. Counts are parsed with the
[Quartz](../quartz/README.md) JSON reader **structurally**, so reordering the fields
can't swap the labels and a counter name nested inside another object, a duplicate
key, a counter of 19 or more digits, or trailing garbage can't mislead it — any
invalid body (even under HTTP 200) fails the parse or the counter check. **If a refresh fails, times out, or returns an
invalid body, the last successful counts stay on screen** with a `refresh FAILED`
status, so a slow, unreachable, or misbehaving server never blanks the numbers.
A trailing `[ca]` PEM path makes the viewer fetch over **TLS** (`https://`), verifying
the server certificate against that bundle — so it can read a dashboard served over
loopback TLS. `counts-tui show <port> <ca> [timeout_ms]` is a headless form that fetches
once and prints the five counts (the values the viewer would display), for scripting and
verification; `counts-tui parse <json>` is a diagnostic that prints the five parsed
values, or the typed parse error's kind and byte offset, exiting non-zero on an invalid
body.

```sh
# from packages/tui (needs the cave compiler and quarry)
quarry build --compiler /path/to/cave --manifest app/quarry.manifest

# point it at a running dashboard (see packages/dashboard):
./app/quarry-out "$(cat dash.port)"
# over TLS, verifying the server cert:
./app/quarry-out "$(cat dash.port)" 300 2000 cert.pem
```

For a full build-and-run walkthrough — synthetic log → Maillog → SQLite → Granite over
TLS → this viewer — see [`examples/dashboard-demo`](../../examples/dashboard-demo).

## Verification

Driven on a real pseudo-terminal (the app needs a tty, which a pipe is not), from
`crates/cave-cli/tests/e2e.rs`: the five counters render, a window resize
re-renders, `r` refreshes, `q` exits cleanly having left the alternate screen and
shown the cursor, and the terminal's saved mode is restored on exit. When the
dashboard is killed mid-session a refresh shows FAILED while the last good counts
persist; against a server that accepts but never responds a refresh hits the Fetch
timeout under budget and the counts still persist; and **Ctrl-C** quits exactly like
`q` (restores the terminal and exits 0). The table is exercised too: an arrow
sequence split across reads moves the selection, Up/Down clamp at the first and last
rows, shrinking the terminal scrolls the viewport to keep the selection visible, and
a refresh preserves the selection. Parsing is checked by the `parse` verb (reordered
JSON maps correctly; malformed bodies are rejected).

## Limits

One screen, plain text with a `> ` selection marker (no full-row highlight or color
yet). Keys: `r`/`q`/Ctrl-C and the Up/Down arrows (`read_event` also decodes
Left/Right, unused here; no Home/End/PageUp-Down or mouse). Resize is handled by
re-querying the size each tick and redrawing on change (no `SIGWINCH`). Multi-column
tables, more widgets, and multiple screens are later slices.
