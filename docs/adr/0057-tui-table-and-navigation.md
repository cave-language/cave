# ADR 0057 — Reusable table + keyboard navigation; parse counts by field name

Status: adopted. Follows ADR 0055/0056 (the TUI viewer). Scope: the first reusable
widget in the `tui` Quarry — a selectable, scrollable table — plus arrow-key
decoding, with the five dashboard counters as its first rows; and a viewer
correctness fix so counts are read by field name.

## Context

The viewer rendered five fixed counter lines with no interaction. The next step
toward a real TUI is a reusable list/table a consumer can navigate: a selection,
Up/Down movement, and a viewport that scrolls to keep the selection visible when the
terminal is too short. Selection must be state the app owns, kept separate from
rendering, so it survives data refreshes and other apps can reuse the widget.

Separately, the viewer parsed the `/counts` body by reading the first five digit
runs in order. That silently depends on field order: if the server ever reorders the
JSON, the values would be assigned to the wrong labels.

## Decision

### Table widget (`tui`)

A `Table { count, selected, top }` holds only navigation STATE — no row content, no
rendering. The API:

- `table_new(count)`, `table_set_count(t, count)` (clamps the selection).
- `table_up(t)` / `table_down(t)` — move the selection, clamping at the first/last
  row.
- `table_selected`/`table_top`/`table_count` accessors.
- `table_scroll(t, viewport)` — adjust `top` so the selection is visible within
  `viewport` rows, scrolling only as far as needed and never leaving blank space
  below the last row. Called with the number of rows the terminal can show, so
  shrinking the terminal scrolls the view to keep the selection on screen.
- `table_render(out, t, rows, start_row, viewport)` — draw the visible window of
  `rows` (a list of pre-formatted lines supplied each frame), marking the selected
  row with a leading `> `.

Because the table holds only state and takes the row content as an argument, a
consumer preserves a selection across refreshes (keep the `Table`, rebuild the rows)
and reuses it for any list.

### Arrow-key decoding (`tui`)

`read_event(timeout_ms)` returns an ordinary byte, or `key_up`/`key_down`/
`key_left`/`key_right` for the arrows, or `-1`/`-2`/`-3`. Arrow keys are the escape
sequence `ESC [ A/B/C/D`; `read_event` reads the first byte with `timeout_ms` and, on
`ESC`, the continuation bytes with a bounded 250 ms wait — so a sequence **split
across reads** still assembles. A lone `ESC` is returned as byte 27.

### Viewer: table + parse by field name

The viewer holds one `Table` over the five counters for the whole session (selection
survives refreshes), maps Up/Down to `table_up`/`table_down`, computes the viewport
from the terminal height, calls `table_scroll` before rendering, and draws the rows
with `table_render`. `parse_body` now reads each counter **by field name**
(`field_value` finds `"name"`, then `:`, then a non-negative decimal), so reordering
the JSON cannot swap labels; a missing field or non-numeric value makes the parse
fail, and the viewer keeps its last good counts. A `parse` diagnostic verb exposes
the parser for testing.

## Verification

Through Quarry (e2e tests):

- **Table navigation and viewport** (`tui_table_navigation_and_viewport`, on a
  pseudo-terminal): the selection starts on `sent` with all rows shown; an arrow
  sequence **split across two writes** moves the selection; Up at the first row and
  Down at the last row clamp; **shrinking the terminal to 8 rows scrolls** so the
  selected last row stays visible while the top rows scroll off; and a refresh
  preserves the selection.
- **Malformed body keeps previous counts** (`tui_malformed_body_keeps_previous_counts`):
  a server that answers once then returns a 200 with a non-counts body makes a
  refresh parse nothing — the previous counts stay visible with a FAILED status.
- **Parse by field name** (`tui_parse_counts_by_field_name`, no terminal): the
  `parse` verb returns the five values in fixed order for natural AND reversed JSON
  (so a reorder can't swap labels), and rejects missing-field, missing-value, and
  garbage bodies with a non-zero exit.
- 467 workspace tests (+3).

## Consequences

The `tui` Quarry has its first reusable, stateful widget and a navigation-key
reader; the viewer is interactive and robust to field reordering and malformed
bodies. Selection state is owned by the app and separate from rendering, so the
table is genuinely reusable.

## Deferred

Full-row highlight/color and other widgets (the selection uses a `> ` marker only);
Left/Right and Home/End/PageUp/Down handling (the decoder already returns Left/Right
codes); multi-column tables and headers; mouse. These arrive when the dashboard
needs them. On the server side, chunked decoding, TLS, and non-loopback remain where
ADR 0054 left them.
