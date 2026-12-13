# granite

Granite is Cave's webserver Quarry — a minimal HTTP/1.1 server library written
entirely in Cave over the built-in `net` TCP primitives
([ADR 0049](../../docs/adr/0049-granite-webserver.md)). It provides the reusable
HTTP building blocks; a consumer (such as the [dashboard](../dashboard/README.md),
its first) supplies the routing and the response bodies.

It is loopback-only. It handles the hard parts of framing — requests split across
packets, a bounded request-header size, responses written even when a single write
is partial, whole-read/whole-write deadlines, prefork concurrency with a reaping
supervisor, **bounded opt-in keep-alive** (many bodyless GETs per connection with
idle and request caps), and **bounded fixed-length request bodies** (a single
size-limited `Content-Length` body, read under one deadline, with the next request
preserved). `accept_conn` sets `TCP_NODELAY`. It serves over **plaintext or TLS**:
Granite's HTTP, deadlines, and policy are transport-agnostic — a connection is a
`Conn` (a socket plus an optional TLS handle), and only the record-layer read/write
dispatch on the transport, so a plaintext program links no TLS library
([ADR 0060](../../docs/adr/0060-granite-tls.md)).

## API (`src/granite.cave`)

- `listen(port) -> i32` — listen on 127.0.0.1:`port` (0 = an OS-assigned
  ephemeral port); returns the listening fd or a negative error. Also suppresses
  SIGPIPE.
- `port_of(fd) -> i32` — the bound port (use after `listen(0)`).
- `accept_conn(fd) -> i32` / `close_conn(fd) -> i32`.
- `close_conn_graceful(fd, linger_ms) -> i32`
  ([ADR 0157](../../docs/adr/0157-graceful-close.md)) — close a connection that may
  still be receiving, for example after `set_close` or when a client pipelined past a
  limit.
  - **Why:** `close_conn` with unread input makes the kernel send a reset. The client
    then sees "connection reset" instead of a clean end, and over a network it can
    lose answers still in flight.
  - **What it does:** it shuts down writing, then discards input until one of these
    happens: the client closes, 100 ms pass with no input, `linger_ms` elapse in
    total, or 16 MiB have been discarded. Then it closes.
  - **Cost:** an idle client costs at most about 100 ms, and a client that keeps
    sending costs at most `linger_ms`.
  - **TLS:** send the TLS close first, then call this.
  - **Non-blocking descriptors:** the per-read timeout has no effect, so the drain ends
    at once and this is a plain close. Call `net::set_blocking(fd)` first, as the
    dashboard's TLS path does after `close_tls`.
- `Conn` / `conn_plain(fd) -> Conn` / `conn_tls(fd, ssl) -> Conn` / `conn_fd(&Conn) -> i32`
  — a connection Granite's I/O operates on: the TCP descriptor plus an optional TLS
  handle (0 = plaintext). Build a plaintext `Conn` after `accept_conn`, or a TLS one
  after the `tls` module's `accept_tls`. `conn_fd` is the socket (e.g. to close it
  after a TLS teardown). Socket options/timeouts always use the underlying `fd`.
- `prefork(n, arm_delay_ms) -> i32` / `supervise(lfd) -> i32` — prefork bounded
  concurrency: after listening, `prefork` returns a role — a worker (`1..n`, run
  your accept loop on the shared inherited socket; the kernel hands each
  connection to one idle worker) or the supervisor (`0`, call `supervise`, which
  reaps workers). `n <= 1` is a single process. Workers die with the server
  (`PR_SET_PDEATHSIG`); a worker orphaned before the signal arms exits itself
  (the `parent_pid` race guard); the supervisor reaps a worker that dies mid-run.
  Each worker opens its own per-request resources. `arm_delay_ms` is a test knob
  (pass `0`).
- `read_request(&Conn, timeout_ms, idle_ms, first, &mut carry, &mut method, &mut target) -> i32`
  — read and parse the next request on a connection into the persistent `carry`
  buffer, for bounded keep-alive. `carry` **retains bytes of a pipelined next
  request** (served without another `recv`). The whole-header read is bounded by
  one deadline (`timeout_ms`, remaining budget per `recv`); between requests the
  wait for the next first byte is bounded by `idle_ms`. Returns `200` (a bodyless
  HTTP/1.1 GET the connection may keep alive), `205` (serve then **close**: a
  single unambiguous framed body, HTTP/1.0, or `Connection: close`), `431`/`408`,
  `400`, or `0` (idle/peer-closed — send nothing, just close). Bodies are not
  consumed. **Ambiguous body framing** — conflicting `Content-Length`, or
  `Transfer-Encoding` with `Content-Length` — returns `400` and the caller closes
  without serving, so a smuggled request pipelined in `carry` is never parsed.
  Header names are matched case-insensitively, and `close` is honoured as one token
  of a comma-separated `Connection` value.
- `read_request_body(&Conn, timeout_ms, idle_ms, first, max_body, &mut carry, &mut method, &mut target, &mut body) -> i32`
  — like `read_request`, but for a consumer that handles request bodies (e.g. the
  [echo](../echo/README.md) app). A single valid `Content-Length` within `max_body`
  is read into `body`: the limit is checked **before** the body is read or allocated
  (oversized → `413`), exactly `Content-Length` bytes are consumed under **one
  whole-body deadline** (`timeout_ms`), and any following bytes (a pipelined next
  request) are preserved in `carry`. Returns `206`/`207` (body read, keep-alive
  eligible / must close), `200`/`205` (bodyless, as `read_request`), `413`
  (oversized), `431`/`408`/`400` (an invalid `Content-Length`, ambiguous framing, or
  a chunked `Transfer-Encoding` — chunked decoding is a later slice — are `400`), or
  `0` (idle, peer close, or a **truncated** body → close without invoking the
  handler). Shares `fill_header`/`parse_request_line` with `read_request`.

