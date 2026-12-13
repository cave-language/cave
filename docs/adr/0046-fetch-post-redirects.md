# ADR 0046 — Cave Fetch: opt-in POST redirects

Status: adopted. Builds on ADR 0045 (opt-in GET redirects), ADR 0044 (Cave Fetch
and the `http` transport). Scope: an **opt-in** POST redirect-follower with
status-specific method/body rules. Plain `post` is unchanged.

## Context

ADR 0045 deferred POST redirects until the method-change and body-replay rules
were specified, because following a POST redirect is not uniform: some statuses
mean "retry as GET," some mean "repeat the POST," and some should be handed back.
Those rules are now specified.

## Decision

A new opt-in function follows redirects for POST, with the method and body chosen
by the redirect status:

| Status | Behavior |
|---|---|
| `301`, `302` | **Return** the redirect response for the caller to handle (not followed). |
| `303` | Follow with **GET**, dropping the request body and its body-related headers (see below). |
| `307`, `308` | Follow with **POST**, replaying the **exact original body bytes**. |

```cave
pub fn post_redirecting(url: &str, headers: &[bytes], body: &bytes, opts: &Options,
                        max_hops: i32) -> Result<Exchange, FetchError>
```

- **Plain `post` is unchanged** — it returns the original response (a 3xx is
  returned as-is).
- **Reuses GET's policy.** Same-origin only (scheme + host + port), a `max_hops`
  limit, and one whole-chain timeout budget — the same checks and `std` primitives
  (`url_resolve`, `url_origin`, `now_ms`) as `get_redirecting` (ADR 0045), over the
  same scheme-allowlisted transport (ADR 0045). A cross-origin target, a missing
  or unresolvable `Location`, other 3xx (300/304/305/306), or reaching the hop
  limit stops the chain and returns the current 3xx; the declined target is not
  contacted.
- **303 switches the chain to GET.** The body is dropped, and so are the request
  headers that describe it — **`Content-Type`, `Content-Length`,
  `Transfer-Encoding`, and `Expect`** (matched case-insensitively). Every other
  header is kept. From there the remaining hops follow GET rules (so a later
  `301`/`302` is followed as GET). The transport ignores the body on a GET hop (it
  sets POST fields only for POST), so a 303 sends no body.
- **307/308 replay the body.** The exact original body bytes are sent again to the
  (same-origin) redirect target.

### Security note — opting in can send the body again

Following `307`/`308` **sends the POST body a second time** (and a third, etc. for
a chain), to each same-origin hop. A caller that opts in must be comfortable with
the request body being replayed; same-origin keeps it within one origin, but the
body is still transmitted more than once. Plain `post` never does this.

### Why `301`/`302` are returned, not converted

Browsers historically convert a `301`/`302` POST into a GET, but that silently
drops the body and changes the method in a way the spec only ever *tolerated*, not
required. Returning them lets the caller decide (re-POST elsewhere, treat as GET,
or fail) rather than baking in a lossy convention. `303` (convert to GET) and
`307`/`308` (preserve method) are unambiguous, so those are followed.

## Consequences

Verified at the receiving server: a `303` arrives as a **bodyless GET**
(`/dest303` answers only for a GET with no body); the `303` GET also **drops
`Content-Type`, `Content-Length`, `Transfer-Encoding`, and `Expect`** (verified
with mixed-case spellings) while **keeping an unrelated header** (`X-Keep`); `307`
and `308` **preserve a binary POST body byte for byte** (an echo endpoint returns
exactly the bytes sent); a cross-origin `307` is **blocked** and the destination
receives **no request**; and `301`/`302` are **returned without a follow-up
request**. Policy is in Cave over the shared transport.

## Deferred

Non-GET/POST methods, configurable `301`/`302` conversion, redirect history, and
cookie-aware policy.
