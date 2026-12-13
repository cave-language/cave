# ADR 0100 — A3: Granite session-cookie and CSRF helpers

Status: adopted (2026-12-07, owner-authorized unattended session). This is
slice 3 of ADR 0098.

## Context

ADR 0098 fixes the session and CSRF design:
- an opaque 256-bit id in a `__Host-sid` cookie;
- a synchronizer CSRF token per session;
- an `Origin` check as defense in depth.

Every Granite application would otherwise repeat the same parsing,
validation and comparison code. That code is security-relevant and easy to
get subtly wrong: adopting a client-chosen id, comparing with an early exit,
or accepting a repeated cookie or field. Granite already parses `Cookie`
headers and serializes `Set-Cookie` without default attributes. ADR 0097
provides `crypto::token_hex` and `crypto::equal`.

## Decision

Add helpers to `packages/granite/src/granite.cave`. They are pure and
stateless: Granite stores no sessions.

| Helper | Contract |
|---|---|
| `session_cookie_name()` | `__Host-sid` |
| `session_cookie_attributes()` | `Path=/; Secure; HttpOnly; SameSite=Lax` |
| `session_token_chars()` | 64 |
| `is_session_token(&bytes)` | Exactly 64 characters, each `0-9` or `a-f`. |
| `session_cookie_in_header(&bytes)` / `request_session_cookie(&Request)` | `Absent`, `Present(id)` or `Invalid`, classified from the raw `Cookie` field value. Every `;`-separated segment whose trimmed name is exactly `__Host-sid` counts, whatever the other segments hold and however many there are. `Invalid` covers a repeated `__Host-sid` and a malformed value, including uppercase hex, the wrong length and an empty value. The name match is exact and case-sensitive: `__host-sid` is a different cookie. |
| `session_cookie_in(&[Cookie])` | The same classification over already-parsed cookies. `parse_cookies` keeps at most `max_cookies()` pairs and drops malformed ones, so a repeat can hide there; prefer the header form. |
| `set_session_cookie(&mut Response, &str)` | Adds the cookie with the fixed attributes. A malformed id marks the response `rejected_cookie()`, so an attribute-injection value such as `abc; Domain=…` can never be sent. |
| `clear_session_cookie(&mut Response)` | An empty value with the same attributes plus `Max-Age=0`. |
| `csrf_field_name()` | `csrf` |
| `csrf_matches(&Form, &bytes)` | True only if `expected` is a well-formed token, and the form has exactly one `csrf` field equal to it under `crypto::equal`. An empty or malformed server-side token never matches. |
| `origin_value_allowed(HeaderLookup, &str)` / `origin_allowed(&Request, &str)` | `Absent` → true. `One(v)` → `v == allowed`, byte-exact, and `allowed` not empty. `null` (an opaque origin) is always refused, even when `allowed` is `null`. `Repeated` → false. |

`Origin` is accepted when absent, because non-browser clients and some
same-origin navigations send none. The CSRF token is the control, and the
`Origin` check only adds rejections. Comparing `Origin` byte-exactly means
that a configured origin must be written as browsers serialize it: lowercase
scheme and host, no default port, no trailing slash.

## Alternatives considered

- **A session store inside Granite.** Rejected: it would tie Granite to
  SQLite and to one schema. The application owns storage. ADR 0098 slice 4
  puts it in Records first.
- **Case-insensitive origin comparison.** Rejected: browsers send the
  serialized origin, so exact comparison is simpler and stricter.

## Verification

`crates/cave-cli/tests/granite_session.rs`:
- `session_helpers_classify_compare_and_serialize` runs a pure Cave program
  with 30 numbered cases. They cover:
  - cookie classification: absent, present, repeated, uppercase, short,
    long, empty, wrong case, wrong name;
  - CSRF: match, mismatch, missing, empty expected, malformed expected, short
    token, repeated field;
  - `Origin`: absent, repeated, exact, other, `null`, empty, trailing slash;
  - `Set-Cookie`: a valid id, clearing, an attribute-injection id refused, a
    fresh `crypto::token_hex(32)` accepted.

  A mutant in which `csrf_matches` always returns true fails it (exit 21).
- `session_helpers_on_real_requests` sends eight loopback requests:
  - it checks the request-level classification and `Origin` decisions,
    including a repeated `Cookie` field and a repeated `Origin`;
  - each response's single `Set-Cookie` line must be exactly
    `__Host-sid=<64 hex>; Path=/; Secure; HttpOnly; SameSite=Lax`;
  - all eight issued ids must be distinct.

## Amendment: review of e31ced8

An independent review approved e31ced8 with low-severity findings. Fixed:

- **Classification from the raw header.** `request_session_cookie` used
  `parse_cookies`, which keeps at most 64 pairs and silently drops malformed
  ones. So a second `__Host-sid` after 63 other cookies, or one with a
  malformed value, was hidden and the first was returned as `Present`. The new
  `session_cookie_in_header` scans every segment of the raw field. The tests
  cover a session cookie after 64 others (`Present`), a repeat after 63 others
  and a malformed repeat (both `Invalid`), and surrounding whitespace.
- **`null` origins.** "An empty `allowed` never matches, so `null` never
  matches" did not follow: `allowed == "null"` accepted `Origin: null`. It is
  now refused explicitly and tested.
- **Token-alphabet boundaries.** The tests now check that `/`, `:`, `` ` ``,
  `g`, `@` and `G` are rejected and `0`, `9`, `a`, `f` accepted. Widening the
  `0`–`9` range to start at `/` is caught (case 55).

Not changed:

- **Session fixation (finding F6).** `set_session_cookie` still accepts any
  well-formed id. The application must never adopt an id the client chose: it
  mints ids itself with `crypto::token_hex(32)` and only accepts ids that have
  a live server-side row. Records (ADR 0101) does both.
- **Anonymous-session cap (finding F5).** This is a design point for ADR 0098;
  see ADR 0101.

