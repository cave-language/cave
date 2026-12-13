#!/usr/bin/env bash
# Backend isolation: compile the SAME C through GCC and Clang at -O2 and -O3,
# with matching (default generic x86-64) target settings, for both the
# handwritten C and Cave's emitted C. Separates optimizer choice from the
# frontend and flags that the Cave-vs-Rust comparison changed together. Focused
# on the two workloads where Rust led (the recurrence and the manifest parser).
# A measurement tool; record your own environment. RUNS defaults to 11.
#
#   bench/cross/backend_compare.sh
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
cave="${CAVE:-$root/target/debug/cave}"
export RUNS="${RUNS:-11}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

rss() { python3 -I "$root/bench/run_rss.py" "$@"; }

echo "gcc:   $(gcc --version | head -1)"
echo "clang: $(clang --version | head -1)"
echo "rustc: $(rustc --version)"
echo "target: default generic x86-64 for all (no -march); RUNS=$RUNS"
echo

for w in int_loop manifest_parse; do
    echo "== $w =="
    # Cave's emitted C (placement is irrelevant here — neither workload allocates).
    "$cave" build --emit-c --experimental-placement heap -o "$tmp/$w.cave.c" "$here/$w.cave" >/dev/null
    expect=""
    for pair in "handwritten|$here/$w.c" "cave-gen|$tmp/$w.cave.c"; do
        label="${pair%%|*}"; src="${pair#*|}"
        for compiler in gcc clang; do
            for opt in O2 O3; do
                "$compiler" -std=c11 "-$opt" "$src" -o "$tmp/bin" 2>/dev/null
                out="$("$tmp/bin")"
                if [ -z "$expect" ]; then expect="$out"; fi
                if [ "$out" != "$expect" ]; then echo "  OUTPUT MISMATCH ($label $compiler -$opt): $out"; fi
                printf '  %-11s %-5s -%-3s ' "$label" "$compiler" "$opt"; rss "$tmp/bin"
            done
        done
    done
    rustc -O -o "$tmp/rsbin" "$here/$w.rs" 2>/dev/null
    rout="$("$tmp/rsbin")"
    [ "$rout" = "$expect" ] || echo "  RUST OUTPUT MISMATCH: $rout"
    printf '  %-11s %-5s %-4s ' "rust" "llvm" "-O"; rss "$tmp/rsbin"
    echo
done

# Separate result: a fixed-size short-lived allocation. Handwritten C can be
# scalar-replaced (allocation eliminated); Cave's emitted sequence runtime is or
# isn't eligible for the same elimination under each host compiler. The Cave side
# is the committed bounded loop temporary (bench/cases/dead_temporary_used.cave),
# built under both heap and data-stack.
echo "== fixed bounded temporary (scalar-replacement / elimination) =="
cavecase="$root/bench/cases/dead_temporary_used.cave"
"$cave" build --emit-c --experimental-placement heap -o "$tmp/sf.heap.c" "$cavecase" >/dev/null
"$cave" build --emit-c --experimental-placement data-stack -o "$tmp/sf.ds.c" "$cavecase" >/dev/null
for compiler in gcc clang; do
    "$compiler" -std=c11 -O2 "$here/seq_fixed.c" -o "$tmp/bin" 2>/dev/null
    printf '  %-16s %-5s -O2 ' "handwritten" "$compiler"; rss "$tmp/bin"
done
for compiler in gcc clang; do
    "$compiler" -std=c11 -O2 "$tmp/sf.heap.c" -o "$tmp/bin" 2>/dev/null
    printf '  %-16s %-5s -O2 ' "cave-gen heap" "$compiler"; rss "$tmp/bin"
done
for compiler in gcc clang; do
    "$compiler" -std=c11 -O2 "$tmp/sf.ds.c" -o "$tmp/bin" 2>/dev/null
    printf '  %-16s %-5s -O2 ' "cave-gen data-stk" "$compiler"; rss "$tmp/bin"
done
echo
