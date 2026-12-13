#!/usr/bin/env bash
# Check a staged Records release on this host (ADR 0105). It touches nothing
# outside a temporary directory: it verifies the manifest and the runtime
# libraries, adds a user to a scratch database, serves it on a loopback port,
# checks the sign-in page and the deny-by-default gate, restarts the server
# on the same database, and takes a backup. Prints "OK: ..." and exits 0, or
# names the first failed step on stderr and exits 1.
set -euo pipefail
root=$(cd "$(dirname "$0")" && pwd)
fail() { echo "smoke: $*" >&2; exit 1; }
for tool in ldd sha256sum mktemp cut sleep; do
  command -v "$tool" >/dev/null 2>&1 || fail "missing tool: $tool"
done
(cd "$root" && sha256sum --quiet -c MANIFEST.sha256) >/dev/null 2>&1 || fail 'MANIFEST.sha256 does not match; restage the release'
exe="$root/bin/records"
[ -x "$exe" ] || fail 'bin/records is missing or not executable'
deps=$(ldd "$exe" 2>&1) || fail "cannot inspect runtime libraries: $deps"
[[ $deps != *'not found'* ]] || fail "missing runtime library: $deps"
# Run it once: the loader can still refuse it (for example a binary built for
# a newer CPU level, or against a newer C library, than this host has).
# With no arguments it prints its usage and exits 2.
set +e
loaded=$("$exe" 2>&1)
code=$?
set -e
[ "$code" -eq 2 ] || fail "bin/records does not run on this host: $loaded"
umask 077
work=$(mktemp -d)
server=
cleanup() {
  if [ -n "$server" ]; then kill "$server" 2>/dev/null || true; wait "$server" 2>/dev/null || true; fi
  rm -rf -- "$work"
}
trap cleanup EXIT
db="$work/records.db"
start() {
  rm -f -- "$work/port"
  "$exe" serve "$db" "$work/port" 0 2000 &
  server=$!
  for ((i = 0; i < 100; i++)); do
    if [ -s "$work/port" ] && [[ $(<"$work/port") == *[0-9] ]]; then return 0; fi
    kill -0 "$server" 2>/dev/null || fail 'the server exited at startup'
    sleep 0.05
  done
  fail 'the server did not publish its port'
}
# Stop the server: it must still be running, and must exit on SIGTERM within
# 5 s (a zombie, state Z, has exited). A server that does not is killed.
stop() {
  local i state
  kill "$server" 2>/dev/null || fail 'the server exited before it was stopped'
  for ((i = 0; i < 100; i++)); do
    state=$(cut -d ' ' -f 3 "/proc/$server/stat" 2>/dev/null) || state=
    if [ -z "$state" ] || [ "$state" = Z ]; then
      wait "$server" 2>/dev/null || true
      server=
      return 0
    fi
    sleep 0.05
  done
  kill -KILL "$server" 2>/dev/null || true
  fail 'the server did not stop on SIGTERM'
}
# The status line of GET <target>, over bash's /dev/tcp.
status() {
  local port reply
  port=$(<"$work/port")
  exec 3<>"/dev/tcp/127.0.0.1/$port" || fail 'cannot connect to the server'
  printf 'GET %s HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n' "$1" >&3
  IFS= read -t 10 -r reply <&3 || true
  exec 3<&- 3>&-
  printf '%s' "${reply%$'\r'}"
}
printf 'smoke test password\n' | "$exe" adduser "$db" smoke || fail 'adduser failed'
start
[ "$(status /login)" = 'HTTP/1.1 200 OK' ] || fail 'GET /login is not 200'
[ "$(status /records)" = 'HTTP/1.1 303 See Other' ] || fail 'GET /records without a session is not 303'
stop
start
[ "$(status /login)" = 'HTTP/1.1 200 OK' ] || fail 'GET /login after a restart is not 200'
stop
if printf 'other password\n' | "$exe" adduser "$db" smoke 2>/dev/null; then
  fail 'the user did not persist across the restart'
fi
"$exe" backup "$db" "$work/backup.db" || fail 'backup failed'
printf 'OK: %s serves, persists across a restart and backs up\n' "$exe"
