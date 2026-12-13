# records

An **experimental**, minimal SQLite-backed web application written in Cave — a
small A3 vertical slice that composes accepted building blocks and adds no new
platform capability:

- **std `sqlite`** ([ADR 0048](../../docs/adr/0048-sqlite-dashboard.md)) —
  parameterized `INSERT`/`UPDATE`/`DELETE`/`SELECT`, a transaction per submission, and the owned
  `column_text` reader;
- **[Granite](../granite/README.md)** — exact and dynamic routes, `read_dynamic_request`
  (bounded fixed-length bodies, deadlines), `new_response`/`add_header`/
  `send_response`, and `listen`, which binds **127.0.0.1 only** (std `net`);
- **[Quartz](../quartz/README.md)** `append_html_text` — every stored string
  reaches HTML only through this text-node escaper.

Every state-changing POST is protected against CSRF (ADR 0101):
- Pages with a form create a server-side session and set a `__Host-sid`
  cookie. Only the SHA-256 of the id is stored. Anonymous visitors get one
  from the sign-in page.
- Create, update and delete need that session, a `csrf` form field equal to
  the session's token, and an `Origin` that is absent or this server's own.
  Otherwise the response is 403.
- Sessions expire after 30 minutes idle or 12 hours in all.
- At most 10,000 live sessions are kept. At the cap, the least recently seen
  anonymous session is evicted; only when all are signed in does a new
  session get 503.

Users can sign in (ADR 0103):
- `records adduser <db> <username>` adds a user. The password is read from
  the first line of stdin and stored only as an Argon2id PHC string.
- `POST /login` verifies the password and replaces the session with a new one
  bound to the user, so the id rotates on sign-in. A user keeps at most 10
  sessions. `POST /logout` deletes the session and clears the cookie.
- Failed sign-ins are counted per username, whether or not it exists. After
  5 failures, each attempt must wait 1, 2, 4, … up to 900 seconds (429 with
  `Retry-After`). The backoff is per username only. An attacker can
  therefore keep a known user locked out with a few requests an hour, until
  the backoff is keyed by client as well as username (ADR 0103 amendment). An unknown username takes as
  long as a wrong password and gets the same 401.
- `adduser` does not turn off terminal echo: pipe the password in rather
  than typing it.
- Sign-ins, failures, throttling, sign-outs, CSRF rejections and added users
  are recorded in a bounded `audit` table, without secrets.

Records belong to users (ADR 0104):
- Every `/records` route needs a signed-in user. Without one, an HTML GET is
  sent to `/login` (303), a JSON GET gets a JSON `401`, and a POST gets `401`.
- Each record is owned by the user who created it, and every query is bound
  to the signed-in user's id. Another user's record gets the same `404`
  status, headers and body as a missing one, on every route, and the attempt
  is audited as `authz_denied`. The audit write makes that answer measurably
  slower (see ADR 0104).
- A database from before ADR 0104 is migrated at startup. Its records have
  no owner, so nobody sees them until `records claim <db> <username>` gives
  them to a user.
- A user is the whole tenant: there are no shared accounts, roles or sharing.

A release can be staged, moved and checked (ADR 0105):
- `packages/records/package.sh <new-directory>` builds a stage with
  `bin/records`, `smoke.sh`, an example `records.service`, `DEPLOY.md`, the
  runtime library list, build information and a checksum manifest.
- `smoke.sh` checks the stage on its host: manifest, libraries, then a
  scratch server that must serve, restart and back up.
- `records backup <db> <dest>` takes a consistent copy while the server
  runs; DEPLOY.md covers restore, upgrade and rollback.
- Libraries are not bundled, and a stage must be built on the target
  distribution: a build from a newer host may not load.

It is **not** production software: no TLS, no roles, and no non-loopback
binding.

## Routes

