# ADR 0098 — A3: sessions, CSRF and passwords (design and slice order)

Status: adopted as the A3 security design (2026-12-07, owner-authorized
unattended session). Each implementing slice still needs its own review. If a
slice finds an obstacle, it amends this ADR rather than silently departing
from it.

## Context

A3 cannot close without authentication, sessions and authorization
(`docs/ai/ROADMAP.md`). The Records app says outright that it has none of
them. ADR 0097 added the randomness and constant-time primitives. This ADR
fixes the overall design before any code, so that each slice can be reviewed
against a stated target. CLAUDE.md §17.3 requires "secure password hashing,
sessions, CSRF protection, secure cookies … role/permission checks, tenant
isolation, rate limiting and audit events", built from proven libraries.

## Decision

### Sessions: server-side, opaque, digest-stored

- A session id is `crypto::token_hex(32)`: 256 bits from `getrandom`.
- The cookie is `__Host-sid=<id>; Path=/; Secure; HttpOnly; SameSite=Lax`,
  with no `Domain` and no `Max-Age` (a browser-session cookie; expiry is
  enforced by the server).
  - The `__Host-` prefix forces `Secure`, `Path=/` and no `Domain`, so a
    sibling subdomain cannot set or shadow the cookie.
  - Chrome and Firefox accept `Secure` and `__Host-` cookies over plain
    `http://localhost`. Safari/WebKit has historically refused them, so
    browser testing on Safari needs TLS. (A secure context is not the same
    thing as accepting `Secure` cookies over HTTP.) Repository tests send
    cookies directly.
- The server stores `sha256(id)`, never the id, in a `sessions` table. The
  table also holds the user id (or none, for an anonymous session), the CSRF
  token, the creation time and the last-seen time. A leaked database then
  does not yield usable cookies. This needs a SHA-256 binding (slice 2).
- Every request with a cookie looks up the digest and enforces an **idle
  expiry** (default 30 minutes) and an **absolute expiry** (default 12
  hours). An expired row is deleted, and the request is treated as having no
  session.
- **Rotation:** login, logout and any privilege change delete the old row
  and issue a new id. This prevents session fixation.
- **Bounded growth.** Cookie-less GETs create anonymous rows, so expired rows
  must not wait to be presented again.
  - Each session creation first deletes expired rows: idle or absolute
    expiry passed, in one bounded `DELETE`.
  - Creation is refused (503) when the table already holds the configured
    maximum of live anonymous sessions (default 10,000), so a crawler cannot
    grow the database without limit. The global cap is itself a
    denial-of-service lever (a crawler can hold it). Slice 5 must not make
    the login form depend on anonymous-session capacity (ADR 0101).
- **Cookies Granite will not accept:** a malformed, repeated or oversized
  `__Host-sid` means no session. A session is never created from a
  client-chosen id.

### CSRF: synchronizer token

- Each session row holds its own `csrf` token (`token_hex(32)`), created with
  the session and rotated with it.
- Every state-changing request (any method other than GET and HEAD) must:
  - carry a form field `csrf`, whose value equals the session's token
    under `crypto::equal`;
  - and, when an `Origin` header is present, have an `Origin` that equals
    the app's configured origin.

  Otherwise the response is 403, and nothing is changed or read beyond the
  session lookup.
- A request with no session gets a 403 for a POST. A GET creates an
  anonymous session so that its forms carry a token.
- **Safe methods are side-effect free.** `SameSite=Lax` still sends the
  cookie on top-level cross-site GET navigations, so GET and HEAD handlers
  must not change application state. Creating an anonymous session is the
  only exception.
- **Non-form requests.** The token is read from the `csrf` form field. A
  future JSON or fetch API must carry the token in a request header (for
  example `X-CSRF-Token`) and is checked the same way. Until then,
  state-changing routes accept only form bodies.
- `SameSite=Lax` is defense in depth, not the control: it does not protect
  same-site subdomains or old browsers.

### Passwords

- Hash with **Argon2id** through OpenSSL's `EVP_KDF` (OpenSSL 3.2 or later;
  the reference host has 3.5). OpenSSL is already Cave's audited dependency
  for `tls`. Use a per-user 16-byte salt from `crypto::random_bytes`. The
  parameters (memory, iterations, lanes) are stored with the hash in a
  PHC-style string, so they can be raised later.
