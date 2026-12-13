#!/usr/bin/env bash
# Cave vs C vs Rust across four workloads (bench/cross). Same inputs and
# observable outputs for every implementation; reports median runtime and peak
# RSS with run-to-run spread over RUNS repetitions (default 11). For the two
# sequence workloads it builds Cave twice — `heap` and `data-stack` (adaptive) —
# so placement's contribution is visible. A measurement tool, not a superiority
# claim: record your own environment (compiler versions + flags below).
#
#   bench/cross/cross_compare.sh
#   RUNS=15 CC=gcc RUSTC=rustc bench/cross/cross_compare.sh
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
cave="${CAVE:-$root/target/debug/cave}"
cc="${CC:-cc}"
rustc_bin="${RUSTC:-rustc}"
export RUNS="${RUNS:-11}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

rss() { python3 -I "$root/bench/run_rss.py" "$@"; }

echo "cc:    $($cc --version | head -1)"
echo "rustc: $($rustc_bin --version)"
echo "flags: C=-O2  Rust=-O  Cave=--emit-c then cc -O2   RUNS=$RUNS"
echo

for w in int_loop seq_temporary seq_interleaved manifest_parse; do
    echo "== $w =="
    "$cc" -std=c11 -O2 "$here/$w.c" -o "$tmp/$w.c.bin"
    printf '  %-18s ' "c (gcc -O2)"; rss "$tmp/$w.c.bin"
    "$rustc_bin" -O -o "$tmp/$w.rs.bin" "$here/$w.rs"
    printf '  %-18s ' "rust (-O)"; rss "$tmp/$w.rs.bin"
    "$cave" build --emit-c --experimental-placement heap -o "$tmp/$w.heap.c" "$here/$w.cave" >/dev/null
    "$cc" -std=c11 -O2 "$tmp/$w.heap.c" -o "$tmp/$w.heap.bin"
    printf '  %-18s ' "cave (heap)"; rss "$tmp/$w.heap.bin"
    case "$w" in
        seq_*)
            "$cave" build --emit-c --experimental-placement data-stack -o "$tmp/$w.ds.c" "$here/$w.cave" >/dev/null
            "$cc" -std=c11 -O2 "$tmp/$w.ds.c" -o "$tmp/$w.ds.bin"
            printf '  %-18s ' "cave (data-stack)"; rss "$tmp/$w.ds.bin"
            ;;
    esac
    echo
done
