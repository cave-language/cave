#!/usr/bin/env bash
# Default emitter (direct-local value inlining) vs the previous named-temporary
# emitter (`--no-direct-locals`), across the cross suite, under both allocation
# placements (heap, and data-stack for the sequence workloads) and both host
# compilers (gcc, clang) at -O2. Reports median runtime and peak RSS with
# run-to-run spread over RUNS repetitions (default 11).
#
# This isolates the emitter's contribution: the recurrence (int_loop) under clang
# is where direct-local inlining recovers the gap (≈50.8 → 34.6 ms); the other
# workloads should be flat within spread. A measurement tool, not a superiority
# claim — record your own environment.
#
#   bench/cross/direct_compare.sh
#   RUNS=15 bench/cross/direct_compare.sh
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
cave="${CAVE:-$root/target/debug/cave}"
export RUNS="${RUNS:-11}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

rss() { python3 -I "$root/bench/run_rss.py" "$@"; }

# $1 workload  $2 placement  $3 emitter flag ("" default, or --no-direct-locals)
emit() {
    local w="$1" pl="$2" flag="$3"
    local out="$tmp/$w.$pl.${flag:-default}.c"
    # shellcheck disable=SC2086
    "$cave" build --emit-c --experimental-placement "$pl" $flag -o "$out" "$here/$w.cave" >/dev/null
    echo "$out"
}

echo "cave:  $cave"
echo "flags: emitter=default(direct-local) vs --no-direct-locals   cc -O2   RUNS=$RUNS"
echo

for w in int_loop seq_temporary seq_interleaved manifest_parse; do
    echo "== $w =="
    placements="heap"
    case "$w" in seq_*) placements="heap data-stack";; esac
    for pl in $placements; do
        for emitter in "default:" "previous:--no-direct-locals"; do
            name="${emitter%%:*}"
            flag="${emitter#*:}"
            cpath="$(emit "$w" "$pl" "$flag")"
            for ccname in gcc clang; do
                command -v "$ccname" >/dev/null 2>&1 || continue
                "$ccname" -std=c11 -O2 "$cpath" -o "$tmp/bin" 2>/dev/null
                printf '  %-10s %-11s %-6s ' "$pl" "$name" "$ccname"; rss "$tmp/bin"
            done
        done
    done
    echo
done