**Private read result (compatibility adapters).** `read_request_body` is now a thin
adapter over a Granite-private reader, `read_outcome`, which returns a module-private
`ReadOutcome` built from one read: the legacy code, an `accepted` flag (true only for
a complete read with legacy code `200`/`205`/`206`/`207`), the exact validated method
and target bytes, the body from the same read, the parser-derived disposition (`keep`
for `200`/`206`, otherwise close; never keep on a rejected read), and a `method_class`
tracked separately from acceptance: `0` none validated (malformed request line, no or
partial header, first-read `408`, `431`), `1` `HEAD`, `2` another validated method.
The class comes from the request line alone, so a valid `HEAD` line keeps class `1`
through later header-syntax, framing (`400`), `413`, body-`408` and truncated-body
(`0`) outcomes. (The typed layer additionally classifies a complete first line still
in `carry` after a header-phase `408`/`431`; `read_outcome` itself is unchanged.) The type and its constructors are not `pub`, so no other module can
name, construct or modify one or pair a verdict with another read's facts. Public
signatures, return codes, output-buffer contents (method/target are still filled
whenever the request head parsed, the body only on a complete read), `carry`
handling, limits and timeouts are unchanged; a truncated body still returns `0` (send
nothing, close) and a first-read timeout before any byte still returns `408`. Tests:
`granite_read_outcome_*` in `crates/cave-cli/tests/e2e.rs` (loopback, via a probe
appended to a staged copy of the package, plus an external-module compile check).
`read_request` is unchanged and does not yet use the private result.

**Request-line and header-field syntax.** `parse_request_line` also validates, before
any framing classification or copy-out, that the method is a non-empty RFC 9110 token,
that the version is exactly `HTTP/1.0` or `HTTP/1.1` (case-sensitive, nothing
trailing, no bare CR), and that every header line is `token ":" value` terminated by
CRLF (no whitespace before the colon, no obsolete line folding, no bare CR/LF, no
control bytes other than HTAB in values). A malformed field such as
`Content-Length : 5` is therefore a `400` in both `read_request` and
`read_request_body`, never treated as a body-bearing request. Covered by the e2e test
`granite_request_line_and_header_syntax_both_readers`.

