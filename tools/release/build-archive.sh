#!/usr/bin/env bash
# Build the Cave beta release archive (ADR 0169, owner decision D1).
#
#   tools/release/build-archive.sh <new-directory>
#
# Writes <new-directory>/cave-<version>-linux-<arch>.tar.gz and its .sha256.
# The archive holds INSTALL.md, bin/cave, bin/quarry, the beta packages (Quartz, Fetch),
# examples and docs, with MANIFEST.sha256, BUILD-INFO,
# runtime-dependencies.txt and check-install.sh. `std` is built into bin/cave.
#
# Builds the compiler (release) in a temporary target directory, with
# CAVE_BUILD_COMMIT set from the checkout, unless CAVE names an existing
# compiler. Release archives are built on the reference environment
# (Debian 13 x86-64): a binary built on a newer host may not run there.
# The tarball is reproducible for a given tree and toolchain: entries are
# sorted, owned by 0:0 and dated at the source commit (SOURCE_DATE_EPOCH
# overrides), and gzip stores no name or time. Nothing is published.
set -euo pipefail
if [ "$#" -ne 1 ]; then echo 'usage: build-archive.sh <new-directory>' >&2; exit 2; fi
root=$(cd "$(dirname "$0")/../.." && pwd)
dest=$1
if [ -e "$dest" ] || [ -L "$dest" ]; then echo 'build-archive: destination already exists' >&2; exit 1; fi
for tool in cc ldd sha256sum tar gzip; do
  command -v "$tool" >/dev/null 2>&1 || { echo "build-archive: missing build tool: $tool" >&2; exit 1; }
done
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT

# Paths shipped from the source tree (besides the built binaries).
shipped=(docs/release/ARCHIVE-README.md 'LICENSE*' docs/ai/language-reference.md docs/ai/INTERFACE.md docs/spec
  docs/quarry-workflow.md docs/adr/0169-beta-0-1-release-contract.md docs/release/INSTALL.md
  docs/release/pinning.md docs/release/known-limitations.md docs/release/getting-started-cli.md
  docs/release/RELEASE-NOTES.md
  packages/quartz packages/fetch
  ':(glob)examples/*.cave' examples/sqlite-named examples/sqlite-nullable quarry/quarry.cave)
# In Cave's own git checkout, ship only tracked files, so BUILD-INFO's
# commit describes everything shipped; a modified tracked file is noted. A
# tree that is not Cave's checkout (an export, perhaps unpacked inside
# another repository) is copied as it is, with the source commit unknown.
src="$work/src"
mkdir "$src"
if git -C "$root" ls-files --error-unmatch tools/release/build-archive.sh >/dev/null 2>&1; then
  commit=$(git -C "$root" rev-parse HEAD)
  modified=no
  if [ -n "$(git -C "$root" status --porcelain --untracked-files=no)" ]; then modified=yes; fi
  (cd "$root" && git ls-files -z -- "${shipped[@]}" | tar --null -T - -cf -) | tar -xf - -C "$src"
