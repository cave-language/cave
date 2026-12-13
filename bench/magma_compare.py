#!/usr/bin/env python3
# Magma vs. single-worker comparison (ADR 0081). Drives the Magma comparison app
# (packages/magma/bench) in each of its two modes under the SAME load and reports
# throughput, p50/p95 latency, and peak RSS. It is a measurement tool, not part of
# the compiler, and makes NO superiority claim: the point is to show WHERE a
# readiness loop helps (slow/stalled clients) and where a blocking single worker is
# actually a touch faster (pure fast load).
#
# Build the app first, then run:
#   cargo build --release
#   ./target/release/cave build quarry/quarry.cave -o quarry-bin
#   ./quarry-bin build --compiler ./target/release/cave \
#       --manifest packages/magma/bench/quarry.manifest
#   python3 bench/magma_compare.py packages/magma/bench/quarry-out /tmp
#
# Both modes serve the identical fixed response; the only difference is the I/O
# model: "worker" handles one connection at a time with blocking accept/recv/send
# (what Granite's prefork(1) runs), "magma" multiplexes with the epoll readiness
# loop. The STALL profile caps both the server send buffer and the slow clients'
# receive buffer so a large response cannot be absorbed by kernel buffering — that
# is what makes a blocking send to a slow reader actually block.
import socket, subprocess, time, os, sys, threading, statistics, tempfile, signal
from contextlib import contextmanager

def stop_server(srv):
    if srv.poll() is None:
        srv.terminate()
        try:
            srv.wait(timeout=2)
        except subprocess.TimeoutExpired:
            srv.kill()
            srv.wait()
    if srv.stdout:
        srv.stdout.close()


@contextmanager
def start(app, run_dir, mode, target, budget, extra, sndbuf):
    pf = os.path.join(run_dir, f"{mode}.port")
    # The same mode is used in both profiles, sequentially within this run.
    if os.path.exists(pf):
        os.remove(pf)
    srv = subprocess.Popen(
        [app, mode, pf, str(target), str(budget), str(extra), str(sndbuf)],
        stdout=subprocess.PIPE,
    )
    try:
        port = None
        for _ in range(800):
            if os.path.exists(pf):
                with open(pf) as port_file:
                    t = port_file.read().strip()
                if t:
                    port = int(t)
                    break
            if srv.poll() is not None:
                break
            time.sleep(0.005)
        if not port:
            raise RuntimeError(f"{mode}: server did not report a port")
        yield srv, port
    finally:
        stop_server(srv)


def rss_sampler(pid, stop, peak):
    while not stop.is_set():
        try:
            for line in open(f"/proc/{pid}/status"):
                if line.startswith("VmHWM:"):
                    peak[0] = max(peak[0], int(line.split()[1]))
                    break
        except Exception:
            pass
        time.sleep(0.004)


class WorkloadError(RuntimeError):
    """A requested client sample did not succeed."""


def read_response(s, size, extra, pause=0.0):
    # Validate incrementally so the slow-reader profile retains its read cadence.
    head = b""
    length = None
    body = 0
    expected_length = 6 + extra
    deadline = time.monotonic() + 60
    timeout = s.gettimeout()

    def check_body(chunk):
        nonlocal body
        end = body + len(chunk)
        if end > expected_length:
            raise ValueError("response body too large")
        prefix = b"magma\n"
        prefix_end = min(end, len(prefix))
        if body < prefix_end and chunk[:prefix_end - body] != prefix[body:prefix_end]:
            raise ValueError("unexpected response body")
        if chunk[max(0, len(prefix) - body):].strip(b"."):
            raise ValueError("unexpected response body")
        body = end

    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError("response deadline exceeded")
        s.settimeout(min(timeout, remaining) if timeout is not None else remaining)
        d = s.recv(size)
        if not d:
            break
        if length is None:
            head += d
            end = head.find(b"\r\n\r\n")
            if end >= 0:
                if end + 4 > 4096:
                    raise ValueError("response header too large")
                lines = head[:end].split(b"\r\n")
                if lines[0] != b"HTTP/1.0 200 OK":
                    raise ValueError(f"unexpected status line {lines[0][:60]!r}")
                for line in lines[1:]:
                    name, sep, value = line.partition(b":")
                    if not sep or not name or any(c not in b"!#$%&'*+-.^_`|~0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz" for c in name):
                        raise ValueError("malformed response header")
                    if any(c < 32 and c != 9 or c == 127 for c in value):
                        raise ValueError("malformed response header")
                    if name.lower() == b"transfer-encoding":
                        raise ValueError("unexpected Transfer-Encoding")
                    if name.lower() == b"content-length":
                        value = value.strip(b" \t")
                        if length is not None or not value.isdigit() or len(value) > 10:
                            raise ValueError("invalid Content-Length")
                        length = int(value)
                if length != expected_length:
                    raise ValueError("unexpected Content-Length")
                check_body(head[end + 4:])
                head = b""
            elif len(head) > 4096:
                raise ValueError("response header too large")
        else:
            check_body(d)
        if pause:
            time.sleep(pause)
    if length is None:
        raise ValueError("connection closed before a complete response header")
    if body != length:
        raise ValueError(f"incomplete response body: {body} of {length} bytes")