**Request-target validation.** Both readers share `parse_request_line`, which
validates the complete target token (private `tg_*` helpers) against the form its
method allows *before* anything is copied to `method`/`target`; a failure returns
`400` through the existing malformed-request path (request consumed from `carry`,
caller responds `400` and closes). Accepted targets are copied byte-for-byte (no
decoding or normalisation). Accepted forms: origin-form (`/path[?query]`);
absolute-form per RFC 3986 `absolute-URI` (`scheme://[userinfo@]host[:port][/path][?query]`,
or `scheme:` followed by an absolute, rootless or empty path and optional query, e.g.
`mailto:`, `urn:isbn:0451450523`, `about:123`, `example:123/path`, and `example.com:80`
for non-`CONNECT` methods (scheme `example.com`); the host and port may be empty, e.g.
`file:///tmp/a`, except that an `http`/`https` target must have an authority (`//`)
with a non-empty host per RFC 9110 §4.2, so `http:/p` is rejected); `CONNECT`
authority-form only (non-empty `host:port`, at least one port digit, bracketed IPv6
allowed); asterisk-form `*` for `OPTIONS` only. A port may have any number of digits
including leading zeros (`example.com:000443`); for `CONNECT` and `http`/`https` its
value must be ≤ 65535, while other schemes accept any digit run (RFC 3986 §3.2.3
leaves the port's meaning to the scheme). Rejected: a literal `#`, controls/space/DEL/non-ASCII bytes,
`"<>\^`{|}`, `[`/`]` outside an IP-literal (IPv6 or IPvFuture) host, a `%` not
followed by two hex digits, an empty target, malformed authority/host/port syntax or
IPv6/IPv4 literals (including a leading zero in a multi-digit octet of an embedded
IPv4, e.g. `[::ffff:192.0.002.1]`), `CONNECT` with any non-authority form, and
`*` with any method other than `OPTIONS`. Limits: reg-name hosts are checked for syntax only (no DNS
or IDNA), and an IPv6 zone id is not accepted. Version, header-line and framing
validation are separate, later slices.
- `respond(&Conn, timeout_ms, status, reason, content_type, &body, keep) -> i32` —
  write a complete response (status line, `Content-Type`, computed
  `Content-Length`, `Connection: keep-alive`/`close` per `keep`, blank line, body)
  under **one whole-response deadline**: the budget remaining to `timeout_ms` is
  recomputed before each `send`, so a slow-reading client can't keep a
  partial-write loop alive past the deadline, and a mid-write disconnect returns
  an error (handled) rather than a signal. It returns `-2` and writes nothing
  when `status` is not 100..999 or `reason`/`content_type` is not a valid field
  value (visible ASCII, SP and HTAB, no leading or trailing blank), so a CR/LF
  in either cannot inject response headers.
- `set_send_buffer(&Conn, bytes) -> i32` — cap a connection's send buffer so a slow
  reader makes a large write block (and so reach its deadline) promptly instead of
  the kernel absorbing the whole response; a server-tuning/diagnostic knob.
- `append_str` / `append_bytes` / `append_decimal` — byte helpers for building
  response bodies.
- `buffered_request_ready(&carry, max_body) -> i32` ([ADR
  0210](../../docs/adr/0210-granite-buffered-request-ready.md), for owner
  review) — whether a reader can run on `carry` without waiting: `0`
  (needs more bytes), `1` (a reader returns at once), or `431` (no header
  end and more than `max_header() + 3` bytes; answer and close). For an event loop; see "Serving
  many clients".

### Typed requests, exact routes and typed responses

A thin layer over the same reader and the same whole-response deadline; it adds no
parsing. The low-level entry points above keep their signatures and bytes.

- `read_typed_request(&Conn, timeout_ms, idle_ms, first, max_body, &mut carry, &[Route]) -> ReadResult`
  — one read with **exactly** the behaviour of `read_request_body` (same `carry`
  handling, `max_header()`/`max_body` limits, idle/header/body deadlines, codes),
  plus route selection for an accepted read (below).
  **Read outcomes:** `ReadResult::Ready(Request)` only for a complete accepted read
  (legacy `200`/`205`/`206`/`207`); every other read is `ReadResult::Failed(ReadFailure)`
  whose `failure_code(&ReadFailure)` is the legacy code — `0` (idle, peer close, or
  truncated body: send nothing, close), `400` (malformed line/headers, ambiguous or
  invalid framing, chunked), `408`, `413`, `431` (answer with `send_failure_response`
  if desired, then close). A failed read is never routed and has no `Request`, so it
  cannot reach dispatch or `send_response`. Accessors: `request_route(&Request) ->
  RouteMatch`, `request_method`/`request_target`/`request_body(&Request) -> bytes`
  (exact bytes, copied once from the parser's result) and `request_keep(&Request) ->
  bool` (the parser's disposition: may serve the next request on this connection, or
  close). Accepted keep-alive requests leave a pipelined next request in `carry`.
- `Route { method, target, id }`, `add_route(&mut [Route], method, target, id)` —
  **route matching** over an ordered table, performed **inside `read_typed_request`**
  from the parser's own method and target: the **first** entry (in insertion order)
  whose method **and** target equal the request's byte-for-byte is
  `RouteMatch::Matched(id)`; otherwise the explicit `RouteMatch::NoMatch` (e.g. answer
  `404`). Matching is exact and case-sensitive with no decoding, normalisation,
  prefixes or parameters, and **the query string participates**: a route for `/a`
  does not match `/a?x=1`, and one for `/a?x=1` does not match `/a?x=2`, `/a?` or
  `/a?x=1&y=2`. An origin-form route never matches the absolute-form spelling of the
  same resource. A later duplicate entry is never selected. `id` is the consumer's
  handler number (Cave has no function values). An empty table is allowed: every
  request is then `NoMatch`, for an application that dispatches on
  `request_method`/`request_target` itself.
- **A path that may carry a query string** (for example `/records.tsv` and
  `/records.tsv?x`) cannot be one exact route. On `RouteMatch::NoMatch`, use
  `path_is(&req, "/records.tsv") -> bool`: whether the target's path, the
  bytes before the first `?`, is exactly that (no decoding; an absolute-form
  target does not match). `has_query(&req) -> bool` says whether there is a
  `?`; read the query with `parse_query`. Both read the caller-visible
  target, like `parse_query`: they help the handler choose, and Granite
  decides nothing from them. (Records, written earlier, compares fixed
  prefixes such as `/records.json?title=` instead.) Use `path_is` to
  choose a response, never to deny access: with no normalisation,
  `//admin`, `/admin/` and `/%61dmin` are not `path_is(&req, "/admin")`.

  ```cave
  if path_is(&req, "/records.tsv") {
      if has_query(&req) {
          // 400: this route takes no query
      }
  }
  ```
- **Trust boundary: Granite never decides from a caller-writable field.** Cave has no
  field-level privacy, so any module holding a `Request` can assign its fields. The
  layer is built so that this cannot change what Granite does: (1) the route is
  selected before the `Request` reaches the caller, so overwriting `target`/`method`
  afterwards changes neither the selected route nor anything sent; those fields are the
  caller's own copies. (2) The facts the writers act on — the disposition, the parser's
  HEAD class and whether the method is `CONNECT` (accepted read), and the legacy code
  plus HEAD class (failed read) — live in the Granite-private enums `Framing` and
  `Verdict`. Another module cannot name them, so it cannot construct a value (a
  qualified, unqualified or struct-literal attempt does not type-check), and an enum
  payload has no in-place assignment, so it cannot edit one: `keep = true`, a forged
  code `400` on a code-`0` failure, or a non-`HEAD` class on a `HEAD` read are not
  expressible. **Residual limit:** a caller can copy a whole genuine `Framing`/`Verdict`
  from a *different* read — exactly equivalent to passing that other read's
  `Request`/`ReadFailure` to the writer, which no API can prevent without
  connection-bound state — and can always bypass the typed layer with the low-level
  `respond`, whose `keep` is caller-chosen. The guarantee is therefore that the typed
  writers frame each answer from facts the parser produced for *some* read, never from
  values the caller made up.
- `new_response(status, content_type, body) -> Response`, `add_header(&mut Response,
  name, value)`, `add_set_cookie(&mut Response, name, value, attributes)` — build a
  response. Extra fields are emitted in insertion order after Granite's own
  `Content-Type`, `Content-Length` and `Connection` fields; repeated names are emitted
  once per call.
- `set_close(&mut Response)`, `response_keep(&Request, &Response) -> bool`
  ([ADR 0156](../../docs/adr/0156-granite-set-close.md)) — end a kept-alive connection
  politely:
  - `set_close` makes `send_response` say `Connection: close` even when the request
    allowed keep-alive, for example at a per-connection request limit or on shutdown.
    It can only take keep-alive away; it never grants it.
  - `response_keep` is `request_keep(req)` and not `set_close`. A serving loop reads
    the next request only when `send_response` returned 0 and `response_keep` is true.
  - `close` belongs to the `Response`. If `send_response` rejects a response and you
    send a fallback (a new `Response`), call `set_close` on the fallback too.
- `send_response(&Conn, timeout_ms, &Request, &Response) -> i32` — validate, then
  write. Granite writes the status line (`HTTP/1.1 <status> <reason>`, the reason from
  a fixed table, empty for other codes), `Content-Type`, `Content-Length` **derived from
  the body**, and `Connection` from the parser's disposition (and `set_close`); the header block and body
  share **one absolute deadline** (`timeout_ms` from the call). For a request the parser
  classified as `HEAD` the body's length is declared but its bytes are not sent.
  Returns `0`, `-1` (write error or deadline, as `respond`), or a rejection code below.
- `send_failure_response(&Conn, timeout_ms, &ReadFailure, &Response) -> i32` — answer a
  failed read, always with `Connection: close` (then close). Same validation, deadline
  and return codes, plus: the status must be 4xx/5xx (`rejected_framing()` = -8
  otherwise), and a code-`0` failure gets no response at all (`rejected_no_response()`
  = -9). **Body bytes are sent only when the parser validated a complete non-`HEAD`
  request line** before the read failed. For a validated `HEAD` line (e.g. `HEAD` with
  an invalid header field → `400`, an oversized `HEAD` body → `413`, or a complete
  `HEAD` line whose header block then stalled → `408` or overflowed → `431`) the header
  block declares the body's length but no body bytes follow (RFC 9112 §6.3). When no
  request line was validated (a malformed line, or a `408`/`431` before the first line
  completed) the method is unknown, so the answer is `Content-Length: 0` with no body —
  well-framed whether or not the client sent `HEAD`.
- **Exchange framing** (checked by `send_response` after `check_response`, before the
  first byte): a 2xx answer to `CONNECT` is rejected (`rejected_framing()` = -8) — the
  client would enter tunnel mode after the header block, which the typed writer does not
  implement (a non-2xx answer to `CONNECT` is an ordinary framed response); a `205 Reset
  Content` must have an empty body (sent with `Content-Length: 0`), otherwise -8.
- **Header validation** (`check_response(&Response) -> i32` runs it without writing;
  the senders run it **before the first byte**, so a rejected response writes nothing):
  status must be 200–599 and not 204/304 (`rejected_status()` = -2); `Content-Type`
  non-empty and a valid field value (`rejected_content_type()` = -3); every extra name
  a non-empty RFC 9110 token (`rejected_header_name()` = -4); every value visible ASCII,
  SP and inner HTAB only — no CR, LF, NUL, other controls, DEL or non-ASCII, and no
  leading/trailing whitespace (`rejected_header_value()` = -5); and no extra field may
  name, case-insensitively, `Content-Length`, `Transfer-Encoding`, `Connection`,
  `Keep-Alive`, `Upgrade`, `Trailer` or `Content-Type` (`rejected_reserved_header()` =
  -6), so framing, connection disposition and content type stay under Granite's control.
- **Cookie helper — serialization only.** `add_set_cookie` appends one separate
  `Set-Cookie: name=value` field (`; attributes` appended when `attributes` is
  non-empty; never comma-folded). It checks only syntax: the name is an RFC 9110 token,
  the value RFC 6265 `cookie-value` octets (optionally double-quoted; no space, `;`,
  `,`, `\`, controls or non-ASCII), and `attributes` a valid field value; `name` + `value` + `attributes` may total at most
  `max_set_cookie_bytes()` (4096) bytes, checked before any copy. On invalid or oversize
  input nothing is appended and the response records `rejected_cookie()` (-7), so it is
  never sent. It adds no defaults (`Secure`, `HttpOnly`, `SameSite`, `Path`), does no
  signing or encryption, and provides no session or authentication semantics; it
  makes no security claim beyond keeping the field well-formed.
- **Request headers.** `request_header(&Request, &str) -> HeaderLookup` looks up
  a whole field name using ASCII case-insensitive comparison. An empty name or a
  name containing a byte outside the RFC 9110 token set returns `Absent`. A single
  field returns `One(bytes)`, an owned copy of its value with surrounding spaces and
  tabs removed (which may be empty); multiple fields return `Repeated`, without
  combining them. Accepted requests retain an owned copy of their validated field
  lines, bounded by `max_header()`; failed reads yield no request or stored headers.
- **Request Content-Type.** `request_content_type(&Request) -> bytes` returns an
  owned copy of the single field value with surrounding spaces and tabs removed,
  or empty when absent or repeated. `request_media_type_is(&Request, &str) -> bool`
  requires exactly one field and compares the portion before the first semicolon,
  trimmed of spaces and tabs, using ASCII case-insensitive comparison. Header names
  are case-insensitive. Parameters are not interpreted; form decoding does not check
  the media type automatically. Capture uses the existing validated header limit.
- **Request cookies (reader).** `read_typed_request` captures the request's `Cookie`
  field(s) from the already-validated, size-bounded header block (case-insensitive
  name; repeated fields are joined with `"; "`). `request_cookies(&Request) ->
  [Cookie]` parses them (`parse_cookies(&bytes)` is the pure parser) into ordered
  `name=value` pairs, readable with `cookie_name`/`cookie_value`; `find_cookie(&[Cookie],
  name) -> i32` gives the index of the first exact, case-sensitive match or `-1`. A
  pair is kept only if its name is a token and its value a valid RFC 6265
  `cookie-value`; other pairs are skipped without affecting the rest. A quoted value
  keeps its quotes; nothing is percent-decoded; at most `max_cookies()` (64) pairs are
  returned. Header validation and the `max_header()` limit are unchanged (a malformed
  header is still `400`, an oversized block `431`). Reading a cookie authenticates
  nothing: values are untrusted client input.

Tests: `crates/cave-cli/tests/granite_routing.rs` (a native loopback fixture built with
`cave build --dep granite=…`): exact method-and-target selection, query-string
matching, duplicate handling, explicit no-match, a body split across writes, three
pipelined keep-alive requests served from `carry`, HEAD framing, malformed/ambiguous/
oversized/truncated/stalled/idle reads that never reach dispatch, body-less answers
to failed `HEAD` reads (including header-phase `408`/`431` after a complete `HEAD`
line), `Content-Length: 0` answers when no request line was validated, a refused
non-error answer to a failed read, exact wire bytes for a normal response, repeated
`Set-Cookie` fields and a computed `Content-Length`, the legacy `respond` bytes, 28
invalid-metadata cases rejected with nothing written, 2xx-to-`CONNECT` and
`205`-with-body rejected with nothing written (plus a framed `403` to `CONNECT` and an
empty `205`), a handler that overwrites `method`/`target` without changing the route,
framing or disposition, and compile-time rejection (from another module) of naming
`Framing`/`Verdict`, forging or assigning a value of either, and building a
`Request`/`ReadFailure` literal.

**Form component output.** `append_form_component(&mut out, &bytes)` appends one
`application/x-www-form-urlencoded` name or value, leaving existing output intact.
ASCII letters, digits, `-._~` are copied, spaces become `+`, and every other byte
(including NUL and non-UTF-8) becomes `%XX` with uppercase hex. Empty input appends
nothing. Add `=` and `&` separators separately. This encodes a form component, not
HTML or JSON; apply the appropriate encoding for any surrounding output context.
The caller must bound the input and response: input length and worst-case final length
`len(out) + 3 * len(input)` must each fit in `i32::MAX`. The helper imposes no size
limit; ordinary sequence allocation or capacity failure traps.

**Form decoding (`application/x-www-form-urlencoded`).** Pure functions over a body the
readers already accepted — the body-size limit (`max_body`), whole-body deadline and
framing checks stay those of `read_request_body`/`read_typed_request` and are not
repeated. `parse_form(&bytes, max_fields, max_field_bytes) -> FormResult`
(`Parsed(Form)` | `Rejected(code)`) and `request_form(&Request, ..)` decode
`name[=value]` pairs joined by `&`; the empty body is zero fields and a bare `name` has
an empty value. Neither checks the request's `Content-Type`; to require
`application/x-www-form-urlencoded`, check it with `request_header` first. `+` is a space and `%XX` (either hex case) is that byte, including
NUL (`%00`; values are length-delimited). An empty name (`=v`, `=`) is a field named
by the empty string, as standard serializers can emit it. Rejections
(never a panic, no partial form): `form_err_malformed()` (1: bad/truncated `%` escape,
raw byte outside 33..126 such as a space/control/non-ASCII, empty pair such as `a&&b`
or a leading/trailing `&`), `form_err_too_many_fields()` (2), `form_err_field_too_large()` (3: a *decoded*
name or value over `max_field_bytes`) and `form_err_duplicate_key()` (4: compared on
decoded names, case-sensitive). Decoding is linear in the body; duplicate detection
merge-sorts the decoded names (O(B log n) byte comparisons, no hashing), so it stays
bounded by the body and field limits. `parse_query(&Request, max_fields, max_field_bytes) -> FormResult` applies the same
rules and errors to the bytes after the first literal `?` in the request's target;
no `?` or an empty query gives an empty form. It reads the caller-visible target,
which Cave permits callers to overwrite. Request-target validation happens before
this function, and exact routing still includes the query. Decoded bytes need not be
UTF-8; text accessors report invalid UTF-8 as described below.
Accessors: `form_len`, `form_name_at`/`form_value_at`
(copies, body order), `form_optional(&Form, name) -> Result<Option<bytes>, i32>` and
`form_optional_text(&Form, name) -> Result<Option<str>, i32>` (absent: `Ok(None)`;
present valid UTF-8: `Ok(Some(value))`, including `Some("")` for an empty value;
invalid UTF-8: `Err(form_err_not_utf8())` = 6), and
`form_required(&Form, name) -> Result<str, i32>` (`Err(form_err_missing())` = 5;
`Err(form_err_not_utf8())` = 6 when the decoded value is not valid UTF-8; a
present-but-empty value is `Ok("")`). Cave has no field privacy, so an importing module
can build a `Form` by hand; all named accessors therefore re-check uniqueness and return
`Err(form_err_duplicate_key())` (4) for a repeated name rather than the first match.
`form_text_length_valid(&str, min_bytes, max_bytes) -> bool` checks an already decoded
text value against inclusive byte bounds. Empty text has length zero; multibyte UTF-8
and embedded NUL count by their encoded bytes, not characters. It returns `false` for
out-of-range lengths, negative bounds, or a minimum above the maximum. Obtain text via
an accessor and handle its missing, duplicate, or invalid UTF-8 errors first; this check
does not change parsing or its limits.
`form_required_boolean(&Form, name) -> Result<bool, i32>` accepts exactly the
case-sensitive decoded UTF-8 strings `true` and `false`. Missing and duplicate names
return errors 5 and 4, respectively; invalid UTF-8 returns 6; all other values,
including empty strings, numbers, whitespace and different capitalization, return
`form_err_invalid_boolean()` (9). No value is coerced.
`form_optional_boolean(&Form, name) -> Result<Option<bool>, i32>` accepts the same
values, returning `Ok(None)` when absent and `Ok(Some(value))` when present and
valid. It propagates duplicate-name (4), invalid UTF-8 (6), and invalid boolean (9)
errors; duplicate detection precedes UTF-8 validation.
`form_required_choice(&Form, name, allowed: &[bytes]) -> Result<i32, i32>`
returns the zero-based index of the first exact, case-sensitive decoded UTF-8 value
in the caller's fixed list. An unknown value or empty list returns
`form_err_invalid_choice()` (10); missing, duplicate and invalid UTF-8 return errors
5, 4 and 6 respectively, with duplicate detection preceding UTF-8 validation. Empty
values match an empty choice, and duplicate choices select the first index. Choices
are compared as bytes; invalid UTF-8 choices cannot match a validated value. Neither
input is modified. Callers should bound the list and its entries; work scales with
their lengths. Use the returned index to select an application-defined typed value.
`form_optional_choice(&Form, name, allowed: &[bytes]) -> Result<Option<i32>, i32>`
uses the same matching rules: absent returns `Ok(None)`, and a valid present value
returns `Ok(Some(index))`. It propagates duplicate-name (4), invalid UTF-8 (6),
and invalid choice (10) errors unchanged, including duplicate detection before
UTF-8 validation.
`form_required_decimal(&Form, name) -> Result<i64, i32>` requires one or more ASCII
digits and accepts leading zeros, returning a value from 0 through 9223372036854775807.
Absent names return `form_err_missing()` (5); empty values, signs, whitespace, and
non-ASCII bytes return `form_err_invalid_decimal()` (7); values above the maximum
return `form_err_decimal_overflow()` (8). Invalid syntax takes precedence over overflow.
`form_optional_decimal(&Form, name) -> Result<Option<i64>, i32>` uses the same
syntax, bounds and errors, but returns `Ok(None)` for an absent name and
`Ok(Some(value))` when present and valid. Invalid UTF-8 is invalid decimal syntax (7).
`form_required_signed_decimal(&Form, name) -> Result<i64, i32>` and
`form_optional_signed_decimal(&Form, name) -> Result<Option<i64>, i32>` accept
`-?[0-9]+` over decoded ASCII bytes, including leading zeros and `-0`, within the
full i64 range. Plus signs, whitespace, empty values and all other bytes are invalid.
They borrow the form and name, leave the form unchanged, and return scalars without
copying the value. Duplicate names (4) take precedence over missing (5), invalid
decimal (7), and decimal overflow (8), in that order; syntax is checked completely
before overflow, even after an overflowing digit prefix. The optional accessor returns
`Ok(None)` for a missing name. Existing caller-selected form decoding limits apply.
`form_decimal_range_valid(value: i64, min: i64, max: i64) -> bool` checks an
already parsed value against inclusive bounds. It returns `false` for values outside
the range or reversed bounds; equal bounds accept only that value. Bounds may be any
`i64`. Handle accessor errors and optional absence before applying this predicate.
Not done: charset handling, UTF-8 validation outside the text accessors, multipart.
`form_allowed_names(&Form, &[bytes]) -> Result<bool, i32>` checks every decoded
name against the caller's allowed names using exact, case-sensitive bytes; order does
not matter, and missing allowed names are fine. It returns `Ok(false)` for an unknown
name and `Err(form_err_duplicate_key())` (4) for any duplicate in the form, even if
another name is unknown. An empty form succeeds; an empty allowlist accepts only an
empty form. Duplicate allowlist entries are harmless. Neither input is modified. The
check reuses duplicate detection and scans the supplied allowlist for each field, so
callers should bound both sequences and their name lengths. It does not validate field
values or enforce required names.
Tests: `crates/cave-cli/tests/granite_form.rs` (native fixture).

### Session cookies and CSRF (ADR 0100)

These are helpers for the server-side session design (ADR 0098). Granite stores
nothing: the application keeps `digest::sha256(id)` and the session's CSRF token in
its own database.

- `request_session_cookie(&Request) -> SessionCookie` classifies the session cookie:
  - `Absent`: no `__Host-sid` cookie;
  - `Present(id)`: exactly one, with a well-formed 64-character lowercase hex value;
  - `Invalid`: repeated, or malformed. Treat it as no session; never adopt a
    client-chosen value.
  
  `session_cookie_in(&[Cookie])` is the same check over parsed cookies, and
  `is_session_token(&bytes)` checks the token form.
- `set_session_cookie(&mut Response, id)` adds
  `__Host-sid=<id>; Path=/; Secure; HttpOnly; SameSite=Lax`. A malformed `id` makes
  the response `rejected_cookie()`, so it will not be sent.
- `clear_session_cookie(&mut Response)` adds the same attributes with `Max-Age=0`.
  Use it on logout.
- `csrf_matches(&Form, expected)` is true only for exactly one `csrf` field equal to
  a well-formed `expected`, under the constant-time `crypto::equal`.
- `origin_allowed(&Request, allowed)` checks the `Origin` field:
  - absent: true (the CSRF token is the control);
  - exactly `allowed`: true;
  - repeated, `null` or anything else: false.
  
  `origin_value_allowed(HeaderLookup, allowed)` is the pure form.

Tests: `crates/cave-cli/tests/granite_session.rs`.

## Sketch

A complete server on the typed layer. It prints its port, answers `GET /` with
`hello` and anything else with `404`, reuses a connection while the client keeps it
alive, and exits after three answers. Build it with
`cave build --dep granite=packages/granite/src sketch.cave -o sketch`. The test
suite builds and runs this exact block (`readme_sketch_serves_and_exits`), so it
stays correct. The low-level `read_request`/`respond` pair described above can
replace the typed calls when you need full control of the response.

```cave
use granite::listen
use granite::port_of
use granite::accept_conn
use granite::close_conn
use granite::close_conn_graceful
use granite::conn_plain
use granite::append_decimal
use granite::add_route
use granite::read_typed_request
use granite::request_route
use granite::response_keep
use granite::new_response
use granite::send_response
use granite::send_failure_response
use granite::failure_code
use granite::Route
use granite::ReadResult
use granite::RouteMatch

// Answer `GET /` with "hello" and anything else with 404, one connection at a
// time, until `limit` requests have been answered. A connection is reused while
// the client keeps it alive.
fn serve(lfd: i32, routes: &[Route], limit: i32) -> i32 {
    let text = "text/plain"
    var answered = 0
    while answered < limit {
        let fd = accept_conn(lfd)
        if fd < 0 { return 1 }
        let conn = conn_plain(fd)
        var carry: bytes = seq_new()           // bytes of a pipelined next request
        var first = true
        var open = true
        while open && answered < limit {
            match read_typed_request(&conn, 5000, 5000, first, 65536, &mut carry, routes) {
                Ready(req) => {
                    var body: bytes = seq_new()
                    var status = 404
                    match request_route(&req) {
                        Matched(id) => {
                            let hello = "hello\n"
                            std::append_str(&mut body, &hello)
                            status = 200
                        }
                        NoMatch => {
                            let nf = "not found\n"
                            std::append_str(&mut body, &nf)
                        }
                    }
                    let resp = new_response(status, &text, body)
                    let r = send_response(&conn, 5000, &req, &resp)
                    answered = answered + 1
                    open = r == 0 && response_keep(&req, &resp)
                }
                Failed(f) => {
                    if failure_code(&f) != 0 {       // 0: idle or closed, send nothing
                        let empty: bytes = seq_new()
                        let resp = new_response(failure_code(&f), &text, empty)
                        let r = send_failure_response(&conn, 5000, &f, &resp)
                        answered = answered + 1
                    }
                    open = false
                }
            }
            first = false
        }
        // Graceful: after a rejected read (413, say) the client's unread
        // input would otherwise make the kernel send a reset that can destroy
        // the answer (ADR 0157).
        let c = close_conn_graceful(fd, 1000)
    }
    return 0
}

fn main() -> i32 {
    let lfd = listen(0)                        // 0: an OS-assigned port
    if lfd < 0 { return 1 }
    var line: bytes = seq_new()
    append_decimal(&mut line, port_of(lfd) as i64)
    push(line, 10)
    let w = fs::write_all(1, &line)            // tell clients where to connect
    var routes: [Route] = seq_new()
    let get = "GET"
    let root = "/"
    add_route(&mut routes, &get, &root, 1)
    let rc = serve(lfd, &routes, 3)
    let c = close_conn(lfd)
    return rc
}
```

The last answer before the limit may still say `Connection: keep-alive`, because
`send_response` reports the parser's disposition; the server then closes, which a
client sees as an ordinary end of the connection.

## Platform boundary

Granite keeps all HTTP framing, parsing, and formatting in Cave. Only the socket
syscalls live in `std` (`net`), a narrow header-checked binding. `net` links no
external library (plain libc sockets), so a plaintext Granite program needs no `-l`
flag. TLS is the same story: the record layer is OpenSSL behind the narrow `std`
(`tls`) binding, which a consumer opts into; Granite dispatches read/write to it over
a `Conn` **without importing `tls`**, so only a program that actually uses TLS links
libssl (ADR 0060). Granite does no crypto and no TLS protocol logic.

## Verification

Exercised through its first consumer, the dashboard, over a real loopback TCP
connection: a byte-exact `200` response, a request split across two writes, a
`404` for a missing resource, a `400` for a malformed request, a `431` for an
oversized header, and bounded I/O — a stalled or trickling client is cut off with
`408` by the single whole-header deadline; a client reading a large response
slowly is cut off by the whole-response write deadline while the next client is
still served; and a client that disconnects without reading leaves the server
running (see `crates/cave-cli/tests/e2e.rs`). A single-worker loopback baseline
(`GET /counts`) saturates near ~5,600 req/s with latency growing linearly with
offered concurrency (ADR 0049); with prefork workers (ADR 0050) a stalled client
holds one worker while a spare serves `/counts` before its deadline, the
supervisor reaps a killed worker (the rest keep serving), the fork/arm race leaks
no orphans, shutdown reaps every worker, and throughput scales to ~14k req/s
(~2.5× the single worker, knee around 4 workers) under a headroom load generator.
ADR 0051 isolated the per-request SQLite open (reuse landed), and ADR 0052's
keep-alive gives **1.6–6.3× more throughput and ~10–50× lower p95** on persistent
connections (to ~96k req/s on the fixed route at 4 workers) — the ~14k ceiling was
the connection path, now amortized. ADR 0053 pins the keep-alive framing boundary
(ambiguous `Content-Length`/`Transfer-Encoding` rejected with `400` and closed,
the pipelined smuggled request never served; case-insensitive names; comma-list
`close`) and, in the dashboard, a per-worker cached prepared statement — a
repeatable **+12–15%** on `/counts`. ADR 0054 adds bounded fixed-length request
bodies, exercised through the [echo](../echo/README.md) app: a binary body split
across reads and a body with the next request pipelined into one write are echoed
verbatim; an oversized length is `413` (nothing read), an invalid/conflicting/chunked
length is `400`, and a truncated body closes the connection without a response while
the next client is still served.

## Serving many clients

Both models in beta journey 16 (an in-memory counter service, 2026-12-11)
had to work these points out from the source.

- **`first` and the two deadlines.** Pass `first = true` for the first
  request on a connection:
  - **First request:** the wait for its first byte is bounded by
    `timeout_ms`, and expiry is `408`.
  - **Later requests** (`first = false`): the wait for the next request's
    first byte is bounded by `idle_ms`. Expiry, or the client closing,
    returns `0`: send nothing and close.
  - **Once any byte has arrived,** the whole header read is bounded by one
    `timeout_ms` deadline.
- **The readers block.** `read_request`, `read_request_body` and the
  typed and dynamic readers return only when a request is complete or a
  deadline passes. So in one process, connections are served one at a time:
  - a client that connects and stalls holds up everyone for up to
    `timeout_ms`;
  - a keep-alive client can hold the server for about `max_reqs` ×
    `idle_ms`.

  Keep both deadlines short (about a second) and the keep-alive cap low,
  or use `prefork`.
- **`prefork` workers share no memory.** Each worker is a separate process
  with its own copy of the program's state, so a count kept in memory
  differs from worker to worker. Keep shared state outside the process,
  such as a SQLite database that each worker opens itself, or serve from
  one process.
- **An event loop checks `carry` first.** A single-process loop (with
  `net`'s epoll calls) receives each connection's bytes into that
  connection's `carry` itself. It calls a reader only when
  `buffered_request_ready(&carry, max_body)` (ADR 0210) returns `1`, so
  the reader returns without waiting:
  - `0`: more bytes are needed;
  - `431`: the header is already too large; answer `431` and close.

  Pass the reader the same `max_body`; with `read_request`, which reads no
  bodies, pass 0 to the helper. After a reader returns a kept-alive
  request, call the helper again before waiting for input, since `carry`
  may already hold the next, pipelined request. The loop still needs its
  own deadline for a connection that never completes a request. This
  works for plaintext connections only: with TLS the loop does not see
  the bytes.

## Limits

Loopback only; GET plus bounded fixed-length (`Content-Length`) request bodies via
`read_request_body` (chunked `Transfer-Encoding` decoding is a later slice — a
chunked request is rejected); no `SO_REUSEPORT`, no non-loopback binding. Keep-alive,
prefork concurrency, fixed-length bodies, and TLS are in (ADRs
0050/0052/0053/0054/0060). TLS is server-side and loopback (no client certs/mTLS,
SNI/multi-cert, or non-loopback binding yet). The framing and the per-phase deadlines
are correct, so the remaining slices build on them. Routing supports exact method-and-target and opt-in dynamic paths; no prefix routes,
middleware, session storage or authentication (session-cookie and CSRF helpers exist, ADR 0100; the application stores sessions); the typed writer does not
emit 1xx/204/304 responses, 2xx answers to `CONNECT` (no tunnelling), or a `205` with
content. None of this is production-ready.

For a complete bounded native example using optional UTF-8 text and a required
decimal, see [typed form example](../../examples/granite-form/README.md).

### Dynamic path routes

`DynamicRoute` tables are opt-in: add entries with
`add_dynamic_route(&mut table, &method, &pattern, id)` and read with
`read_dynamic_request(&conn, timeout_ms, idle_ms, first, max_body, &mut carry, &exact, &dynamic)`.
It reads like `read_typed_request` and first searches the ordered exact `Route`
table using byte-for-byte method and target matching, including the query. Only
if no exact route matches does it search the `DynamicRoute` table. An exact match
has no captures. Patterns start with `/` and
contain nonempty literal segments or whole-segment `{name}` captures; `/` is valid.
Names are unique ASCII identifiers (`[A-Za-z_][A-Za-z0-9_]*`). Braces elsewhere,
queries and fragments are rejected. Same-method patterns that can match the same
sequence of segments are rejected. Methods and literals compare case-sensitively.

The return is `ok()` (200), `route_err_pattern()` (1, malformed pattern or duplicate
name), `route_err_limit()` (2), or `route_err_overlap()` (3). Rejections leave the
table unchanged. Limits are 64 routes, 1024 pattern bytes and 8 captures per pattern;
a captured segment may contain at most 256 raw bytes. A longer segment does not
match. Targets with `?` or `#`, or without a leading `/`, do not match; matching
never percent-decodes, so `a%2Fb` remains one raw capture. There are no prefix or
wildcard routes.

Selection occurs only for accepted reads, using the parser's method and target at
read time. `request_route` and `request_captures` retain that selection even if a
caller later changes the request's method or target.

**`405` answers (ADR 0160).** For a request that matched no route,
`request_allowed_methods(&Request) -> bytes` is the value for its `Allow` header.
It lists every method that a route for the same target accepts, each once,
joined by `", "`: exact routes first, then (after `read_dynamic_request`)
dynamic routes, each in table order. It is empty when the request matched, and
when no route has this target; answer `404` then. Matching follows routing's
rules, including the query string. Methods are listed as the routes spell them,
and `HEAD` is not added for `GET`; a route method that is not an RFC 9110 token
(for example empty, or with a comma, space or tab) is never listed. Like the route, it is computed at read time.
The list follows the route patterns, not your resources: `/records/{id}` makes
`/records/abc` list `GET, POST` even if your handler answers `404` for a
non-numeric id. If you reject some captured values, check them before answering
`405`.

`request_captures` returns an
owned list in pattern order; `capture_name` and `capture_value` each return owned
byte copies. Exact `read_typed_request` requests have an empty capture list. Failed
reads carry no request and are never routed.
