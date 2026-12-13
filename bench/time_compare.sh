#!/usr/bin/env bash
# Wall time + peak RSS for heap vs data-stack, optimized build, repeated runs.
# Usage: bench/time_compare.sh path/to/prog.cave
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
cave="${CAVE:-$root/target/debug/cave}"
cc="${CC:-cc}"
src="$1"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
for strat in heap data-stack-all data-stack; do
    "$cave" build --emit-c --experimental-placement "$strat" -o "$tmp/p_$strat.c" "$src" >/dev/null
    "$cc" -std=c11 -O2 "$tmp/p_$strat.c" -o "$tmp/p_$strat"
    printf '%-11s ' "$strat"
    python3 -I "$here/run_rss.py" "$tmp/p_$strat"
done
