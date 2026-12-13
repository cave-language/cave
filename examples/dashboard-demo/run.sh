#!/usr/bin/env bash
# Reproducible full-stack Cave dashboard demo (ADR 0074).
#
# From a clean Linux checkout this builds the whole pipeline with the ecosystem we have,
# runs it, and verifies the result:
#
#   synthetic Postfix log
#     -> Maillog           count delivery events        (native Cave)
#     -> dashboard         store the counts in SQLite    (Cave over std sqlite)
#     -> Granite + TLS     serve GET /counts over HTTPS  (Cave HTTP, OpenSSL record layer)
#     -> counts TUI        fetch over TLS and display    (Cave, Fetch + Quartz + tui)
#
# It then checks the displayed counts equal the fixture's known counts.
#
# Needs on PATH: cargo, a C compiler (cc), the `openssl` CLI, and the libraries the
# Quarries link (libssl/libcrypto, libsqlite3, libcurl). Set WORK=<dir> to choose the
# scratch directory, or WORK_KEEP=1 to keep it for inspection.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
WORK="${WORK:-$(mktemp -d)}"
mkdir -p "$WORK" # honor a caller-supplied WORK=<dir> that does not exist yet
LABEL="demo"
LOG="$ROOT/examples/dashboard-demo/sample-maillog.log"
CAVE="$ROOT/target/release/cave"
QUARRY="$WORK/quarry"

cleanup() {
  [ -n "${SERVER:-}" ] && kill "$SERVER" 2>/dev/null || true
  [ -n "${SERVER:-}" ] && wait "$SERVER" 2>/dev/null || true
  [ -z "${WORK_KEEP:-}" ] && rm -rf "$WORK"
}
trap cleanup EXIT
say() { printf '\n== %s ==\n' "$*"; }

say "1/6  build the cave compiler (cargo)"
cargo build --release --quiet

say "2/6  build the quarry package tool (the cave compiler bootstraps it)"
"$CAVE" build "$ROOT/quarry/quarry.cave" -o "$QUARRY"

say "3/6  build Maillog, the dashboard, and the counts TUI with Quarry"
for pkg in maillog dashboard tui; do
  "$QUARRY" build --compiler "$CAVE" --manifest "$ROOT/packages/$pkg/app/quarry.manifest" >/dev/null
done
DASH="$ROOT/packages/dashboard/app/quarry-out"
TUI="$ROOT/packages/tui/app/quarry-out"

say "4/6  count the synthetic log with Maillog and store the counts in SQLite"
DB="$WORK/counts.db"
# `end2end` counts the log with Maillog, stores the five counts under <label>, then
# reopens the database and prints them back.
"$DASH" end2end "$LOG" "$DB" "$LABEL"

say "5/6  mint a loopback TLS certificate and serve /counts over HTTPS (Granite)"
openssl req -x509 -newkey rsa:2048 -nodes -days 1 \
  -keyout "$WORK/key.pem" -out "$WORK/cert.pem" \
  -subj "/CN=127.0.0.1" -addext "subjectAltName=IP:127.0.0.1" 2>/dev/null
# serve <db> <label> <portfile> <timeout> <workers> <fork_delay> <mode> <max_reqs> <idle> <cert> <key>
# The port file must not exist yet (it is created O_EXCL); the server writes the bound
# OS-assigned port into it.
PORTFILE="$WORK/port.txt"
"$DASH" serve "$DB" "$LABEL" "$PORTFILE" 5000 1 0 3 1 5000 "$WORK/cert.pem" "$WORK/key.pem" &
SERVER=$!
for _ in $(seq 1 50); do [ -s "$PORTFILE" ] && break; sleep 0.1; done
PORT="$(cat "$PORTFILE" 2>/dev/null || true)"
[ -n "$PORT" ] || { echo "server did not bind"; exit 1; }
echo "serving https://127.0.0.1:$PORT/counts (cert verified against $WORK/cert.pem)"

say "6/6  read the counts back through the TUI over TLS (headless) and verify"
# `counts-tui show <port> <ca> <timeout>` fetches /counts once over HTTPS, verifying the
# certificate against <ca>, and prints the five counts the interactive viewer displays.
SHOWN="$("$TUI" show "$PORT" "$WORK/cert.pem" 3000)"
echo "displayed counts (sent deferred bounced malformed oversized):"
echo "$SHOWN"

EXPECTED="$(printf '3\n2\n1\n1\n0')"
if [ "$SHOWN" = "$EXPECTED" ]; then
  printf '\nOK: displayed counts match the fixture (sent=3 deferred=2 bounced=1 malformed=1 oversized=0)\n'
else
  printf '\nFAIL: displayed counts do not match the fixture\nexpected:\n%s\n' "$EXPECTED"
  exit 1
fi

cat <<EOF

To watch the live terminal dashboard (interactive, over the same TLS endpoint), run the
server as above and then, in a terminal:

  "$TUI" "$PORT" 300 2000 "$WORK/cert.pem"

Keys: r = refresh, up/down = move the selection, q (or Ctrl-C) = quit.
EOF