| Request | Result |
|---|---|
| `GET /records` | `200` HTML list of the user's records (newest first, at most 200), their total count, title filter, and create form |
| `GET /records.json` | `200` JSON array of `{ "id": integer, "title": string }`, newest first, at most 200 |
| `GET /records.json?title=<value>` | `200` JSON list filtered by exact title; `400`/`422` for invalid input |
| `GET /records.json?before=<id>` | `200` JSON list with ids less than the cursor; `400` for an invalid cursor |
| other verb on `/records.json` | `405` with `Allow: GET` |
| `GET /records?before=<id>` | `200` HTML list of records with id less than the cursor (newest first, at most 200); `400` for an invalid cursor |
| `GET /records?title=<value>&before=<id>` | `200` HTML list matching both conditions; parameters may appear in either order |
| `GET /records?title=<value>` | `200` HTML list filtered by exact title; `400`/`422` for invalid input |
| `POST /records` | form `title=…&note=…&csrf=…` → `303 See Other`, `Location: /records/<id>`; `403` without a live session, a matching `csrf` and an own or absent `Origin` |
| `GET /records/<id>` | `200` HTML for one record with links to its edit form and deletion confirmation; `404` if absent |
| `GET /records/<id>.json` | `200` JSON object with integer `id` and string `title` and `note`; `404` if absent or invalid |
| `POST /records/<id>` | update with the same form and CSRF rules → `303` to its detail; `403` as for create; `404` if absent or invalid (after the CSRF check) |
| `GET /records/<id>/delete` | `200` confirmation with escaped record text, a POST button, and a cancel link; `404` if absent or invalid |
| `POST /records/<id>/delete` | body `csrf=…` → delete the record → `303` to `/records`; `403` as for create; `404` if absent or invalid (after the CSRF check) |
| `GET /records/<id>/edit` | `200` form populated with escaped values; `404` if absent or invalid |
| `GET /login` | `200` sign-in form, or who is signed in with a sign-out form; creates a session as for the list |
| `POST /login` | `username=…&password=…&csrf=…` → `303` to `/records` with a new session cookie; `401` for bad credentials (the same for an unknown user); `429` with `Retry-After` while backing off; `403` as for create |
| `POST /logout` | body `csrf=…` → `303` to `/login`; the session is deleted and the cookie cleared; `403` as for create |
| other verb on `/login` or `/logout` | `405` with `Allow` |
| other verb on `/records` or `/records/<id>` | `405` with `Allow: GET, POST` |
| other verb on `/records/<id>/edit` or `/records/<id>.json` | `405` with `Allow: GET` |
| other verb on `/records/<id>/delete` | `405` with `Allow: GET, POST` |
| anything else | `404` |

Granite registers five dynamic routes: `GET` and `POST /records/{id}`,
`GET /records/{id}/edit`, and `GET` and `POST /records/{id}/delete`.
Exact routes take precedence. Unmatched methods, query targets, oversized or
invalid captures, and JSON detail segments retain the legacy target handling;
captures are raw bytes and IDs must still be canonical positive SQLite rowids.
Route registration failures stop startup before listening or publishing a port.

HTML pages are `text/html; charset=utf-8`. The opt-in JSON routes use
`application/json; charset=utf-8`, return `[]` for an empty list, and use
Quartz JSON string escaping for titles, notes, and error messages. Error responses
are JSON objects with a single string field, `error`. A canonical but absent detail
id returns JSON `404` with `{"error":"no such record"}`. Malformed detail ids
(including zero, leading zeros, and values above 9223372036854775807) return
the ordinary HTML `404` not-found page. Other methods on a well-formed detail
JSON path get `405` with `Allow: GET`, whether or not the record exists (they
were `404` before 2026-12-09). JSON storage failure is `500` with
`{"error":"storage error"}`; HTML storage failures are also `500`. A request
Granite rejects while reading is answered with Granite's code (`400` malformed,
`408` timeout, `413` body over 4096 bytes, `431` header too large) or, if the
peer went away / the body was truncated, closed without a response.

### Form rules

The body is `application/x-www-form-urlencoded`: `name=value` pairs joined by
`&`, with `+` → space and `%XX` → that byte. The app uses Granite's form
parser and allowed-name and byte accessors, processing pairs in order to retain
its existing error behavior. It requires `=` and preserves raw bytes (including
non-ASCII and control bytes) before applying its own UTF-8 and field rules.
Create and update require exactly one `Content-Type` field with media type
`application/x-www-form-urlencoded` (case-insensitive); optional semicolon
parameters such as `charset=utf-8` are accepted. Missing, repeated, or different
media types return an HTML `415` without storing changes.

- **`400` malformed:** an empty pair (including a leading/trailing/doubled `&`),
  a pair without `=`, a bad `%` escape, an unknown field, or a repeated field.
- **`422` invalid:** missing/empty `title`; `title` over 100 bytes; `note` over
  1000 bytes; a value that is not UTF-8; a control character (`title` allows none;
  `note` allows TAB, LF, CR).