- If the linked OpenSSL lacks Argon2id, the build of a program that uses
  password hashing fails, with a clear message. There is no silent fallback
  to a weaker KDF.
- Verification recomputes the hash and compares with `crypto::equal`.
- **Attempt limits:** failed logins per account and per client address are
  counted in SQLite, with exponential backoff rather than a hard lockout.
  A hard lockout would let an attacker lock out a chosen user. So would a
  per-account backoff alone: the attacker keeps the account's wait at its
  cap (ADR 0103 amendment). The backoff must be keyed by client and account
  together. Attempts on
  an unknown username are counted and delayed exactly like attempts on a
  real one, so the limit responses do not reveal which accounts exist. An
  unknown user and a wrong password give the same response, and the
  unknown-user path still runs one Argon2id hash so that its timing matches.
- Never log passwords, hashes, session ids or CSRF tokens.

### Audit events

Security-relevant events are appended to an audit table, with time, event
kind, user id when known, and a client address. The events are login
success and failure, logout, session rotation, password change, a CSRF or
`Origin` rejection, and an authorization denial. No secrets are stored.
CLAUDE.md §17.3 asks for audit events; this ADR records them as a
requirement for slices 4–6.

### Authorization

- Deny by default. Every route declares whether it is public or needs a
  user. A handler that needs a user resolves session → user → tenant, then
  passes the tenant id as a bound parameter to every query.
  Ownership checks live in SQL `WHERE` clauses, not in post-filtering.
- Tests must show that tenant A can neither read nor modify tenant B's rows
  by id, cursor, filter or JSON route.

## Slice order

1. ✅ `crypto` randomness and constant-time equality (ADR 0097).
2. A `digest` built-in for SHA-256 and HMAC-SHA-256 through OpenSSL
   libcrypto. It is a separate module, so `crypto` keeps linking no library
   (ADR 0097), and only a program that uses `digest` links `-lcrypto`.
3. Granite helpers:
   - the `__Host-sid` cookie policy;
   - reading the session cookie;
   - the CSRF field check;
   - the `Origin` check.
4. ✅ Records: anonymous sessions and CSRF on every POST (ADR 0101). Negative
   tests cover missing, wrong, other-session, cross-origin and expired cases.
   Audit events start in slice 5.
5. ✅ Passwords (ADR 0102) and login/logout with attempt limits, rotation
   and audit events (ADR 0103).
6. ✅ Users as tenants in Records, with isolation tests (ADR 0104). Tenants
   with several members and roles move to the SaaS starter (A4).

## Review amendments

The review of `1989f5e`, which approved it, raised these design points:
- unbounded growth of anonymous sessions;
- the Safari caveat for `Secure` cookies on localhost;
- the side-effect-free rule for GET and HEAD;
- a header token for non-form requests;
- lockout as a denial-of-service vector, and enumeration through rate
  limiting;
- the missing audit events.

They are folded into the sections above before slice 4 builds on them.

## Alternatives considered

- **Signed, stateless session cookies (HMAC).** Rejected as the primary
  design: they cannot be revoked on logout without server state, and any
  key compromise affects every session. A signed cookie may still carry
  non-secret preferences later.
- **Double-submit CSRF cookie.** Rejected: it is weaker than a server-side
  synchronizer token when a sibling subdomain can write cookies.
  `__Host-` reduces that risk but does not remove it.
- **libsodium for Argon2id.** Rejected for now: it is not installed on the
  reference host, and it would add a second crypto dependency where OpenSSL
  is already used.
- **bcrypt or PBKDF2.** Rejected as defaults: Argon2id is the
  OWASP-recommended choice and is available.

## Consequences and limits

- Sessions are bound to one SQLite file, so a single process or a shared
  database is required. Multi-node session storage is out of scope.
- Loopback development relies on browsers treating localhost as secure.
  Test clients in this repository send cookies directly.
- These controls address web-application threats only. They provide no OS
  isolation and no capability enforcement (A5).
