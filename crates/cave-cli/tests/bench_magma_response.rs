use std::process::Command;

#[test]
fn comparison_validates_fixed_responses_before_recording_samples() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = r#"
import importlib.util, pathlib, socket, sys, threading
sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location('bench', pathlib.Path(sys.argv[1]) / 'bench/magma_compare.py')
bench = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bench)

class Server:
    def communicate(self, timeout):
        pass

def run(response, extra, slow=False):
    listener = socket.socket()
    listener.bind(('127.0.0.1', 0))
    listener.listen(4)
    listener.settimeout(5)
    port = listener.getsockname()[1]
    def serve():
        try:
            conn, _ = listener.accept()
            with conn:
                conn.settimeout(5)
                conn.recv(4096)
                # Fragment header and body to exercise incremental validation.
                for start in range(0, len(response), 3):
                    try: conn.sendall(response[start:start + 3])
                    except OSError: break
        finally:
            listener.close()
    thread = threading.Thread(target=serve)
    thread.start()
    try:
        return bench.measure_clients(Server(), port, 0 if slow else 1, 1, 1 if slow else 0, [0], extra)
    finally:
        thread.join(timeout=5)
        assert not thread.is_alive()

def response(extra):
    body = b'magma\n' + b'.' * extra
    return b'HTTP/1.0 200 OK\r\nContent-Length: %d\r\nConnection: close\r\n\r\n' % len(body) + body

# Both modes use these same bytes; exercise the fast and slow client paths.
for mode in ('worker', 'magma'):
    for extra in (0, 12):
        result = run(response(extra), extra)
        assert set(result) == {'tput', 'p50', 'p95', 'rss'}, (mode, result)
        # slow_reader is also checked independently: a successful slow-only workload
        # has no fast latency samples for measure_clients to summarize.
        if extra:
            listener = socket.socket()
            listener.bind(('127.0.0.1', 0)); listener.listen(1); listener.settimeout(5)
            def serve_slow():
                conn, _ = listener.accept()
                with conn:
                    conn.settimeout(5); conn.recv(4096); conn.sendall(response(extra))
                listener.close()
            t = threading.Thread(target=serve_slow); t.start()
            bench.slow_reader(listener.getsockname()[1], extra)
            t.join(timeout=5); assert not t.is_alive()

valid = response(0)
cases = [
    valid.replace(b'magma', b'wrong'),
    valid.replace(b'200 OK', b'500 NO'),
    valid.replace(b'Content-Length: 6', b'Content-Length: 5')[:-1],
    valid.replace(b'Content-Length: 6', b'Content-Length: 6\r\nContent-Length: 6'),
    valid.replace(b'Connection: close', b'broken header'),
    valid.replace(b'Connection: close', b'Transfer-Encoding: chunked'),
    valid[:-1], valid[:20], valid + b'x',
    valid.replace(b'Connection: close', b'X: ' + b'a' * 4096),
]
for bad in cases:
    try: run(bad, 0)
    except bench.WorkloadError: pass
    else: raise AssertionError('invalid response produced metrics')
# The large fixture's filler is also verified.
try: run(response(12)[:-1] + b'!', 12)
except bench.WorkloadError: pass
else: raise AssertionError('invalid filler produced metrics')
"#;
    let status = Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(root)
        .status()
        .expect("run loopback response fixtures");
    assert!(status.success());
}
