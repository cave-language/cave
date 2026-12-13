# ADR 0156 — Granite `set_close` and `response_keep`

**Status:** Adopted (2026-12-08).

## Context

The notes-service evaluation (2026-12-08) found that Granite's typed layer
had no way for a handler to end a kept-alive connection. `send_response`
writes `Connection: keep-alive` whenever the parser allowed it. A server
that wants to stop after the current answer (at a per-connection request
limit, on shutdown, or after an error) could only close the socket after
promising keep-alive. A client that had already pipelined or sent another
request then saw a reset.

The records app did exactly that: after `max_reqs()` (100) requests on one
connection it answered `Connection: keep-alive` and then closed.

## Decision

```cave
pub fn set_close(resp: &mut Response)
pub fn response_keep(req: &Request, resp: &Response) -> bool
```

- **`Response` gets a `close: bool` field, private only by convention.**
  `new_response` starts it as `false` and `set_close` sets it. Cave does not
  enforce field privacy yet (ADR 0093 is still proposed), so outside code can
  still read or write `close`. That has no safety impact: `close` can only take
  keep-alive away. But code outside Granite that built a `Response { .. }`
  literal no longer compiles until it adds `close` (E0320). No such code exists
  in this repository; use `new_response`.
- **`send_response` writes `Connection: keep-alive` only when the parser
  allowed it and `close` is false.** Otherwise it writes `Connection: close`.
  `set_close` can only take keep-alive away; the disposition is still derived
  from parser facts, never granted by the caller (the typed layer's existing
  guarantee).
- **`response_keep(req, resp)` is `request_keep(req) && !resp.close`.** It is
  the loop's test for reading another request, together with
  `send_response`'s result.
- **`send_failure_response` is unchanged:** it always closes.
- **`close` belongs to the `Response`, not to the connection.** If
  `send_response` rejects a response (it returns below -1 and writes nothing),
  a fallback the caller builds is a new `Response`, so call `set_close` on it
  too. Otherwise the fallback says keep-alive, and a per-connection limit is
  silently exceeded (found in review).
- **The records app now calls `set_close` on its 100th answer** and stops on
  `!response_keep`.
- **The README Sketch uses `response_keep`.**

## Alternatives

- **A `keep` argument on `send_response`:** this changes every caller and
  invites passing `true`, which the typed layer must not trust. Rejected.
- **A `Connection: close` header through `add_header`:** `Connection` is
  reserved (`rejected_reserved_header`) because Granite must keep the header
  and its own disposition consistent. Kept reserved.

## Tests

- **`granite_set_close.rs`:** a kept-alive `GET /` answers
  `Connection: keep-alive`. A `GET /bye` whose handler calls `set_close`
  answers `Connection: close`, and the server closes. `response_keep` was
  false.
- **`records_last_request_on_a_connection_says_connection_close`:** on one
  connection, answers 1..99 say keep-alive and answer 100 says close, then
  EOF. It fails on the previous records app.
- **`readme_sketch_serves_and_exits`** still builds and runs the updated
  Sketch.

## Compiler finding

Writing `keep && !resp.close` as a call argument exposed a lowering crash
for non-scalar operands before a short-circuit operand. It was fixed
separately in 42206df.
