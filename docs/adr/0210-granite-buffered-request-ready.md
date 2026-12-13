# ADR 0210: `granite::buffered_request_ready`

Status: Proposed, for owner review (2026-12-11). An additive Granite API.
It changes no existing behaviour.

## Context

Granite's readers (`read_request`, `read_request_body`, the typed and
dynamic readers) block. They return only when a request is complete or a
deadline passes.

In beta journey 16, an in-memory HTTP counter service, Sonnet served
every connection from one process with `net`'s epoll calls. Per its
report, its first version called a reader on every readiness event, and
six half-sent requests delayed another client by 4.9 s. It fixed this by
buffering each connection itself and checking for a complete request
before calling the reader. That meant repeating Granite's framing rules:
the header end, `Content-Length`, the body limit, and the rejections.

## Decision

`buffered_request_ready(carry: &bytes, max_body: i32) -> i32` inspects
`carry` only. It reads nothing and changes nothing. It returns:
- `0` when more bytes are needed: the header is incomplete, or a valid
  `Content-Length` body within `max_body` is not all buffered;
- `1` when a reader called now returns without waiting. Either a whole
  request is buffered, or the header alone decides a rejection: `400` for
  a malformed line, ambiguous or chunked framing, or a bad length; `413`;
  or `431` for a header block ending past `max_header()`;
- `431` when there is no header end yet and `carry` is more than 3 bytes
  longer than `max_header()`, so any header end still to come lies past
  the limit. A reader would wait for more input before reporting that, so
  the caller answers 431 and closes.

Review AK found that the first draft's bound, `max_header()` itself, was
3 bytes too low. For example, a buffer of 8193 bytes ending `CR LF CR`
completes with one more `LF` into a header ending at 8190, and the reader
accepts it. A buffer of 8193 to 8195 bytes now gets `0`.

With `read_request`, which reads no bodies, pass `max_body` 0. Otherwise
a request declaring a body gets `0` from the helper, while
`read_request` would return at once. After a kept-alive request, the loop
calls the helper again before waiting, since `carry` may hold the next,
pipelined request. The helper works for plaintext connections only.

It uses Granite's own private framing functions, in the order the reader
uses them, so the two cannot drift apart unnoticed: the test below
compares them directly.

## Alternatives

- **A non-blocking reader.** That would change every reader's contract,
  or add a parallel set of them. The helper keeps the existing readers
  and gives an event loop exactly the check it lacked.
- **Make the reader report 431 at once** for an oversized buffered
  header. That is a behaviour change to the readers. The helper's `431`
  return covers the event-loop case without it.

## Evidence

Review AK compared the helper with `read_request_body`, `read_request`
(with `max_body` 0) and `read_typed_request` on about 1,800 generated
buffers. It found no disagreement other than the cap bound above. The
buffers covered methods, request-target forms, `Content-Length`
variants, chunked and obs-fold headers, `max_body` values from -1 to
2147483647, and a grid around the header-size limit.

`granite_ready.rs` builds a fixture that pre-fills `carry`, prints the
helper's answer, and calls `read_request_body` on a connection whose
client sends nothing more. It covers 19 cases: an empty buffer, a half
header, GET (1.1 and 1.0), `Content-Length: 0`, partial, whole and
over-full bodies, a body exactly at `max_body`, 413, a bad length, two
lengths, chunked, garbage, and three header-size cases: a header ending
past the cap; no header end at 8192, 8195 and 8196 bytes; and 8193 bytes
ending in a partial `CR LF CR`. The checks:
- **When the helper says `1`:** the reader returns in under 1 s, with
  the status the case expects.
- **When it says `0`:** the reader waits out its 1.5 s deadline and
  returns 408.
