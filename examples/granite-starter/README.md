# Granite starter

A small experimental, local-only Cave application. It uses Granite's typed
`GET /`, `POST /`, and read-only `GET /note.json` routes and Quartz's reusable HTML text element and JSON encoders. SQLite stores one note in a
caller-selected database: the initial note is inserted only if none exists, and
later launches read the stored value. The page includes a form that updates the note.
`POST /` accepts a URL-encoded body with exactly one UTF-8 `note` field, at
most 512 decoded bytes; the whole request body is limited to 4096 bytes. Empty
notes are allowed. Malformed, duplicate, missing, extra, non-UTF-8, or oversized
fields are rejected without an update (400; oversized request bodies receive
413). Database update failures receive 500. Other methods and paths return `404 Not
Found`; malformed requests receive Granite's error status when a response is
possible. It handles one connection at a time. Requests eligible for HTTP keep-alive may
share a connection; it closes on a close disposition, a read or write failure, or
a five-second idle timeout between requests.
It has no authentication, CSRF protection or TLS and is not production software.

`GET /note.json` returns `application/json; charset=utf-8` with an object of the
form `{"note":"..."}`. The note is JSON-escaped and reflects successful form
updates and the value loaded from the database on restart.
Rejected submissions and database update failures leave the displayed and JSON
note unchanged. HTML and JSON apply their respective escaping to the same stored
text, including quotes, backslashes, control characters, and UTF-8.

From the repository root on Linux, with Rust, a C compiler and SQLite headers and
library installed:

```sh
cargo run -p cave-cli -- build --dep granite=packages/granite/src \
  --dep quartz=packages/quartz/src examples/granite-starter/main.cave -o /tmp/granite-starter
bash "$PWD/examples/granite-starter/check-dependencies.sh" /tmp/granite-starter
/tmp/granite-starter /tmp/granite-starter.port /tmp/granite-starter.db 'Hello <Granite> & friends!'
```

Before starting an already-built starter from any working directory, run
`bash /absolute/path/to/cave/examples/granite-starter/check-dependencies.sh /path/to/starter`
with the checkout path and executable path replaced. This Linux preflight uses `ldd`
on a locally built executable; use it only with binaries you trust. It does not start
the application or modify its state. A pass only means the inspection succeeded and
reported no missing libraries: it does not establish loader or library version
compatibility, target compatibility, or the complete Linux packaging gate.

The port file must not exist; the server creates it exclusively, writes the
OS-assigned port and a newline, and binds only `127.0.0.1`. In another terminal:

```sh
curl "http://127.0.0.1:$(cat /tmp/granite-starter.port)/"
curl "http://127.0.0.1:$(cat /tmp/granite-starter.port)/note.json"
curl --data-urlencode "note=Updated <note>" "http://127.0.0.1:$(cat /tmp/granite-starter.port)/"
```

Stop the server with Ctrl-C and remove the port file before restarting. Supply
the same database path to retain the note; the initial-note argument is ignored
when the note already exists. Use a database dedicated to this example. Paths
must be nonempty UTF-8; the database must be backed by a named file (SQLite
in-memory databases such as `:memory:` are rejected). The initial note must be UTF-8. Invalid arguments exit 2;
database and other startup failures exit 1. Database failures emit a diagnostic
before a port file is published. The integration test is
`cargo test -p cave-cli --test granite_starter`.

To discover representative Granite and Quartz signatures used here before building
the app, run the offline [package discovery walkthrough](../package-discovery/README.md#walk-through-the-granite-starter-apis).

The integration test also builds a Linux executable into a fresh temporary directory
and launches it there twice, exercising a form update, a rejected malformed submission, and SQLite persistence across restart. It
checks that failed startup leaves existing files intact. Building this staged artifact
requires the Rust toolchain, a C compiler, and SQLite headers and library; running it
requires the system libraries linked by the executable and loopback networking. These
libraries are not bundled. The staged smoke test is Linux-only; on other platforms,
libtest reports it as ignored because it requires Linux. It does not establish support
for those platforms.