else
  commit=unknown
  modified=unknown
  # The same paths, as shell globs (the git pathspec magic removed).
  (cd "$root" && shopt -s nullglob && tar -cf - ${shipped[@]/#:(glob)/}) | tar -xf - -C "$src"
fi
if [ -n "${CAVE:-}" ]; then
  cave=$CAVE
else
  short=unknown
  [ "$commit" != unknown ] && short=${commit:0:12}
  CAVE_BUILD_COMMIT=$short CARGO_TARGET_DIR="$work/target" \
    cargo build --manifest-path "$root/Cargo.toml" --release --quiet --bin cave
  cave="$work/target/release/cave"
fi
cave_version=$("$cave" --version)
# `cave 0.1.0-beta.1 (commit abc...)` -> `0.1.0-beta.1`
version=$(printf '%s\n' "$cave_version" | sed -n 's/^cave \([^ ]*\).*/\1/p')
[ -n "$version" ] || { echo "build-archive: cannot read the version from: $cave_version" >&2; exit 1; }
arch=$(uname -m)
name="cave-$version-linux-$arch"
stage="$work/$name"
mkdir -p "$stage/bin" "$stage/docs/ai" "$stage/docs/spec" "$stage/docs/release" "$stage/packages" "$stage/examples"

cp "$cave" "$stage/bin/cave"
"$stage/bin/cave" build --release "$src/quarry/quarry.cave" -o "$stage/bin/quarry" >/dev/null
chmod 0755 "$stage/bin/cave" "$stage/bin/quarry"

cp "$src/docs/release/INSTALL.md" "$stage/INSTALL.md"
cp "$src/docs/release/RELEASE-NOTES.md" "$stage/RELEASE-NOTES.md"
cp "$src/docs/release/ARCHIVE-README.md" "$stage/README.md"
for f in "$src"/LICENSE*; do [ -f "$f" ] && cp "$f" "$stage/"; done
cp "$src/docs/ai/language-reference.md" "$src/docs/ai/INTERFACE.md" "$stage/docs/ai/"
cp "$src"/docs/spec/*.md "$stage/docs/spec/"
cp "$src/docs/quarry-workflow.md" "$stage/docs/"
cp "$src/docs/adr/0169-beta-0-1-release-contract.md" "$stage/docs/release/"
cp "$src/docs/release/pinning.md" "$src/docs/release/known-limitations.md" \
  "$src/docs/release/getting-started-cli.md" "$stage/docs/release/"
for p in quartz fetch; do
  mkdir "$stage/packages/$p"
  cp "$src/packages/$p/README.md" "$stage/packages/$p/"
  cp -R "$src/packages/$p/src" "$stage/packages/$p/src"
  [ -f "$src/packages/$p/quarry.manifest" ] && cp "$src/packages/$p/quarry.manifest" "$stage/packages/$p/"
done
cp "$src"/examples/*.cave "$stage/examples/"
cp -R "$src/examples/sqlite-named" "$src/examples/sqlite-nullable" "$stage/examples/"

cat >"$stage/check-install.sh" <<'CHECK'
#!/usr/bin/env bash
# Check an unpacked Cave archive: every file matches MANIFEST.sha256, and the
# compiler builds and runs an example with the C compiler on this machine.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
sha256sum --quiet -c MANIFEST.sha256 || { echo 'FAIL: files differ from MANIFEST.sha256' >&2; exit 1; }
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
out=$(bin/cave run examples/hello.cave) || { echo 'FAIL: bin/cave could not run examples/hello.cave (is a C compiler installed?)' >&2; exit 1; }
bin/cave build examples/fib.cave -o "$tmp/fib" >/dev/null || { echo 'FAIL: bin/cave could not build examples/fib.cave' >&2; exit 1; }
[ "$("$tmp/fib")" = 55 ] || { echo 'FAIL: examples/fib.cave did not print 55' >&2; exit 1; }
q=$(bin/quarry --version)
echo "OK: $(bin/cave --version); $q; hello printed: $out"
CHECK
chmod 0755 "$stage/check-install.sh"

{
  echo "Linux runtime dependencies of bin/cave and bin/quarry, as linked on the build host"
  echo '(libraries are not bundled; a target host needs compatible versions):'
  for b in cave quarry; do
    echo
    echo "bin/$b:"
    ldd "$stage/bin/$b" | sed -e 's/ (0x[0-9a-f]*)$//' -e 's/^[[:space:]]*/  /'
  done
  echo
  echo 'To build Cave programs, a C compiler is required (gcc 14 is tested), and'
  echo 'the development packages for SQLite, OpenSSL and libcurl when a program'
  echo 'uses sqlite, tls/crypto or fetch. Rust is not needed.'
} >"$stage/runtime-dependencies.txt"
{
  echo "version: $version"
  echo "source: $commit"
  [ "$modified" = yes ] && echo 'source tree: modified (tracked files differ from the commit)'
  [ "$modified" = unknown ] && echo 'source tree: not a git checkout of Cave; contents unverified'
  echo "compiler: $cave_version"
  echo "C compiler (${CC:-cc}): $("${CC:-cc}" --version 2>/dev/null | head -n 1)"
  if [ -z "${CAVE:-}" ]; then echo "rustc: $(rustc --version 2>/dev/null || echo unknown)"; fi
  echo "target: $arch-linux"
  if [ -r /etc/os-release ]; then echo "build host: $(. /etc/os-release && echo "${PRETTY_NAME:-unknown}")"; fi
  if ls "$stage"/LICENSE* >/dev/null 2>&1; then
    echo "licence files: $(cd "$stage" && ls LICENSE* | tr '\n' ' ')"
  else
    echo 'licence files: none (ADR 0169 release gate 5 is not met)'
  fi
} >"$stage/BUILD-INFO"
(cd "$stage" && find . -type f ! -name MANIFEST.sha256 -printf '%P\n' | LC_ALL=C sort | xargs -d '\n' sha256sum >MANIFEST.sha256)

if [ -n "${SOURCE_DATE_EPOCH:-}" ]; then
  epoch=$SOURCE_DATE_EPOCH
else
  epoch=0
  [ "$commit" != unknown ] && epoch=$(git -C "$root" log -1 --format=%ct)
fi
mkdir -- "$dest"
tarball="$dest/$name.tar.gz"
tar --sort=name --mtime="@$epoch" --owner=0 --group=0 --numeric-owner \
  --mode='u+rwX,go+rX,go-w' -C "$work" -cf - "$name" | gzip -n -9 >"$tarball"
(cd -- "$dest" && sha256sum "$name.tar.gz" >"$name.tar.gz.sha256")
printf 'Built %s\n' "$tarball"