- A missing `note` is stored as the empty string. Nothing is stored on a
  rejected submission. The schema repeats the length limits as `CHECK`s.

Ids are canonical positive decimals in SQLite's rowid range
(`1..=9223372036854775807`), so every id SQLite can assign is retrievable at the
URL the app returns: `/records/01`, `/records/0`, `/records/1x`,
`/records/1?x=1` and `/records/9223372036854775808` are `404` (Granite's routing
is exact; the app parses only the `/records/<digits>` shape itself). Every
SQLite bind result is checked; a failed bind or write is a `500` with nothing
stored, never a record with a substituted value.

The detail page links to `/records/<id>/edit`; the edit form posts to `/records/<id>`, and a successful update redirects back to that detail. Form validation occurs before the existence check, so an invalid form returns `400` or `422` even for a missing canonical id. An update checks existence, requires exactly one direct change and exactly one total change on its SQLite connection (including trigger and foreign-key actions), and reads the submitted values back in the same transaction before committing. Additional trigger writes cause `500` and a rollback, even if they affect another table; storage failures also return `500` and roll back. An oversized body returns `413` before the media-type check can return `415`.

The detail page links to a deletion confirmation showing the selected id, title, and note. Cancel returns to the detail without changing data; the confirmation button submits a POST to delete. Deletion accepts the same canonical ids and ignores the request body and Content-Type. It checks existence and requires exactly one direct and total change in a transaction; a skipped deletion, additional trigger writes, or storage failure returns `500` and rolls back. A GET cannot delete.

For the next older page, use the last id from a list as `before`, for example
`/records?before=123` or `/records.json?before=123`. The cursor must be a canonical positive decimal id in
the same range; zero, leading zeros, unrecognized or repeated query parameters, and overflow are
rejected with `400`. The comparison is exclusive. Pages reflect the database
at each request, rather than a snapshot.
When more matching rows exist, the HTML list shows an Older records link with
the last displayed id as its cursor and automatically retains supplied filters,
including an empty note. Empty and final pages have no Older records link.

The optional `GET /records?title=<value>` filter matches the decoded title exactly
(case-sensitive), using a bound SQL parameter. Encode the value as a form value:
`+` means space and `%XX` represents a byte. The title must be nonempty, valid
UTF-8, at most 100 decoded bytes, and contain no control characters; violations
return `422`. Bad percent escapes, unrecognized or repeated query fields return `400`.
The encoded query form is limited to 4096 bytes (`413` if exceeded, unless
Granite rejects the request first). The filtered list retains newest-first order
and the 200-row cap; its total remains the count of all records. Combine it with
`before` in either order to page through matching records, retaining the same
encoded title on each request. Both values are bound SQL parameters. The ordinary
list and `/records.json` retain their unfiltered selections.
`/records.json?title=<value>` accepts the same title encoding and validation,
returns JSON errors for invalid filters that reach Records and storage failures, and applies the
same ordering and 200-row cap to matching rows. Granite
rejects malformed request targets, including bad percent escapes, before Records
can respond; those errors use its ordinary HTML response.
The list page provides a GET form for this filter, retaining the submitted title
in the control. Its Reset link returns to `/records` and the ordinary list. An
empty filter submission is invalid; use Reset to clear the filter.

Both list endpoints also accept `note=<value>` for an exact, case-sensitive
note match. The note uses the same form decoding as submitted notes: empty is
valid, UTF-8 is required, the decoded limit is 1000 bytes, and only TAB, LF and
CR are allowed among control characters. Invalid values return `422`; malformed
or repeated fields return `400`, and the encoded filter form is limited to 4096
bytes (`413` unless Granite rejects the request first). Note values are bound
SQL parameters. Combine `note`, `title`, and `before` in any order on either
list endpoint. The HTML Older records link retains filters automatically; JSON
has no link, so retain filters manually when requesting its next page. The exclusive cursor and all supplied filters apply together, with
at most 200 matching rows per page in descending id order. JSON errors use the
existing JSON error format when Records handles the request. Unfiltered lists,
ordering, limits and the total count are unchanged.

