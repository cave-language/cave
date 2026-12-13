# ADR 0101 — A3: anonymous sessions and CSRF in Records

Status: adopted (slice 4 of ADR 0098; self-approved under the owner's
2026-12-07 delegation, subject to independent review).

## Context

ADR 0098 fixes the design for sessions, CSRF and passwords. ADR 0097
(`crypto`), ADR 0099 (`digest`) and ADR 0100 (the Granite helpers) supply the
primitives. Before this slice, the Records example app had no sessions and no
CSRF protection: any page on any origin could make a browser that can reach the
loopback server create, change or delete records.

## Decision

### Storage

A `sessions` table, created beside `records` and checked at startup in the same
way: any other definition is refused.

```sql
sessions (id_hash TEXT PRIMARY KEY NOT NULL CHECK(length(id_hash) = 64),
          csrf TEXT NOT NULL CHECK(length(csrf) = 64),
          created INTEGER NOT NULL, seen INTEGER NOT NULL)
```

- The session id is `crypto::token_hex(32)`: 256 bits from the OS. Only
  `digest::sha256(id)` in lowercase hex is stored, so a copy of the database
  yields no usable cookie.
- The CSRF token is a second, independent `token_hex(32)`.
- `created` and `seen` are Unix seconds taken from SQLite
  (`strftime('%s','now')`). The application never reads the clock itself.

### Lifetime

- **Idle expiry:** 30 minutes. **Absolute expiry:** 12 hours.
- The lookup's `SELECT` excludes expired rows itself, so an expired session is
  never accepted, even when deleting it fails.
- When a request presents an expired id, that row is deleted (best effort).
- A hit refreshes `seen` (best effort). A failed write, for example on a full
  disk, only shortens the session's life. It does not fail the read, so
  read-only pages stay available.
- Before creating a session, every expired row is deleted in one statement.
  Creation is refused with 503 when 10,000 live sessions remain. An existing
  session keeps working at the cap.

### Which requests touch sessions

- **Cookie.** `request_session_cookie` classifies the raw `Cookie` header:
  - a well-formed `__Host-sid` naming a live row gives a session;
  - a malformed, repeated, unknown or expired one gives none.

  A client-chosen id never becomes a session. Ids are only minted by the
  server, and only an id with a live row is accepted.
- **Pages that create a session.** The pages with a POST form create one
  lazily when the request has none:
  - the list (including filter and cursor views);
  - the edit page;
  - the delete page.

  The response then carries `Set-Cookie: __Host-sid=<id>; Path=/; Secure;
  HttpOnly; SameSite=Lax`. No other response sets a cookie: JSON, record
  pages and errors don't. If such a page then fails (404 for a missing
  record, 500 for a storage error), the session it created is deleted (best
  effort) and no cookie is sent.
- **Forms.** Every POST form carries `<input type="hidden" name="csrf"
  value="<token>">`. The token is 64 hex characters, so it needs no escaping.

### The CSRF gate

Create (`POST /records`), update (`POST /records/<id>`) and delete
(`POST /records/<id>/delete`) all require:

1. a live session;
2. an `Origin` that is absent, or exactly `http://127.0.0.1:<port>` or
   `http://localhost:<port>`, where `<port>` is the port actually bound.
   `null`, any other origin and a repeated `Origin` are refused;
3. a `csrf` form field equal to the session's token under `crypto::equal`.

Anything else gets 403, and nothing changes. Order of checks for create and
update:
- body size (413), media type (415), and form decoding and field validation
  (400, 422) come first. They read no application state;
- then the CSRF gate (403);
- only then is the record read or written, so 404 comes after the gate.

The `csrf` field is accepted only in submissions, never in the GET filter
form. A repeated `csrf` field is a malformed form (400).

The delete form carries only the `csrf` field. Its body must be exactly one
valid form field and needs no `Content-Type`, as before.

### Not in this slice

- **Audit events** (ADR 0098) begin with slice 5, where there is a user to
  attribute them to. CSRF and `Origin` rejections are recorded then.
