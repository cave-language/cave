# ADR 0049 — `net` TCP primitives and the Granite webserver Quarry

Status: adopted. First slice of Granite, the webserver Quarry (CLAUDE.md §10
networking, §12 Cave-native ecosystem), with the narrow platform TCP binding in
`std`. Granite is standalone; the dashboard is its first consumer, serving one
read-only HTTP endpoint over SQLite (ADR 0048).

## Context

The dashboard needs to expose its stored counts as a first server workload. A
webserver belongs in a reusable package (Granite), written in Cave, not baked
into the dashboard. Per CLAUDE.md §8/§12 the platform sockets live behind a
narrow `std` interface while HTTP framing and formatting stay in Cave. Slice 1 is
the smallest useful server: one request per connection on loopback.

## Decision

### The built-in `net` module (`std/net.cave`, `std/net_shim.c`)

Narrow TCP primitives for a loopback server, over a header-checked shim (ADR
0026): `listen_loopback(port, backlog)` (bind 127.0.0.1, port 0 = ephemeral),
`local_port(fd)` (recover an ephemeral port via `getsockname`), `accept(fd)`,
`recv(fd, &mut buf)`, `send(fd, &buf, off, n)`, `close(fd)`, and
`ignore_sigpipe()`. Descriptors are raw `i32` fds (negative is `-errno`); the
caller owns and closes each one. **Unlike `http`/`sqlite`, `net` links no
external library** — the sockets are plain libc — so using it adds no `-l` flag;
the driver only injects the module source and appends the shim.

`send` takes an explicit `(off, n)` window so a caller can resume after a partial
write without reallocating. SIGPIPE is suppressed (per-call `MSG_NOSIGNAL` and a
one-time `ignore_sigpipe`) so a client disconnect cannot kill the server.

### Granite (`packages/granite`, native Cave)

A minimal HTTP/1.1 server library over `net`; all framing/parsing/formatting is
Cave. Slice 1: one request per connection on loopback, no keep-alive/TLS/
concurrency. Building blocks a consumer composes:

- `listen(port)` / `port_of(fd)` / `accept_conn(fd)` / `close_conn(fd)`.
- `read_request(fd, &mut method, &mut target)` — reads until the CRLF CRLF that
  ends the header block, **accumulating across `recv`s** (a request may split
  anywhere). Returns `200` (filling method and target), `431` if the header
  block exceeds `max_header()` (8 KiB) or ends only beyond it, or `400` if the
  peer closes first or the request line lacks a method/target. The request body
  is not consumed (sufficient for read-only GETs).
- `respond(fd, status, reason, content_type, &body)` — writes the status line, a
  `Content-Type`, a computed `Content-Length`, `Connection: close`, the blank
  line, then the body, with a **partial-write loop**. Plus the public text
  helpers `append_str`/`append_bytes`/`append_decimal` for building bodies.

### The dashboard endpoint

`packages/dashboard` adds a `serve <db> <label> <portfile>` verb: it listens
(Granite), writes the OS-assigned port to `<portfile>` (so a client can find it),
and loops one request per connection. `GET /counts` reads the row for `<label>`
(ADR 0048 `load_counts`) and returns the five counts as JSON (`200`), or `404`
if there is no row; an unknown path is `404`, a malformed request `400`, an
oversized header `431`. JSON formatting lives in the dashboard; HTTP lives in
Granite; sockets live in `std`.

### Bounded I/O — one deadline per phase (slice 2)

