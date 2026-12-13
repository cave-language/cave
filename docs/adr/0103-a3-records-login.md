# ADR 0103 — A3: users, sign-in and sign-out in Records

Status: adopted (second half of slice 5 of ADR 0098; self-approved under the
owner's 2026-12-07 delegation, subject to independent review).

## Context

ADR 0098 designs passwords, sign-in, rotation, attempt limits and audit
events. ADR 0101 added anonymous sessions and CSRF to Records, and ADR 0102 the
`password` built-in. ADR 0101 also recorded that its global 503 cap is a
denial-of-service lever, and that sign-in must not depend on it.

## Decision

### Storage

Four tables, each checked at startup like `records`:

```sql
sessions (id_hash TEXT PRIMARY KEY NOT NULL CHECK(length(id_hash) = 64),
          csrf TEXT NOT NULL CHECK(length(csrf) = 64),
          created INTEGER NOT NULL, seen INTEGER NOT NULL, user_id INTEGER)
users (id INTEGER PRIMARY KEY,
       username TEXT NOT NULL UNIQUE CHECK(length(username) BETWEEN 1 AND 64),
       pw_hash TEXT NOT NULL, created INTEGER NOT NULL)
login_failures (username TEXT PRIMARY KEY NOT NULL,
                failures INTEGER NOT NULL, last INTEGER NOT NULL)
audit (id INTEGER PRIMARY KEY, at INTEGER NOT NULL, event TEXT NOT NULL,
       user_id INTEGER, username TEXT)
```

- **Migration.** A `sessions` table with exactly the ADR 0101 definition (no
  `user_id`) holds only anonymous sessions. It is dropped and recreated at
  startup, which ends those sessions. Any other definition is refused, as
  before.

### Users

- `records adduser <db> <username>` adds a user. The password is the first
  line of standard input: 1–1,024 bytes, with a trailing CR LF or LF dropped.
  It is stored only as `password::hash`. The command writes nothing to stdout
  and records a `user_added` event.
  - Exit 2 for a bad username or password.
  - Exit 1 for an existing username or a storage error.
- Usernames are 1–64 bytes of `a-z 0-9 _ . -`. The narrow alphabet avoids
  Unicode normalization and confusable-name questions, and needs no escaping
  in logs. Applications that need richer names should decide normalization
  in their own ADR.
- There is no web registration: Records is a loopback example, and
  registration flows (verification, enumeration on duplicate names) belong to
  the SaaS starter.

### Sign-in: `POST /login`

The checks, in order:

1. size (413), media type (415), and a form of exactly `username`,
   `password` and `csrf` (400);
2. the CSRF gate of ADR 0101 (403);
3. username and password shape (422);
4. **backoff**: if the username has *f* ≥ 5 recorded failures and fewer than
   2^(*f*−5) seconds (at most 900) have passed since the last one, the answer
   is 429 with `Retry-After`. Nothing is hashed, and the attempt is not
   counted;
5. exactly **one Argon2id verify**: against the user's hash, or, for an
   unknown username, against a fixed dummy hash with the default parameters.
   An unknown user therefore takes about as long as a wrong password, and
   gets the same 401 body.

**On failure**, the username's count goes up, for real and unknown usernames
alike, so the backoff does not reveal which names exist. `login_failures` is
swept of rows idle for a day and holds at most 10,000 rows, evicting the
oldest.

**On success:**
- the count is cleared;
- the current session row is deleted, and a new session is created for the
  user, with a new id and a new CSRF token (rotation, which prevents fixation);
- 303 to `/records` with the new cookie;
- the hash is replaced with a fresh one if `password::needs_rehash` says so.

There is no lockout that a fixed number of failures makes permanent
(ADR 0098), but the backoff is per username only. **This still lets an
attacker keep a chosen user locked out** (see the review amendment below).

### Sign-out: `POST /logout`

The body is exactly one `csrf` field, and the CSRF gate applies. The session
row is deleted, the cookie is cleared (`Max-Age=0`), and the answer is 303 to
`/login`. `GET /login` shows the sign-in form, or who is signed in together
with a sign-out form.

### Session capacity (replaces ADR 0101's 503 rule)

- At the 10,000 live-session cap, a new session evicts the least recently seen
  **anonymous** sessions to make room. Only when every live session is signed
  in is creation refused with 503.
- Signed-in sessions are bounded per user: at most 10, and signing in again
  evicts the user's oldest.
- So a crawler can no longer lock out visitors. It can only shorten the life
  of other anonymous sessions: a visitor whose anonymous session is evicted
  between loading a form and submitting it gets 403 and must reload. Signed-in
  sessions cannot be evicted by anonymous traffic.

### Audit events

Events are appended to `audit`, which keeps the newest 100,000 rows:
- `user_added`, `login_ok` (with user id and username);
- `login_fail` and `login_throttled` (with the submitted username);
- `logout` (with user id);
- `csrf_reject` (with the user id of a signed-in session).

No password, hash, session id or token is recorded. Audit writes are best
effort and never fail a request.

## Not in this slice

- **Authorization.** Records are still shared by every visitor; per-user and
  per-tenant ownership is slice 6.
- **Per-client limits.** Granite does not yet expose the peer address, and
  Records binds loopback only, so a per-address counter would be one global
  counter. It is deferred until `net` reports peer addresses.
- **Password change and reset.**

## Alternatives considered

- **A hard lockout after N failures.** Rejected by ADR 0098: it lets anyone
  lock out a chosen user.
- **Skipping the hash for unknown usernames.** Rejected: the response time
  would reveal which names exist.
- **Keeping ADR 0101's 503 at the cap.** Rejected, per the review: a crawler
  could hold the cap and lock out everyone, including from the sign-in form.
- **Stateless pre-session CSRF tokens (HMAC).** Not needed once anonymous
  sessions are evictable. They remain an option if eviction proves too
  aggressive in practice.
- **Web registration.** Deferred, as above.

## Verification

- `records_login_logout_throttling_and_audit`:
  - **adduser:** success, including a UTF-8 password with CR LF and a
    1,024-byte password; a duplicate exits 1; seven bad inputs exit 2; hashes
    are the default PHC form, and the password never appears.
  - **Credentials:** a wrong password and an unknown user give the same 401
    body. A coarse timing check confirms the unknown user still pays for a
    verify; it fails if the dummy hash is malformed.
  - **Login form:** 403 without a session, with a wrong token or with a
    foreign Origin; 400 for missing, extra or repeated fields; 422 for a bad
    username or empty password. None of these is counted as a failed attempt.
  - **Success:** 303 to `/records` with a rotated cookie. The old session is
    gone (its token gets 403), and `/login` shows "Signed in as alice". UTF-8
    and 1,024-byte passwords also sign in.
  - **Logout:** 403 without a token. Then 303 to `/login`, the exact clearing
    cookie, and the session row deleted; reusing the cookie gets 403.
    `GET /logout` is 405.
  - **Backoff:** five failures are each answered with 401. At ten failures the
    answer is 429 with a `Retry-After` of about 32 seconds, for a real and an
    unknown username alike. The wait is capped at 900 seconds. After the wait,
    the right password succeeds and clears the count.
  - **Per-user cap:** 10 sessions.
  - **Audit:** the expected events, and no secrets.
  - **Rehash:** a user stored with the reference vector's parameters is
    rehashed to the defaults on sign-in, and signs in again afterwards.
- `records_migrates_adr_0101_sessions_table`: an ADR 0101 table is replaced
  and its sessions end; `sessions (x)` is still refused.
- `records_sessions_and_csrf`, updated:
  - at exactly 10,000 live anonymous rows, a new session evicts one of the
    least recently seen, and the client's own session survives;
  - with every row signed in, the answer is 503 with no cookie;
  - expired rows are swept.

## Amendment: review of ad4edda

The review approved. It found two weaknesses in the throttle, and corrected a
claim this ADR had made.

**F1 (medium): a chosen user can be kept locked out.**
- **Cause:** the backoff is keyed by username alone. A throttled attempt is
  refused before any verify, so the right password is refused too.
- **Attack:** after 5 wrong attempts, the attacker sends one more each time
  the wait ends. The wait doubles to 900 s and stays there, so about four
  requests an hour keep the user locked out.
- **What changes:** this ADR said an attacker "cannot lock out a chosen user
  for longer than the backoff". That was wrong. The README, the main.cave
  header and DECISIONS no longer say "no hard lockout". SECURITY.md's
  mitigation now asks for a backoff keyed by client and account together,
  and its status column records the weakness.
- **The real fix** keys the backoff by (client, username), so that one
  client's failures do not throttle another. It needs the peer address,
  which Granite does not expose yet (deferred above). A per-client counter
  added beside the per-username one would not help: while a per-username
  counter can refuse attempts, the lockout remains. Records also binds
  loopback only, so every peer is 127.0.0.1 and a per-address key is one
  global key. Behind a reverse proxy the client is known only from a
  trusted forwarded header. So Records cannot fix this with peer addresses
  alone, and it trades this denial of service for a bounded guessing
  rate. That is
  acceptable for a loopback example, and it is not a production design.

**F2 (low): the 10,000-row cap can reset a user's backoff.**
- **Attack:** about 10,000 failures under fresh usernames, roughly four
  minutes of verifies, trim the oldest rows, including the target's.
- **Effect:** roughly one guess every 25–45 seconds instead of one every 900
  (the faster rate uses the short early waits before each flush). This
  is a constant-factor weakening, not a bypass.
- **Eviction order is not a fix (tried, rejected).** Two changes to which
  rows the trim evicts were reviewed, and both made things worse. The code
  is kept on the unpromoted branch `a3/f2-eviction-attempt`.
  1. **Evict rows not in backoff first.** With the table held full of
     active rows, a target's new row was evicted at once, so its count never
     reached 5.
  2. **Also never evict the row just written.** A throwaway failure after
     each guess still evicted the target's row, which was then the only one
     not backing off.

  Both turn F2's constant-factor weakening into a bypass: after about
  150,000 verifies of setup, about 15 unthrottled guesses a second. In a
  fixed-size table keyed by usernames the attacker chooses, any eviction
  rule can be used to reset some count. So the original oldest-first trim
  stays.
- **The real fix fails closed.** One option is a shared overflow row:
  - when a row with failures is evicted, its count and time are folded in;
  - every username without its own row must also wait on it.

  That keeps the throttle, but lets an attacker throttle every sign-in,
  which is a denial of service like F1's. It is an owner decision, recorded
  in the handoff, and not taken here.

The review also verified:
- the dummy path can never sign in;
- NUL bytes in passwords are hashed by length, not truncated;
- the old session is deleted on rotation;
- the order of checks;
- the backoff arithmetic and the trim SQL;
- the eviction rules;
- the adduser limits.

Three mutants were all caught: eviction without `user_id IS NULL`, rotation
without the delete, and counting throttled attempts.

