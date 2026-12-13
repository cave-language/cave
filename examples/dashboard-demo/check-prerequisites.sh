#!/usr/bin/env bash
# Probe the source-build prerequisites without installing or running the demo.
set -u
missing=0
for tool in cargo rustc openssl; do
  version_arg=--version
  [ "$tool" = openssl ] && version_arg=version
  if command -v "$tool" >/dev/null 2>&1 && "$tool" "$version_arg" >/dev/null 2>&1; then
    printf 'OK: %s available\n' "$tool"
  else
    printf 'MISSING: %s unavailable\n' "$tool"
    missing=1
  fi
done
cc=${CC:-cc}
if ! command -v "$cc" >/dev/null 2>&1; then
  printf 'MISSING: C compiler unavailable (CC or cc)\n'
  missing=1
else
  dir=$(mktemp -d) || { printf 'ERROR: cannot create temporary directory\n' >&2; exit 2; }
  trap 'rm -rf -- "$dir"' EXIT
  probe() {
    name=$1; source=$2; shift 2
    if printf '%s\n' "$source" | "$cc" -std=c11 -x c - -o "$dir/probe" "$@" >/dev/null 2>&1; then
      printf 'OK: %s headers and linker inputs\n' "$name"
    else
      printf 'MISSING: %s headers or linker inputs (or C compiler cannot link)\n' "$name"
      missing=1
    fi
  }
  probe C11 'int main(void) { return 0; }'
  probe OpenSSL '#include <openssl/ssl.h>
int main(void) { SSL_CTX *c = SSL_CTX_new(TLS_client_method()); SSL_CTX_free(c); return 0; }' -lssl -lcrypto
  probe SQLite '#include <sqlite3.h>
int main(void) { sqlite3 *db = 0; sqlite3_open(":memory:", &db); sqlite3_close(db); return 0; }' -lsqlite3
  probe libcurl '#include <curl/curl.h>
int main(void) { CURL *c = curl_easy_init(); curl_easy_cleanup(c); return 0; }' -lcurl
fi
exit "$missing"
