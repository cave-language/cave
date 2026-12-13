# ADR 0045 — Cave Fetch: opt-in redirects for GET

Status: adopted. Builds on ADR 0044 (Cave Fetch and the `http` transport),
ADR 0043 (Quarry native-link), and the constitution's rule that a package is
native Cave with foreign bindings behind narrow `std` interfaces. Scope: an
**opt-in** GET redirect-follower. The shipped `get`/`get_with_headers` are
unchanged; POST redirects are deferred.

## Context

The transport never follows redirects (`CURLOPT_FOLLOWLOCATION` is off), so a 3xx
comes back as an ordinary response. That is the right default — redirect policy is
a place where safety matters (open redirects to other origins, redirect loops,
and unbounded time), and libcurl's own follower would resolve `Location` and could
cross origins. We want a follower whose **policy is explicit and lives in Cave**,
with only the URL-resolution primitives in `std`.

## Decision

A new opt-in function follows redirects for GET:

```cave
pub fn get_redirecting(url: &str, headers: &[bytes], opts: &Options, max_hops: i32)
    -> Result<Exchange, FetchError>
```

- **Opt-in; `get`/`get_with_headers` unchanged.** Those still return the original
  3xx. `get_redirecting` follows, returning an `Exchange` whose headers and body
  are **only the final response's** (each hop is a fresh request; nothing is
  accumulated).
- **HTTP(S) only (transport-enforced).** The scheme allowlist is enforced in the
  shared `std/http` transport, not per call: `cave_http_perform` parses the URL
  and rejects anything but `http`/`https` (and any unparseable URL) **before any
  network I/O**, so *every* entry point — `get`, `post`, `get_with_headers`,
  `post_with_headers`, and `get_redirecting` — has the same boundary and Fetch can
  never drive libcurl into FTP/file/etc. A rejected URL is an **invalid request**:
  `Err(BadRequest)` (for the redirect follower, its starting URL).
- **Same-origin only.** A redirect is followed only when the resolved target has
  the **same origin** (scheme + host + port) as the URL that produced it. A
  cross-origin `Location` is **not followed and no request is made to the target**;
  the 3xx is returned to the caller. A **scheme change is a different origin**, so
  it is declined the same way — including an **HTTPS→HTTP downgrade** (different
  scheme and default port): the HTTP target is never contacted. Because the start
  is HTTP(S) and every followed hop is same-origin, every hop stays HTTP(S).

**Invalid starting URL vs. a declined redirect.** These are deliberately
different outcomes. An invalid starting URL (non-HTTP(S) or unparseable) is a
caller mistake: `Err(BadRequest)`, nothing sent. A redirect the policy declines —
a cross-origin or scheme-changing `Location`, a missing or unresolvable
`Location`, or one past the hop limit — is not an error: the chain stops and
returns `Ok` with the current **3xx** response, and the declined target is never
contacted. So a caller distinguishes "I gave a bad URL" (`Err(BadRequest)`) from
"the server tried to send me somewhere the policy won't go" (`Ok` with a 3xx).
- **Relative `Location` resolved.** A relative `Location` (`/path`, `path`,
  `//host/…`) is resolved against the current URL (RFC 3986), via `std`.
- **Bounded hops.** At most `max_hops` redirects are followed; reaching the limit
  (including a loop) stops and returns the current 3xx. `max_hops` of 0 follows
  nothing.
- **One timeout budget for the whole chain.** `opts.timeout_ms` is the budget for
  the entire chain, not per hop: Cave measures elapsed time (a monotonic `std`
  clock) and passes each hop the remaining budget as its transport timeout;
  exhausting it is `Timeout`. `0` means no budget.
- **Stops gracefully.** A 3xx with no `Location`, or an unresolvable/overlong
  `Location`, returns the 3xx rather than erroring.

### Policy in Cave, capability in `std`

The loop, the hop count, the same-origin comparison, and the budget arithmetic are
in the package (Cave). The two capabilities `std` lacked are narrow additions to
the `http` module, implemented with libcurl's URL API (already linked when `http`
is used) and a monotonic clock:

```cave
pub extern "C" fn url_resolve(base: &bytes, location: &bytes, out: &mut bytes) -> i64
pub extern "C" fn url_origin(url: &bytes, out: &mut bytes) -> i64
pub extern "C" fn now_ms() -> i64
```

`url_resolve` joins a (possibly relative) `Location` onto a base URL;
`url_origin` yields `scheme://host:port` (default port filled in) so Cave compares
two origins by bytes; `now_ms` is a monotonic clock for the chain budget.

## Consequences

Verified with the local-server Quarry consumer: a relative redirect is resolved
and followed to the final 200 (the result is the final response — correct body,
no `Location` header); a self-redirect loop stops at the hop limit and returns the
302; a cross-origin redirect is blocked, returns the 302, and the destination
server receives **no** request; and a chain whose per-hop delays exceed the total
budget returns `Timeout`. Plain `get` still returns the 3xx unfollowed. The scheme
boundary is pinned: a non-HTTP(S) starting URL (`ftp://…`) returns `BadRequest`
with no request made, and an HTTPS→HTTP downgrade is declined (the 302 is
returned) with the HTTP destination receiving no request. The transport-level
allowlist is verified for **all four** plain/header entry points too — each
rejects a non-HTTP(S) URL with `BadRequest` before any I/O.

## Deferred

POST (and other non-GET) redirects, until the method-change and body-replay rules
(e.g. 303 → GET, 307/308 preserving method and body) are specified; redirect
history; and configurable per-origin or cookie-aware policies.
