#!/usr/bin/env python3
"""Run a command K times; report wall time (ms) and peak RSS (KB) with their
run-to-run spread (min / median / max). Peak RSS is the child's ru_maxrss
(getrusage via os.wait4). Measurement tool for the M4 benchmarks; -I keeps it
from importing cwd modules. `RUNS` env var sets K (a positive integer, default
5). Exit status: 0 success, 1 command failed, 2 invalid invocation."""
import os, sys, time, statistics

def run_once(argv):
    t0 = time.perf_counter()
    pid = os.fork()
    if pid == 0:
        # The child must never return into the parent's code, whatever fails.
        try:
            devnull = os.open(os.devnull, os.O_WRONLY)
            os.dup2(devnull, 1)
            os.execvp(argv[0], argv)
        except (OSError, ValueError) as err:
            reason = getattr(err, "strerror", None) or err
            os.write(2, f"run_rss: cannot execute {argv[0]!r}: {reason}\n".encode())
        finally:
            os._exit(127)
    _, status, ru = os.wait4(pid, 0)
    dt = (time.perf_counter() - t0) * 1000.0
    return dt, ru.ru_maxrss, status

def usage_error(message):
    print(f"run_rss: {message}", file=sys.stderr); sys.exit(2)

def main():
    argv = sys.argv[1:]
    if not argv:
        usage_error("missing command (usage: run_rss.py COMMAND [ARG...])")
    runs = os.environ.get("RUNS", "5")
    try:
        k = int(runs)
    except ValueError:
        k = 0
    if k <= 0:
        usage_error(f"RUNS must be a positive integer, got {runs!r}")
    times, rss = [], []
    for _ in range(k):
        dt, mrss, status = run_once(argv)
        if status != 0:
            print(f"command failed status={status}", file=sys.stderr); sys.exit(1)
        times.append(dt); rss.append(mrss)
    print(
        f"runs={k} "
        f"time_ms_min={min(times):.2f} time_ms_median={statistics.median(times):.2f} "
        f"time_ms_max={max(times):.2f} "
        f"rss_kb_min={min(rss)} rss_kb_median={int(statistics.median(rss))} "
        f"rss_kb_max={max(rss)}"
    )

if __name__ == "__main__":
    main()
