use std::process::Command;

#[test]
fn comparison_runs_isolate_and_clean_up_owned_servers() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = r#"
import os, pathlib, signal, subprocess, sys, tempfile, time

root = pathlib.Path(sys.argv[1])
with tempfile.TemporaryDirectory() as tmp:
    parent = pathlib.Path(tmp)
    sentinel = parent / 'magma_bench_worker.port'
    sentinel.write_text('untouched')
    fixture = parent / 'server.py'
    fixture.write_text('''#!/usr/bin/env python3
import os, pathlib, sys, time
p = pathlib.Path(sys.argv[2])
(p.parent / "pid").write_text(str(os.getpid()))
if os.environ.get("FAIL_START"):
    pathlib.Path(os.environ["PID_LOG"]).write_text(str(os.getpid()))
    p.write_text("invalid")
else:
    p.write_text(str(10000 + os.getpid() % 50000))
while True: time.sleep(1)
''')
    fixture.chmod(0o755)
    benchmark = root / 'bench/magma_compare.py'
    def launch(env=None):
        runner = "import importlib.util,sys,time; sys.dont_write_bytecode=True; s=importlib.util.spec_from_file_location('bench',sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); m.measure=lambda srv,port,*args: (port == 10000 + srv.pid % 50000 or sys.exit(9)) and time.sleep(60); sys.argv=sys.argv[1:]; m.main()"
        return subprocess.Popen([sys.executable, '-c', runner, str(benchmark), str(fixture), tmp],
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env)
    def wait_for(predicate):
        for _ in range(500):
            result = predicate()
            if result: return result
            time.sleep(.01)
        raise AssertionError('timed out waiting for fixture')
    def dirs(): return list(parent.glob('magma-bench-*'))
    def dead(pid):
        try: os.kill(pid, 0)
        except ProcessLookupError: return True
        return False
    runs = []
    pids = []
    try:
        runs = [launch(), launch()]
        paths = wait_for(lambda: dirs() if len(dirs()) == 2 and all((d / 'pid').exists() and (d / 'worker.port').exists() for d in dirs()) else None)
        assert paths[0] != paths[1]
        pids = [int((d / 'pid').read_text()) for d in paths]
        # Identify the owner by terminating one benchmark, then observe its sibling.
        runs[0].send_signal(signal.SIGTERM)
        runs[0].wait(timeout=10)
        remaining = wait_for(lambda: dirs() if len(dirs()) == 1 else None)[0]
        assert int((remaining / 'worker.port').read_text()) > 0
        assert len([pid for pid in pids if dead(pid)]) == 1
        assert runs[1].poll() is None
        runs[1].send_signal(signal.SIGTERM)
        runs[1].wait(timeout=10)
        assert not dirs() and all(dead(pid) for pid in pids)
        env = os.environ.copy()
        env['FAIL_START'] = '1'
        env['PID_LOG'] = str(parent / 'failed-pid')
        # The fixture records its pid outside the port file before triggering an error.
        failed = launch(env)
        runs.append(failed)
        # A separate log records the pid even if cleanup is immediate.
        failed.wait(timeout=10)
        assert failed.returncode != 0 and not dirs()
        assert dead(int((parent / 'failed-pid').read_text()))
        assert sentinel.read_text() == 'untouched'
    finally:
        for run in runs:
            if run.poll() is None:
                run.send_signal(signal.SIGTERM)
                run.wait(timeout=10)
"#;
    let status = Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(root)
        .status()
        .expect("run Python fixture");
    assert!(status.success());
}