A single-worker server must not be wedged by one slow client. `net` gains the
platform pieces: `monotonic_millis()` (a `CLOCK_MONOTONIC` clock) and
`set_recv_timeout`/`set_send_timeout` (SO_RCVTIMEO/SO_SNDTIMEO). Granite uses
them for **one absolute deadline for the whole header read**: `read_request`
takes a `timeout_ms`, fixes `deadline = monotonic_millis() + timeout_ms` once,
and before each `recv` sets the socket's receive timeout to the time
*remaining* to that deadline. So a slow trickle of bytes cannot keep resetting
the budget — every byte still counts against the one deadline — and the read is
cut off with `408 Request Timeout` when it passes. `respond` applies the **same absolute-
deadline pattern to the whole response write**: a socket send timeout alone only
bounds one `send`, so a partial-write loop against a slowly-reading client keeps
going as long as each `send` makes a little progress. Instead `respond` fixes one
deadline from `timeout_ms` and recomputes the time remaining before each `send`
(setting it as that send's timeout), so a slow reader cannot stretch the write
past the deadline — once it passes, the write stops with an error. To make a
large write actually block (and so reach the deadline) rather than being absorbed
by the kernel, `net` adds `set_sndbuf` (cap SO_SNDBUF, disabling autotuning).
Combined with the SIGPIPE suppression from slice 1, a disconnect mid-write
returns an error the server handles (close the connection, keep accepting) rather
than a signal. The dashboard's `serve` verb exposes the timeout as an optional
argument (default 5000 ms) and maps `408` like the other error statuses, and a
`/bulk` diagnostic route serves a 1 MiB body over a small send buffer to exercise
the write path. The server loops over successive connections, closing each one,
so one bad client affects only its own connection.

## Verification

Through Quarry (the dashboard depends on `granite` and `maillog` and uses
`sqlite`), gated on a linkable libsqlite3; driven over a real loopback TCP
connection from the test:

- **Exact response**: `GET /counts` against a seeded row returns the byte-exact
  `HTTP/1.1 200 OK` response with `Content-Type: application/json`, the correct
  `Content-Length`, and body
  `{"sent":2,"deferred":1,"bounced":1,"malformed":0,"oversized":0}`.
- **Split across reads**: the same request sent as two writes (`GET /cou` then
  the rest, with a pause) yields the identical response — the read loop
  reassembles it.
- **Missing row**: a server for a label with no row returns `404` with the
  documented body.
- **Malformed request** (`GARBAGE\r\n\r\n`) returns `400`; an **oversized
  header** (> 8 KiB) returns `431`.
- **Bounded I/O** (300 ms timeout): a client that sends half a header and stalls
  is cut off with `408` in well under the test's 3 s bound; a client that
  trickles one byte every 100 ms is still cut off ~300 ms in (not reset per
  byte — it would take ~2.1 s if the deadline reset), proving the single whole-
  header deadline; the next client is still served `200`; and a client that
  disconnects without reading its response leaves the server running (the
  following client gets `200`).
- **Whole-response write deadline**: a fast client still receives the full 1 MiB
  `/bulk` body; a slow client (small `SO_RCVBUF`, reading ~2 KiB every 40 ms over
  a capped server send buffer) is cut off at the deadline having received far
  less than the body (~65 KiB of 1 MiB), and a normal `/counts` client is served
  `200` within budget while that slow write is in flight — the single worker is
  freed when the write times out, not held for the ~20 s the slow full transfer
  would take.

### Single-worker baseline

On loopback (`GET /counts`, new connection per request, two 3 s runs), the
strictly sequential server plateaus in throughput while latency grows linearly
with offered concurrency — the signature of one serial worker:

| clients | req/s | median | p95 |
|---|---|---|---|
| 1  | ~4,150 | 0.23 ms | 0.30 ms |
| 2  | ~5,600 | 0.35 ms | 0.41 ms |
| 4  | ~5,600 | 0.70 ms | 0.77 ms |
| 8  | ~5,650 | 1.40 ms | 1.49 ms |
| 16 | ~5,620 | 2.84 ms | 2.93 ms |

Throughput saturates near **5,600 req/s** (one worker; the ceiling, not the load,
sets it), and median latency tracks `clients / throughput` (8 / 5,650 ≈ 1.42 ms)
as added clients simply queue. This is the baseline concurrency must improve:
raise the throughput ceiling and flatten the latency-vs-load curve. (Single
machine, loopback, SQLite read per request; indicative, not a cross-language
benchmark.)

A standalone `net` echo program was also exercised end to end (ephemeral port via
a port file, byte-exact round trip). The full workspace suite passes with `net`
wired into the driver; a program using `net` links no extra library.

## Consequences

Cave gains reusable TCP primitives and a webserver package written entirely in
Cave, consumed by the dashboard through Quarry — a first concrete server
workload. Granite's request/response building blocks and the one-request-per-
connection model set the shape for later slices.

## Deferred

Keep-alive and request pipelining; TLS (an Obsidian/`http`-style path); request
bodies and larger method/route handling; concurrency (a per-connection worker or
an event loop — the current server is strictly sequential); and non-loopback
binding. The partial-write, split-read, and bounded-deadline paths are handled
now so those later slices build on correct, wedge-resistant framing.
