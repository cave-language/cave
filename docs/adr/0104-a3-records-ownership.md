# ADR 0104 — A3: records owned by users in Records

Status: adopted (slice 6 of ADR 0098; self-approved under the owner's
2026-12-07 delegation, subject to independent review).

## Context

ADR 0098 designs authorization: deny by default, and resolve session → user
→ tenant, with the tenant id bound into every query. ADR 0103 added users and
sign-in to Records, but every record was still shared by every visitor,
signed in or not.

## Decision

### Ownership

- `records` gains `owner_id INTEGER NOT NULL`, the id of the user who created
  the record.
- **Every query is bound to the owner**: insert and its read-back, the update
  and delete lookups, the update and delete statements, the update read-back,
  the count, the HTML and JSON lists (with any filter and cursor), the detail
  pages, and the JSON detail. Ownership lives in SQL `WHERE` clauses, not in
  filtering afterwards.
- **A user is the tenant.** Records has no shared accounts, roles or sharing,
  so the user id is the tenant id of ADR 0098. Tenants with several members,
  and roles, belong to the SaaS starter (A4), which will need invitations and
  role checks that this example does not.

### Deny by default

A GET or POST under `/records` needs a signed-in session. These are the only
methods that reach a record. Without one:
- an HTML GET is answered 303 to `/login`;
- a JSON GET (a target containing `.json`) gets `{"error":"sign in required"}`
  with 401;
- a POST gets a 401 page.

Nothing is read or created first. In particular, no anonymous session is
created: since this ADR the only page that gives an anonymous visitor a
session is `/login`. Other methods keep their 405 with `Allow`, which reveals
nothing. The gate runs before CSRF, so an anonymous POST is 401 rather than
ADR 0101's 403.

### Another user's record

It gets the same status, headers and body as a missing record: 404, on the
detail, JSON, edit and delete pages and on update and delete. Lists, counts,
filters and cursors never include it. When the id exists under another owner,
an `authz_denied` audit event is recorded with the requesting user's id; a
missing id records nothing. The audit write is best effort, as in ADR 0103.

### Migration and `records claim`

- A `records` table with exactly the ADR 0103 definition is migrated at
  startup in one transaction:
  1. rename it;
  2. create the new table;
  3. copy every row with `owner_id = 0` (no user, since user ids start at 1);
  4. move the AUTOINCREMENT high-water mark, so deleted ids are never reused;
  5. drop the old table.

  Any other definition is still refused.
- Unowned rows are invisible to everyone. `records claim <db> <username>`
  gives every unowned record to an existing user, and records a
  `records_claimed` event.
  - It prints nothing.
  - Exit 0, also when nothing was unowned.
  - Exit 2 for bad usage or a bad username.
  - Exit 1 for an unknown user or a storage error.

  Leaving rows unowned, rather than guessing an owner, follows the owner
  ruling that repairs are offered only when certain.

## Alternatives considered

- **Filtering rows after the query.** Rejected by ADR 0098: a missed filter
  leaks, and counts and cursors would disagree with what is shown.
- **403 for another user's record.** Rejected: it reveals which ids exist.
- **Giving migrated rows to the first user.** Rejected: an owner chosen by
  accident could expose data. The administrator decides with `claim`.
- **A separate tenants table now.** Deferred to A4. A one-member tenant per
  user adds a join and no protection here.
- **Gating every method, so that PUT gets 401.** Not needed: no other method
  reaches a record, and 405 keeps the routing contract.

## Verification

- `records_owners_are_isolated`, for two users and an anonymous visitor:
  - **Reading another user's record**: Bob's responses for Alice's record
    equal his responses for a missing id, on the detail, `.json`, `/edit` and
    `/delete` routes.
  - **Changing another user's record**: Bob's update and delete get 404 with
    the missing-id body, and Alice's row is unchanged.
  - **Lists**: Bob's list, count, JSON list, title and note filters, and
    cursor show only his own record.
  - **Audit**: exactly six `authz_denied` events, one per attempt on an
    existing record.
  - **Anonymous visitors**: HTML GETs (list, detail, filter, cursor) get 303
    with no cookie, JSON GETs get the JSON 401, and POSTs from an anonymous
    session get 401. No row is created, and `DELETE /records` is still 405.
  - **After sign-out**: the old cookie no longer reaches the records. Alice
    can still update and delete her own record.
- `records_migrates_and_claims_unowned_records`:
  - **Migration**: an ADR 0103 table with ids 1, 2 and a deleted 7 is
    migrated. Its rows are unowned and invisible, the high-water mark is 7,
    and `sqlite_sequence` has one row.
  - **`claim` usage**: bad uses exit 2 or 1.
  - **`claim` results**: `claim tester` gives the two rows to the tester, but
    not Alice's record. New ids continue at 8 and 9, the event is audited,
    claiming again is a no-op, and a restart does not migrate again.
- All Records tests sign in through the real routes. Rows the tests insert
  directly are given to the test user through a temporary trigger.
- The review of 0fc4f52 ran 20 mutants. All were killed except three
  equivalent ones: an owner dropped from only the UPDATE or DELETE statement,
  or from the update read-back. Each sits behind an owner-bound lookup in the
  same transaction.
- Mutants, all killed by the suite:
  - an `OR 1` in the show, count, list or lookup query;
  - removing the gate;
  - skipping the denial audit;
  - giving migrated rows owner 1;
  - keeping the duplicate sequence row;
  - widening `claim` to `owner_id >= 0`;
  - inserting with a fixed owner.

## Limits

- **Timing.** A denied id is slower than a missing one: the review measured
  about 13 ms against 0.3 ms, the cost of the synchronous audit write. So
  timing shows whether an id exists under another owner. Ids come from one
  global AUTOINCREMENT counter, so the gaps between a user's own ids already
  show that other users create records. What timing adds is whether a given
  id has since been deleted. Deferring the audit write would remove the
  difference. This example accepts it.
- **Defense in depth.** The gate is what keeps anonymous requests (user 0)
  away from unowned rows (owner 0). Every record function also returns
  "absent", or fails, for an owner of 0 or less.
- **A leftover `records_pre_0104` table.** The migration runs in one
  transaction, so only a manual change can leave one behind. It makes startup
  fail with exit 1 and no message, and leaves the table untouched.
- No roles, shared tenants or record sharing (A4).
- `owner_id` has no foreign key: users are never deleted in this example.
  User deletion would need a decision on their records first.

## Note: ADR 0103's timing check

With every test now signing in, Argon2id load from parallel tests made
ADR 0103's wall-clock timing check flaky: it failed once in about seven runs,
at 56 ms against 84 ms. A relaxed wall-clock bound (0fc4f52) was not enough.
The review of 0fc4f52 showed that it stopped catching a malformed dummy hash
in a normal full run.

The check now measures the server process's own CPU time (utime + stime from
`/proc/<pid>/stat`) over eight attempts per name, clearing each name's
failures between attempts. Parallel load does not inflate CPU time.

- Unmutated: about 21–24 ticks for a real user and as much for unknown
  names.
- With the dummy hash broken: 0–1 ticks for unknown names, so the suite fails
  in full runs and in three parallel suites alike.