- **Login, rotation and logout** belong to slice 5.

## The anonymous-session cap (review finding F5 on e31ced8)

A global cap is a denial-of-service lever. A crawler can hold 10,000 live
anonymous sessions by refreshing each one within 30 minutes. New visitors then
get 503 and so no CSRF token. Bounded storage is mandatory, and Records is a
loopback example with no login form, so the cap stays for this slice and the
limitation is documented here. Slice 5 must remove the dependency of the login
form on anonymous-session capacity before it ships, by one of these:

- a stateless pre-session CSRF token, HMAC-SHA-256 over a pre-session id with
  a server key, which needs no row until login;
- a per-client quota;
- evicting the least recently seen anonymous rows (never authenticated ones).

ADR 0098 is amended to record this.

## Alternatives considered

- **Create a session on every GET.** Rejected: JSON and record pages need no
  token, and creating rows for them would only feed the cap.
- **Gate before validating the form.** Rejected as unnecessary: decoding the
  body reads no application state, and a 400 or 422 reveals nothing about the
  session. A forged request never reaches storage either way.
- **Trust `Referer` when `Origin` is absent.** Rejected: the synchronizer
  token is the primary control, and `Origin` is defense in depth (ADR 0098).

## Verification

- `records_sessions_and_csrf` (crates/cave-cli/tests/records_app.rs):
  - the cookie attributes;
  - lazy creation: JSON creates no session, and the same cookie renders the
    same token;
  - storage: only the SHA-256 is stored (checked against `sha256sum` when
    available) and never the raw id;
  - two independent sessions;
  - fourteen rejected shapes for create, update and delete, each giving 403
    with no change:
    - no cookie;
    - a missing, wrong, other-session, truncated, uppercase or empty token;
    - an evil, `null`, wrong-port or repeated `Origin`;
    - an uppercase, client-chosen or repeated cookie;
  - a repeated `csrf` field gives 400;
  - accepted with an absent Origin and with either own origin;
  - idle expiry (aged by SQL): 403, the row is removed, and the next GET
    issues a new id;
  - absolute expiry;
  - the cap: 503 with no cookie, while an existing session still works; the
    expired rows are swept on the next creation.
- Every other Records test now runs through a session-aware client. It takes
  the cookie and token from a first `GET /records` and sends them with each
  request. `records_db_write_limit_is_500` creates its session before the
  file-size limit, because creating a session is itself a write.

## Amendment: review of 462f3dd

An independent review approved 462f3dd with low-severity findings. Fixed:

- **Error pages set the cookie.** A 404 from `GET /records/<id>/edit` or
  `/delete` carried `Set-Cookie` and left a session row, contrary to the text
  above. Handlers now mark the page as rendered. `respond_to` sets the cookie
  only then, and otherwise deletes the row it created.
- **Untested claims.** These mutants all survived before and are now caught
  by `records_sessions_and_csrf`:
  - the cap off by one: the test now seeds exactly 10,000 live rows (503),
    then 9,999 (one more is admitted);
  - the lookup's own expiry clauses: a trigger makes the `DELETE` fail, and
    the expired session is still refused;
  - the `seen` refresh;
  - the no-session guard: a cookie-less POST with an empty `csrf=`;
  - a cookie on a 404 page.

Noted for slice 5:

- A storage error during the session lookup returns an HTML 500, even on a
  JSON route.
- Cookies are not isolated by port. Any other service on 127.0.0.1 receives
  `__Host-sid` and could set one. That is harmless for anonymous sessions,
  which have no privilege, but login must rotate the id (ADR 0098) and must
  never adopt a presented one.

## Superseded in part by ADR 0103

The 503 rule at the cap is replaced. At 10,000 live sessions, the least
recently seen anonymous sessions are evicted, and 503 is given only when every
live session is signed in. The sign-in form therefore no longer depends on
anonymous-session capacity. The `sessions` table gains `user_id`, and a table
with this ADR's definition is replaced at startup.

