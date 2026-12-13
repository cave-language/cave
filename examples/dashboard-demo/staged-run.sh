#!/usr/bin/env bash
set -euo pipefail
root=$(cd "$(dirname "$0")" && pwd)
for exe in maillog dashboard counts-tui; do
  if [ ! -f "$root/bin/$exe" ] || [ ! -x "$root/bin/$exe" ]; then
    echo "stage: missing or non-executable binary: bin/$exe; restore the executable from a fresh stage" >&2
    exit 1
  fi
done
for tool in ldd openssl; do
  if ! command -v "$tool" >/dev/null 2>&1; then echo "stage: missing runtime tool: $tool" >&2; exit 1; fi
done
for exe in maillog dashboard counts-tui; do
  if ! deps=$(ldd "$root/bin/$exe" 2>&1); then echo "stage: cannot inspect runtime dependencies for $exe: $deps" >&2; exit 1; fi
  if [[ $deps == *'not found'* ]]; then echo "stage: missing runtime dependency for $exe: $deps" >&2; exit 1; fi
done
if [ ! -f "$root/assets/sample-maillog.log" ] || [ ! -r "$root/assets/sample-maillog.log" ]; then
  echo 'stage: missing or unreadable asset: assets/sample-maillog.log; restore it from the dashboard demo fixture' >&2
  exit 1
fi
work=$(mktemp -d)
server=
cleanup() {
  [ -z "$server" ] || kill "$server" 2>/dev/null || true
  [ -z "$server" ] || wait "$server" 2>/dev/null || true
  rm -rf -- "$work"
}
trap cleanup EXIT
"$root/bin/dashboard" end2end "$root/assets/sample-maillog.log" "$work/counts.db" demo
if ! openssl req -x509 -newkey rsa:2048 -nodes -days 1 -keyout "$work/key.pem" -out "$work/cert.pem" -subj '/CN=127.0.0.1' -addext 'subjectAltName=IP:127.0.0.1' >/dev/null 2>&1; then
  echo 'stage: certificate generation failed; check the OpenSSL installation and that it supports req -addext' >&2
  exit 1
fi
"$root/bin/dashboard" serve "$work/counts.db" demo "$work/port" 5000 1 0 3 1 5000 "$work/cert.pem" "$work/key.pem" &
server=$!
for ((i=0; i<50; i++)); do [ ! -s "$work/port" ] || break; sleep 0.1; done
[ -s "$work/port" ] || { echo 'stage: server did not bind' >&2; exit 1; }
shown=$("$root/bin/counts-tui" show "$(cat "$work/port")" "$work/cert.pem" 3000)
[ "$shown" = "$(printf '3\n2\n1\n1\n0')" ] || { echo 'stage: fixture counts differ' >&2; exit 1; }
printf 'OK: displayed counts match the fixture\n'
