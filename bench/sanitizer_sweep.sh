#!/usr/bin/env bash
# Compile and run the tested example corpus under ASan+UBSan+LeakSanitizer for
# both placement strategies (ADR 0014/0016 verification, M3.5). Reports any
# program that fails to build, exits nonzero unexpectedly, or trips a sanitizer.
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
cave="${CAVE:-$root/target/debug/cave}"
cc="${CC:-cc}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fail=0
for f in "$root"/docs/ai/examples/*.cave; do
    name="$(basename "$f" .cave)"
    for strat in heap data-stack-all; do
        if ! "$cave" build --emit-c --experimental-placement "$strat" -o "$tmp/$name.c" "$f" >/dev/null 2>&1; then
            echo "BUILD FAIL: $name ($strat)"; fail=1; continue
        fi
        if ! "$cc" -std=c11 -O1 -g -fsanitize=address,undefined "$tmp/$name.c" -o "$tmp/$name" 2>/dev/null; then
            echo "CC FAIL: $name ($strat)"; fail=1; continue
        fi
        out="$(ASAN_OPTIONS=detect_leaks=1 "$tmp/$name" 2>"$tmp/err")"
        code=$?
        if [ -s "$tmp/err" ] || { [ "$code" -ne 0 ] && [ "$code" -ne 7 ]; }; then
            echo "RUNTIME/SANITIZER ISSUE: $name ($strat) exit=$code"; cat "$tmp/err"; fail=1
        else
            echo "ok: $name ($strat)"
        fi
    done
done
[ "$fail" -eq 0 ] && echo "ALL CLEAN" || echo "FAILURES PRESENT"
exit $fail