The database must use SQLite's UTF-8 text encoding (the default for a new file):
the schema's `CHECK` limits count bytes in the database encoding, so a UTF-16
database is refused at startup (exit `1`) rather than rejecting valid
submissions later. An existing `records` table is accepted only if its stored
definition (`sqlite_master.sql`) is exactly the app's; anything else — e.g.
`id INT PRIMARY KEY`, which does not alias SQLite's rowid, so inserted rows would
get `id = NULL` — is refused at startup (exit `1`). As a second guard, each
insert must report exactly one changed row (std `sqlite::changes`), and its new
row is read back inside the transaction by `id = last_insert_rowid()` **and**
the submitted title and note; the transaction commits only if that row is found.
An INSERT that completes without inserting (e.g. a `BEFORE INSERT` trigger using
`RAISE(IGNORE)`, which leaves `last_insert_rowid()` naming an older row) or a row
rewritten by a trigger is therefore a `500` with nothing stored, so a `303`
always points at a record holding exactly the submitted values.

The database must be backed by a named file. SQLite opens `:memory:` (or a
`mode=memory` URI) as an in-memory database and an empty `<db>` as a private
temporary one; both disappear when the process exits, so acknowledged records
would be lost on restart. The app asks SQLite which file it opened
(`PRAGMA database_list`, `main` entry) and refuses an empty one at startup
(exit `1`).

At startup (before any file write) the server calls std
`fs::ignore_write_signals`, so `SIGPIPE`/`SIGXFSZ` are not fatal: exceeding the
process file-size limit is a returned error — exit `1` while publishing the
port, a `500` with nothing stored when a database write fails while serving.
Configuration errors also make these signals non-fatal before writing their
diagnostic; if stderr cannot be written, the invocation still exits `2`.

## Build and run

### Temporary smoke walkthrough

From the repository root on Linux, first build the compiler with
`cargo build --release`. The walkthrough also needs a C compiler, SQLite headers
and libsqlite3, `curl`, and standard shell utilities. It builds with the Cave
driver, creates a fresh file-backed database, and connects only to loopback.
Run the entire block in Bash; it stops the server and removes the temporary
directory on success or failure. The app is experimental, not production-ready.

```sh
(
  set -eu
  tmp=$(mktemp -d)
  pid=
  cleanup() {
    if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || :; wait "$pid" 2>/dev/null || :; fi
    rm -rf "$tmp"
  }
  trap cleanup EXIT
  trap 'exit 1' HUP INT TERM

  ./target/release/cave build \
    --dep granite=packages/granite/src --dep quartz=packages/quartz/src \
    packages/records/app/src/main.cave -o "$tmp/records"
  "$tmp/records" serve "$tmp/records.db" "$tmp/port" &
  pid=$!
  # A complete port file ends in a newline; fail if startup takes too long.
  i=0
  while [ ! -s "$tmp/port" ] || [ "$(tail -c 1 "$tmp/port" | wc -l)" -ne 1 ]; do
    kill -0 "$pid" 2>/dev/null || { echo 'server exited during startup' >&2; exit 1; }
    i=$((i + 1))
    [ "$i" -lt 100 ] || { echo 'server startup timed out' >&2; exit 1; }
    sleep 0.1
  done
  port=$(cat "$tmp/port")
  base="http://127.0.0.1:$port"
  status=$(curl --noproxy '*' --max-time 10 -sS -o /dev/null -D "$tmp/headers" -w '%{http_code}' \
    --data-urlencode 'title=Hello <world>' --data-urlencode 'note=first' "$base/records")
  [ "$status" = 303 ] || { echo "create failed: HTTP $status" >&2; exit 1; }
  location=$(sed -n 's/^[Ll]ocation: \(.*\)\r$/\1/p' "$tmp/headers")
  id=${location#/records/}
  case "$location" in /records/*) ;; *) echo 'invalid Location' >&2; exit 1 ;; esac
  case "$id" in ''|*[!0-9]*) echo 'invalid record id' >&2; exit 1 ;; esac
  status=$(curl --noproxy '*' --max-time 10 -sS -o "$tmp/body" -w '%{http_code}' "$base$location")
  [ "$status" = 200 ] || { echo "read failed: HTTP $status" >&2; exit 1; }
  grep -F '<h2>Hello &lt;world&gt;</h2>' "$tmp/body" >/dev/null
  grep -F '<pre>first</pre>' "$tmp/body" >/dev/null
  echo "Created and read $location (HTML escaping verified)"
)
```

The integration test below independently exercises create/read and escaping with
fresh temporary data; the block above also verifies the actual local build and
`curl` workflow.

### Manual server

