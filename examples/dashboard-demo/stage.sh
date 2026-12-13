#!/usr/bin/env bash
# Build a local, self-contained layout (system runtime libraries are not bundled).
set -euo pipefail
if [ "$#" -ne 1 ]; then echo 'usage: stage.sh <new-stage-directory>' >&2; exit 2; fi
root=$(cd "$(dirname "$0")/../.." && pwd)
dest=$1
if [ -e "$dest" ] || [ -L "$dest" ]; then echo 'stage: destination already exists' >&2; exit 1; fi
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
CARGO_TARGET_DIR="$work/target" cargo build --manifest-path "$root/Cargo.toml" --release --quiet --bin cave
cave="$work/target/release/cave"
mkdir "$work/stage" "$work/stage/bin" "$work/stage/assets"
"$cave" build --dep "maillog=$root/packages/maillog/src" "$root/packages/maillog/app/src/main.cave" -o "$work/stage/bin/maillog"
"$cave" build --dep "dashboard=$root/packages/dashboard/src" --dep "maillog=$root/packages/maillog/src" --dep "granite=$root/packages/granite/src" "$root/packages/dashboard/app/src/main.cave" -o "$work/stage/bin/dashboard"
"$cave" build --dep "tui=$root/packages/tui/src" --dep "fetch=$root/packages/fetch/src" --dep "quartz=$root/packages/quartz/src" "$root/packages/tui/app/src/main.cave" -o "$work/stage/bin/counts-tui"
cp "$root/examples/dashboard-demo/sample-maillog.log" "$work/stage/assets/"
cp "$root/examples/dashboard-demo/staged-run.sh" "$work/stage/run.sh"
cp "$root/examples/dashboard-demo/runtime-dependencies.txt" "$work/stage/runtime-dependencies.txt"
# Refuse an existing destination; never merge into or replace user files.
mkdir -- "$dest"
cp -R "$work/stage/." "$dest/"
printf 'Staged dashboard in %s\n' "$dest"