def fast_once(port, extra):
    t0 = time.perf_counter()
    with socket.create_connection(("127.0.0.1", port)) as s:
        s.settimeout(20)
        s.sendall(b"GET / HTTP/1.0\r\n\r\n")
        read_response(s, 65536, extra)
    return (time.perf_counter() - t0) * 1000.0


def slow_reader(port, extra):
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 2048)  # small window
        s.settimeout(30)
        s.connect(("127.0.0.1", port))
        s.sendall(b"GET / HTTP/1.0\r\n\r\n")
        read_response(s, 8192, extra, pause=0.02)  # read slowly


def drive(app, run_dir, mode, nfast, conc, nslow, budget, extra, sndbuf):
    with start(app, run_dir, mode, nfast + nslow, budget, extra, sndbuf) as (srv, port):
        return measure(srv, port, nfast, conc, nslow, extra)


def measure(srv, port, nfast, conc, nslow, extra):
    stop = threading.Event()
    peak = [0]
    rt = threading.Thread(target=rss_sampler, args=(srv.pid, stop, peak))
    rt.daemon = True
    rt.start()
    try:
        return measure_clients(srv, port, nfast, conc, nslow, peak, extra)
    finally:
        stop.set()
        rt.join()


def measure_clients(srv, port, nfast, conc, nslow, peak, extra):
    lat = []
    lock = threading.Lock()
    left = [nfast]
    failures = []  # (client kind, bounded description)

    def failed(kind, error):
        with lock:
            failures.append((kind, f"{type(error).__name__}: {error}"[:200]))
            left[0] = 0  # the sample is already incomplete; issue no more requests

    def slow():
        try:
            slow_reader(port, extra)
        except Exception as error:
            failed("slow", error)

    def worker():
        while True:
            with lock:
                if left[0] <= 0:
                    return
                left[0] -= 1
            try:
                lat.append(fast_once(port, extra))
            except Exception as error:
                failed("fast", error)
                return

    slows = [threading.Thread(target=slow, daemon=True) for _ in range(nslow)]
    ts = [threading.Thread(target=worker, daemon=True) for _ in range(conc)]
    started = []
    completed = False
    try:
        for t in slows:
            t.start()
            started.append(t)
        if nslow:
            time.sleep(0.2)  # let the slow clients occupy the server first
        t0 = time.perf_counter()
        for t in ts:
            t.start()
            started.append(t)
        for t in ts:
            t.join()
        wall = time.perf_counter() - t0
        for t in slows:
            t.join()
        completed = True
    finally:
        if not completed:
            # Interrupted: stop the server so blocked clients return, then join.
            with lock:
                left[0] = 0
            stop_server(srv)
            for t in started:
                t.join()
    if failures:
        kind, detail = failures[0]
        raise WorkloadError(
            f"{kind} client failed ({len(failures)} client failure(s), "
            f"{len(lat)}/{nfast} fast samples succeeded); first: {detail}"
        )
    srv.communicate(timeout=30)
    lat.sort()
    return dict(
        tput=len(lat) / wall,
        p50=statistics.median(lat),
        p95=lat[min(len(lat) - 1, int(len(lat) * 0.95))],
        rss=peak[0],
    )


def row(mode, r):
    print(
        f"  {mode:6} tput={r['tput']:8.0f} req/s  p50={r['p50']:6.2f}ms  "
        f"p95={r['p95']:9.2f}ms  peakRSS={r['rss']}KB"
    )


def main():
    app = sys.argv[1]
    parent = sys.argv[2] if len(sys.argv) > 2 else "/tmp"

    def interrupted(signum, frame):
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, interrupted)
    with tempfile.TemporaryDirectory(prefix="magma-bench-", dir=parent) as run_dir:
        def report(profile, mode, *load):
            try:
                result = drive(app, run_dir, mode, *load)
            except WorkloadError as error:
                sys.exit(f"magma_compare: {profile} workload, mode={mode}: {error}")
            row(mode, result)

        print("== FAST: 3000 short requests, 40 concurrent, no stalls ==")
        for m in ("worker", "magma"):
            report("FAST", m, 3000, 40, 0, 5000, 0, 0)
        print("== STALL: 4 slow readers (256KB resp) + 200 fast, 20 concurrent (fast-request stats) ==")
        for m in ("worker", "magma"):
            report("STALL", m, 200, 20, 4, 15000, 256000, 2048)


if __name__ == "__main__":
    main()