```sh
# from packages/records (needs the cave compiler, quarry, a C compiler and libsqlite3)
quarry build --compiler /path/to/cave --manifest app/quarry.manifest
./app/quarry-out serve app.db port.txt          # OS-assigned port, published in port.txt
./app/quarry-out serve app.db port.txt 8080     # fixed port (still 127.0.0.1)
./app/quarry-out serve app.db port.txt 8080 2000 # 2 s per-phase I/O timeout (default 5000)

curl "http://127.0.0.1:$(cat port.txt)/records"
curl -i --data-urlencode 'title=Hello <world>' --data-urlencode 'note=first' \
  "http://127.0.0.1:$(cat port.txt)/records"
curl "http://127.0.0.1:$(cat port.txt)/records/1"
curl "http://127.0.0.1:$(cat port.txt)/records.json"
```

Or directly: `cave build --dep granite=../granite/src --dep quartz=../quartz/src
app/src/main.cave -o records`. Exit status: `0` normal, `1` startup failure
(signal setup, database open/backing file/encoding/schema, route registration, listen, or port-file
publication), `2` usage.

Configuration comes only from these positional arguments; Records does not read
environment secrets. Both paths must be UTF-8. Port defaults to `0` and must be
one to nine decimal digits with a value in `0..=65535`; timeout defaults to
`5000` ms and must be one to nine decimal digits with a value in
`1..=999999999`. Leading zeroes are accepted. Arguments after the timeout are
ignored for compatibility. Missing arguments, a command other than `serve`,
invalid path encoding, and invalid port or timeout values exit `2` with a fixed
diagnostic on stderr; validation follows that order and does not echo arguments.
An empty database path still reaches the database check and exits `1`.

The port file is created exclusively (it must not already exist) and holds the
decimal port followed by a newline; the port counts as published only once
that newline is present. If the port cannot be fully written, the server
truncates the file (best effort; std has no unlink) and exits `1` instead of
serving on an undiscoverable port.

## Verification

`crates/cave-cli/tests/records_app.rs` builds the app with the shipped driver and
drives it over real loopback HTTP against a temporary SQLite file (gated on a C
compiler with libsqlite3): list/create/show; HTML escaping of stored markup;
`+`/`%XX` decoding including UTF-8; newest-first order; persistence across a
server restart; the listener bound to `127.0.0.1` (checked in `/proc/net/tcp`);
rejected form bodies (400/422, nothing stored), decoded names and accepted boundary lengths;
total counts for zero, one, and more than 200 records, the 200-row cap, and a
count query failure returning `500`; filtered HTML cursor links with encoded values,
empty notes and maximum-length filters over multiple pages; `404` id/route cases; `405` with `Allow`; Granite's `413`/`400`; usage and
open-failure exit codes; 19-digit ids (a POST after id 999999999999999999 is
retrievable at its `Location`, `i64::MAX` is shown, larger ids are `404`, and
id exhaustion is a `500` with nothing stored); a UTF-16 database refused at
startup; incompatible pre-existing `records` tables refused at startup; a table
swapped for a non-rowid-aliasing one while serving giving `500` with nothing
committed; an insert skipped by a `RAISE(IGNORE)` trigger (both nonempty and empty notes) or rewritten by an `AFTER INSERT` trigger giving `500`
rather than a `303` to another row; `:memory:` and empty `<db>` refused at
startup (a relative filename still accepted); a port-file write failure (`ulimit -f 0`) exiting `1` with no
published port; and a database write over the file-size limit (`ulimit -f 1`)
giving `500` while the server keeps serving. Both `ulimit` tests launch the app
with `SIGXFSZ` reset to its default (fatal) disposition, so they exercise the
app's own signal handling. Update tests also cover validation, bound quote-like data, and rollback when triggers skip, rewrite, or modify another record. Delete tests cover confirmation, escaping, cancel, valid, absent and malformed ids, storage errors, and rollback when triggers skip or delete another row. A tiny C `sqlite3_exec` helper built by the test
prepares the large-id, UTF-16, incompatible-schema and trigger databases.

## Limits

One process serving one connection at a time (a slow client delays others up to
the I/O timeout; Granite's `prefork` is not used); keep-alive capped at 100
requests per connection. Pages are capped at 200 rows; no `HEAD` routes. Empty and nonempty notes use `sqlite::bind_text` for both
insertion and transactional read-back; empty notes are stored as empty TEXT.
The bind-failure path (e.g. `SQLITE_TOOBIG` under a lowered
SQLite length limit) is not reachable through the app's own limits and is
covered by code review, not by a test.
