#!/usr/bin/env bash
# Stage a relocatable Records release in a new directory (ADR 0105).
#
#   packages/records/package.sh <new-directory>
#
# Builds the Cave compiler (release) in a temporary target directory, unless
# CAVE names an existing compiler, then builds bin/records and copies the
# release files beside it. System libraries (SQLite, OpenSSL libcrypto, the C
# runtime) are not bundled; runtime-dependencies.txt records what this build
# links. The destination must not exist: nothing is merged or replaced.
set -euo pipefail
if [ "$#" -ne 1 ]; then echo 'usage: package.sh <new-directory>' >&2; exit 2; fi
root=$(cd "$(dirname "$0")/../.." && pwd)
dest=$1
if [ -e "$dest" ] || [ -L "$dest" ]; then echo 'package: destination already exists' >&2; exit 1; fi
for tool in cc ldd sha256sum; do
  command -v "$tool" >/dev/null 2>&1 || { echo "package: missing build tool: $tool" >&2; exit 1; }
done
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
if [ -n "${CAVE:-}" ]; then
  cave=$CAVE
else
  CARGO_TARGET_DIR="$work/target" cargo build --manifest-path "$root/Cargo.toml" --release --quiet --bin cave
  cave="$work/target/release/cave"
fi
stage="$work/stage"
mkdir "$stage" "$stage/bin"
"$cave" build --release --dep "granite=$root/packages/granite/src" --dep "quartz=$root/packages/quartz/src" \
  "$root/packages/records/app/src/main.cave" -o "$stage/bin/records" >/dev/null
cp "$root/packages/records/README.md" "$stage/README.md"
cp "$root/packages/records/dist/DEPLOY.md" "$stage/DEPLOY.md"
cp "$root/packages/records/dist/records.service" "$stage/records.service"
cp "$root/packages/records/dist/smoke.sh" "$stage/smoke.sh"
chmod 0755 "$stage/smoke.sh" "$stage/bin/records"
{
  echo 'Linux runtime dependencies of bin/records, as linked on the build host'
  echo '(libraries are not bundled; a target host needs compatible versions):'
  echo
  ldd "$stage/bin/records" | sed -e 's/ (0x[0-9a-f]*)$//' -e 's/^[[:space:]]*/  /'
  echo
  echo 'SQLite 3 and OpenSSL libcrypto 3.2 or later (Argon2id) are required.'
  echo 'smoke.sh needs bash, ldd, sha256sum, mktemp, cut, sleep and loopback TCP.'
} >"$stage/runtime-dependencies.txt"
{
  if commit=$(git -C "$root" rev-parse HEAD 2>/dev/null); then
    echo "source: $commit"
    if [ -n "$(git -C "$root" status --porcelain 2>/dev/null)" ]; then echo 'source tree: modified'; fi
  else
    echo 'source: unknown (not a git checkout)'
  fi
  echo "compiler: $("$cave" --version 2>/dev/null || echo unknown)"
  echo "cc: ${CC:-cc}: $("${CC:-cc}" --version 2>/dev/null | head -n 1)"
  echo 'optimization: --release (-O2)'
  echo "target: $(uname -m)-linux"
} >"$stage/BUILD-INFO"
(cd "$stage" && find . -type f ! -name MANIFEST.sha256 -printf '%P\n' | LC_ALL=C sort | xargs -d '\n' sha256sum >MANIFEST.sha256)
mkdir -- "$dest"
cp -R "$stage/." "$dest/"
printf 'Staged Records in %s\n' "$dest"
