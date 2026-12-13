use std::process::Command;

/// Drive `bench/magma_compare.py` against a loopback fixture server that closes or
/// truncates selected responses: an incomplete workload must never be summarized.
#[test]
fn comparison_rejects_incomplete_client_samples() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = r#"
import os, pathlib, subprocess, sys, tempfile

root = pathlib.Path(sys.argv[1])
SERVER = r'''
import os, pathlib, socket, sys, threading
mode, portfile, target, extra = sys.argv[1], pathlib.Path(sys.argv[2]), int(sys.argv[3]), int(sys.argv[5])
with open(os.environ["PID_LOG"], "a") as log:
    log.write(f"{os.getpid()}\n")
fault, fault_mode, profile, victim = os.environ["FAULT"].split(",")
listener = socket.socket()
listener.bind(("127.0.0.1", 0))
listener.listen(128)
pending = portfile.with_suffix(".tmp")
pending.write_text(str(listener.getsockname()[1]))
pending.rename(portfile)

def handle(c, index):
    with c:
        request = b""
        while b"\r\n\r\n" not in request:
            data = c.recv(4096)
            if not data:
                return
            request += data
        body = b"magma\n" + b"." * extra
        head = b"HTTP/1.0 200 OK\r\nContent-Length: %d\r\nConnection: close\r\n\r\n" % len(body)
        response = head + body
        # Slow readers connect first, so STALL connections 0..3 are the slow ones.
        selected = (mode == fault_mode and profile == ("STALL" if extra else "FAST")
                    and (index < 4 if victim == "slow" else index == 10))
        if selected:
            response = {
                "close": b"",
                "header": head[:20],
                "body": response[:-3],
                "status": response.replace(b"200 OK", b"500 NO"),
                "nolength": b"HTTP/1.0 200 OK\r\n\r\nmagma\n",
            }[fault]
        try:
            c.sendall(response)
        except OSError:
            pass

threads = []
for index in range(target):
    connection, _ = listener.accept()
    thread = threading.Thread(target=handle, args=(connection, index))
    thread.start()
    threads.append(thread)
for thread in threads:
    thread.join()
'''

def dead(pid):
    try: os.kill(pid, 0)
    except ProcessLookupError: return True
    return False

with tempfile.TemporaryDirectory() as tmp:
    tmp = pathlib.Path(tmp)
    parent = tmp / 'runs'
    parent.mkdir()
    app = tmp / 'server.py'
    app.write_text('#!' + sys.executable + '\n' + SERVER)
    app.chmod(0o755)

    def run(spec):
        log = tmp / 'pids'
        log.write_text('')
        env = dict(os.environ, FAULT=spec, PID_LOG=str(log), PYTHONDONTWRITEBYTECODE='1')
        result = subprocess.run(
            [sys.executable, str(root / 'bench/magma_compare.py'), str(app), str(parent)],
            env=env, capture_output=True, text=True, timeout=120)
        assert not list(parent.iterdir()), spec
        pids = [int(p) for p in log.read_text().split()]
        assert pids and all(dead(p) for p in pids), (spec, pids)
        return result

    def rows(result):
        return [line for line in result.stdout.splitlines() if 'tput=' in line]

    ok = run('none,none,none,none')
    assert ok.returncode == 0 and not ok.stderr, ok.stderr
    assert [r.split()[0] for r in rows(ok)] == ['worker', 'magma', 'worker', 'magma'], ok.stdout
    for r in rows(ok):
        assert all(k in r for k in ('tput=', 'req/s', 'p50=', 'p95=', 'peakRSS=')), r

    # (fault, mode, profile, client kind, rows from workloads completed earlier)
    cases = [
        ('close', 'worker', 'FAST', 'fast', 0),
        ('header', 'worker', 'FAST', 'fast', 0),
        ('body', 'magma', 'FAST', 'fast', 1),
        ('status', 'worker', 'FAST', 'fast', 0),
        ('nolength', 'worker', 'FAST', 'fast', 0),
        ('body', 'worker', 'STALL', 'fast', 2),
        ('close', 'worker', 'STALL', 'slow', 2),
        ('body', 'magma', 'STALL', 'slow', 3),
    ]
    for fault, mode, profile, kind, complete in cases:
        spec = f'{fault},{mode},{profile},{kind}'
        result = run(spec)
        assert result.returncode != 0, spec
        assert len(rows(result)) == complete, (spec, result.stdout)
        expected = f'magma_compare: {profile} workload, mode={mode}: {kind} client failed'
        assert result.stderr.startswith(expected), (spec, result.stderr)
        assert result.stderr.count('\n') == 1 and len(result.stderr) < 500, (spec, result.stderr)
"#;
    let status = Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(root)
        .status()
        .expect("run Python fixture");
    assert!(status.success());
}
