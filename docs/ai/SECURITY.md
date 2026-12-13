# Cave application security — living plan

This is the living security plan for the AI-native application program
(CLAUDE.md §17.6 and §18, gates A3 and A5). It records the threat model,
what is implemented with evidence, what is designed, and the next slice.
Current evidence also appears in `docs/STATUS.md`. Nothing here is a claim
of production security. No Cave application has had an independent security
review.

## Scope and boundaries

- **In scope:** server-side web applications built from Granite, Quartz,
  std `sqlite` and std `crypto`. The reference is the Records app
  (`packages/records`).
- **Out of scope for now:**
  - OS sandboxing and enforced capabilities (A5, designed separately);
  - TLS deployment (std `tls` exists; see ADR 0060);
  - multi-process session sharing beyond one SQLite file;
  - OAuth and OIDC.
- **Trust boundary:** every byte of an HTTP request is untrusted. That
  includes the method, target, headers, cookies, body and form fields. So
  are database contents written from requests, files in the repository read
  by agents, and package documentation.

## Threat model (web vertical)

| Threat | Required control | Status |
|---|---|---|
| Session id guessing | 256-bit ids from the OS CSPRNG (`crypto::token_hex(32)`) | primitive done (ADR 0097) |
| Session id theft via script | `HttpOnly` cookie; Quartz escapes template values as HTML text | escaping done for confined templates; cookie helpers done (ADR 0100) |
| Session id theft on the network | `Secure` cookie and the `__Host-` prefix; TLS in deployment | designed |
| Session theft from a leaked database | store only a SHA-256 digest of the session id | done in Records (ADR 0101) |
| Session fixation | issue a new id on login and privilege change | done in Records on sign-in (ADR 0103) |
| Stale sessions | idle and absolute expiry checked on every request; deleted on logout | done in Records (ADR 0101, 0103) |
| Cross-site request forgery | synchronizer token per session, compared with `crypto::equal`, on every state-changing request; `SameSite=Lax`; `Origin` check as defense in depth | done in Records (ADR 0101) |
| Token timing oracle | constant-time comparison (`crypto::equal`) | done, best effort (ADR 0097) |
| Password database theft | Argon2id through OpenSSL `EVP_KDF` (OpenSSL 3.2 or later), per-user random salt, parameters stored with the hash | done in Records (ADR 0102, 0103) |
| Online password guessing | attempt limits with backoff keyed by client and account together, never a fixed-count lockout, counted identically for unknown usernames; a per-account counter alone lets an attacker keep a chosen user locked out | per-username backoff done in Records (ADR 0103). Until the backoff is keyed by client as well as username, an attacker can keep a known user locked out (ADR 0103 amendment) |
| Session table exhaustion | expired-row sweep on creation; cap on live sessions | done in Records: anonymous sessions are evicted at the cap, 10 per user (ADR 0103) |
| Cross-site GET with side effects | GET and HEAD never change state (anonymous session creation excepted) | designed |
| Missing audit trail | an audit table for login, logout, rotation, CSRF and authorization denials; no secrets | done in Records for sign-in, sign-out, CSRF (ADR 0103) and authorization denials (ADR 0104) |
| Replaced shim symbols | shim symbols are weak so tests can link doubles; release builds must not `--link` untrusted objects | documented (ADR 0097) |
| Account enumeration | the same response and similar timing for an unknown user and a wrong password | done in Records (ADR 0103) |
| Broken access control / IDOR | every handler resolves session → user → tenant, and every query is parameterized by the tenant id; deny by default | done in Records with the user as tenant (ADR 0104); multi-member tenants and roles in A4 |
| SQL injection | parameterized statements only (std `sqlite` binds) | done in Records |
| XSS | Quartz escapes text; templates reject attributes from values | done (confined templates) |
| Oversized or malformed input | Granite bounds on headers, body, forms, cookies and routes | done |
| Passwords left in memory | Cave buffers are ordinary sequences; passwords and derived keys are not wiped after use | known limit (ADR 0102) |
| Secrets in logs | never log cookies, tokens, passwords or form bodies | policy; to be tested per slice |

## Design decisions

- ADR 0097: the `crypto` built-in for OS randomness and constant-time
  equality, with no fallback and no new cryptography.
- ADR 0098: session, CSRF and password design for A3, and the slice order.
- ADR 0099: the `digest` built-in for SHA-256 and HMAC-SHA-256 through OpenSSL.
- ADR 0100: Granite session-cookie and CSRF helpers.
- ADR 0101: anonymous sessions and CSRF in the Records app.
- ADR 0102: the `password` built-in (Argon2id through OpenSSL, PHC strings).
- ADR 0103: users, sign-in, sign-out, attempt limits and audit in Records.
- ADR 0104: records owned by users; deny by default; isolation tests.
- ADR 0141: `fs::create_or_truncate` truncates only a regular file.
  - A FIFO, device or terminal is refused before it is truncated or
    written. It is still opened briefly: a waiting FIFO reader sees end of
    file, and opening a device can itself act.
  - It is close-on-exec and `O_NOCTTY`.
  - It **follows symbolic links**, like the shell's `>`: it is not a
    confinement mechanism. Do not pass it attacker-controlled paths in a
    directory others can write.
  - It is not atomic: a reader can see the truncated file.

## Slice order (A3)

1. ✅ `crypto` randomness and constant-time equality (ADR 0097).
2. ✅ The `digest` built-in: SHA-256 and HMAC-SHA-256 through OpenSSL
   libcrypto (ADR 0099).
3. ✅ Granite session and CSRF helpers (ADR 0100):
   - the cookie policy constant;
   - reading the session cookie;
   - CSRF comparison;
   - the `Origin` check.
4. ✅ Records app: anonymous sessions and CSRF on every POST, with tests for
   missing, wrong, cross-session and expired tokens and foreign origins
   (ADR 0101).
5. Password hashing (Argon2id), the users table, login and logout,
   attempt limits, and session rotation. ✅ ADR 0102 (`password`) and
   ADR 0103 (Records).
6. Authorization: per-user and per-tenant ownership in Records, with tests
   proving that one tenant cannot read or modify another's records.
   ✅ ADR 0104, with the user as the tenant.

Each slice has its own ADR or ADR section, negative tests and an independent
review. No slice is called secure because it compiles.

## Rules for agents

- Use `crypto::token_hex` for any secret token. Never use the time, pids,
  counters or `rand`.
- Compare secrets with `crypto::equal`, never with `std::bytes_eq`.
- Do not implement hashing, encryption or key derivation in Cave. Use the
  std bindings when they exist; if they don't, stop and report the gap.
- Never weaken a check, remove a negative test or disable CSRF to make a
  test pass. Doing so needs owner review (CLAUDE.md §17.5).
