# ADR 0054 — Granite bounded fixed-length POST bodies

Status: adopted. Follows ADR 0052/0053 (keep-alive and its framing boundary).
Scope: read a single, bounded, fixed-length (`Content-Length`) request body in
Granite, demonstrated by a loopback echo app. Chunked decoding is explicitly out of
scope.

## Context

Granite has read request *headers* since ADR 0049 and, since ADR 0052/0053, keeps
connections alive for bodyless GETs while closing on any framed body (it could not
locate the next request without consuming the body). To accept writes — and
eventually SMTP-style payloads — it must consume a body of a declared length, safely
and within bounds. The dashboard is read-only and must stay that way, so the body
path needs a separate first consumer.

## Decision

### Reading a body (Granite)

A new `read_request_body(fd, timeout_ms, idle_ms, first, max_body, &mut carry,
&mut method, &mut target, &mut body)` extends `read_request` for body-capable
consumers. It shares the header machinery — the recv loop is factored into
`fill_header`, the request-line scan into `parse_request_line`, both also used by
`read_request` (whose behavior is unchanged) — and then, for a single valid
`Content-Length` within `max_body`:

- **Bound before allocating.** `single_content_length` parses the one
  `Content-Length` value; a non-numeric, empty, or absurd value is `400`. The value
  is compared to `max_body` *before* any body byte is read or appended, so an
  oversized declaration (`413`) allocates nothing.
- **One deadline for the whole body.** `read_body_exact` reads until `carry` holds
  `Content-Length` bytes, bounded by one absolute `timeout_ms` deadline (remaining
  budget recomputed per `recv`), the same pattern as the header read and the
  response write.
- **Consume exactly, preserve the rest.** Exactly `Content-Length` bytes are moved
  into `body`; any bytes already in `carry` beyond that (a pipelined next request)
  are preserved in `carry` for the next `read_request_body` call — so a body and the
  following request arriving in one write are both handled.
- **Return codes.** `206` body read, keep-alive eligible (HTTP/1.1, no
  `Connection: close`); `207` body read, must close; `200`/`205` bodyless as before;
  `413` oversized; `431`/`408`/`400` as for `read_request` (`408` now also covers a
  body-read timeout); `0` idle, peer close, or a **truncated** body (fewer than
  `Content-Length` bytes then EOF) — the caller closes without invoking the handler.
- **Ambiguous framing** (conflicting/repeated `Content-Length` or
  `Transfer-Encoding` + `Content-Length`) is `400` and closed, as in ADR 0053. A
  lone `Transfer-Encoding` (chunked) is `400` here — this slice does not decode
  chunked; `read_request` still treats it as `205` (serve-then-close) for the
  bodyless dashboard, unchanged.

### First consumer: the echo app (`packages/echo`)

A tiny loopback app, the first `read_request_body` consumer, so the dashboard stays
read-only. `echo serve <portfile> [timeout_ms] [max_body] [max_reqs] [idle_ms]`
reads each request and echoes its body back verbatim (`200`,
`application/octet-stream`); a bodyless GET echoes an empty body. It maps the reader's
status to a response (`413`/`431`/`408`/`400` with a short text; a `0` truncation
closes silently) and keeps the connection alive within the `max_reqs`/`idle_ms`
bounds. It depends only on `granite` (no SQLite).

## Verification

Through Quarry on loopback (e2e tests, gated on a C compiler):

- **Binary body split across reads** (`granite_echo_post_body_split_and_pipelined`):
  a body of NUL/CR/LF/`0xFF` bytes sent as header-then-split-body is echoed verbatim
  and the connection stays alive.
- **Body + next request in one write**: a second body with a third request pipelined
  into a single write — both echoed from the retained `carry`.
- **Invalid and oversized lengths**
  (`granite_echo_rejects_invalid_and_oversized_lengths`): an oversized
  `Content-Length` (declared, no body sent) is `413` and closed with nothing read; a
  non-numeric `Content-Length` is `400`; conflicting `Content-Length` is `400` with
  the pipelined bytes never served; a chunked body is `400`.
- **Truncated body closes without the handler, then recovers**
  (`granite_echo_truncated_body_closes_without_handler_then_recovers`): declaring 10
  bytes, sending 4, then half-closing yields no response and a closed connection, and
  the next client gets a normal echo.
- **Stalled sender hits the body deadline**
  (`granite_echo_stalled_body_times_out_without_handler_then_recovers`): sending part
  of a valid body and then leaving the socket OPEN (not half-closed) is cut off at
  the whole-body deadline — the handler never runs (the partial body is not echoed),
  the server answers `408` and closes near the deadline, and the next client is
  served. The truncation test above exercises EOF; this one the stall.
- All earlier Granite/dashboard tests pass unchanged (460 workspace tests, +4) —
  `read_request`'s refactor onto `fill_header`/`parse_request_line` is
  behavior-preserving.

## Consequences

Granite can consume a bounded fixed-length request body safely: size-limited before
allocation, time-bounded, exact, and keep-alive-correct (leftover preserved). The
dashboard is untouched and remains read-only.

## Deferred

Chunked (`Transfer-Encoding`) decoding — the obvious next body slice; richer routing
and larger request handling; `SO_REUSEPORT`; TLS; non-loopback binding. The sampling
profiler + Cave source-mapping remain for when a profile-shaped question needs them
(ADR 0051).
