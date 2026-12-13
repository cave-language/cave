#!/usr/bin/env bash
# Compare real allocator calls for heap- vs data-stack-backed sequences.
# Usage: bench/alloc_compare.sh path/to/prog.cave
# Requires a built `cave` binary (cargo build -p cave-cli) and a C compiler.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
cave="${CAVE:-$root/target/debug/cave}"
cc="${CC:-cc}"
src="$1"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

for strat in heap data-stack; do
    "$cave" build --emit-c --experimental-placement "$strat" -o "$tmp/p_$strat.c" "$src" >/dev/null
    "$cc" -std=c11 -O2 "$tmp/p_$strat.c" "$here/alloc_count.c" \
        -Wl,--wrap=malloc,--wrap=realloc,--wrap=free -o "$tmp/p_$strat"
    printf '== %-10s ==\n' "$strat"
    if "$tmp/p_$strat" >/dev/null 2> "$tmp/err_$strat"; then
        cat "$tmp/err_$strat"
    else
        status=$?
        cat "$tmp/err_$strat"
        printf 'allocation comparison: %s workload failed (exit %s)\n' "$strat" "$status" >&2
        exit "$status"
    fi
done
