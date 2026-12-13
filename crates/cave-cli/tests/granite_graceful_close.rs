//! ADR 0157: `close_conn_graceful` shuts down writing, drains input for a
//! bounded time, then closes. The client reads a clean end-of-stream; an idle
//! client costs about 100 ms, a client that keeps sending at most `linger_ms`,
//! and a client that already closed almost nothing.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

// Accepts three connections in turn, closes each gracefully with a 1500 ms
// linger, and prints how long each close took, in milliseconds.
const SERVER: &str = r#"use granite::listen
use granite::port_of
use granite::accept_conn
use granite::close_conn
use granite::close_conn_graceful
use granite::append_decimal
use net::monotonic_millis

fn main() -> i32 {
    let lfd = listen(0)
    if lfd < 0 { return 1 }
    var line: bytes = seq_new()
    append_decimal(&mut line, port_of(lfd) as i64)
    push(line, 10)
    let w = fs::write_all(1, &line)
    var k = 0
    while k < 3 {
        let fd = accept_conn(lfd)
        if fd < 0 { return 1 }
        let t0 = monotonic_millis()
        let c = close_conn_graceful(fd, 1500)
        var out: bytes = seq_new()
        append_decimal(&mut out, monotonic_millis() - t0)
        push(out, 10)
        let w2 = fs::write_all(1, &out)
        k = k + 1
    }
    let l = close_conn(lfd)
    return 0
}
"#;

#[test]
fn graceful_close_bounds_its_linger() {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    if !Command::new(cc)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("granite-graceful-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("server.cave");
    let exe = dir.join("server");
    std::fs::write(&source, SERVER).unwrap();
    let granite = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/granite/src");
    let output = Command::new(env!("CARGO_BIN_EXE_cave"))
        .arg("build")
        .arg("--dep")
        .arg(format!("granite={}", granite.display()))
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "build failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut child = Command::new(&exe)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut port = String::new();
    out.read_line(&mut port).unwrap();
    let port: u16 = port.trim().parse().expect("port line");
    let mut took = || -> u64 {
        let mut l = String::new();
        out.read_line(&mut l).unwrap();
        l.trim().parse().unwrap()
    };

    // 1. An idle client that keeps the connection open: it reads end-of-stream
    //    at once (the write side is shut down), and the server gives up after
    //    about 100 ms without input.
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let t = Instant::now();
    let mut b = [0u8; 16];
    assert_eq!(s.read(&mut b).unwrap(), 0, "end-of-stream, not a reset");
    assert!(t.elapsed() < Duration::from_millis(1000));
    let ms = took();
    assert!((50..1000).contains(&ms), "idle client: {ms} ms");
    drop(s);

    // 2. A client that keeps sending: the drain is bounded by linger_ms.
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
    let stop = Instant::now() + Duration::from_millis(3000);
    let mut w = s.try_clone().unwrap();
    // Send once before the thread starts and then every 5 ms, so a stalled
    // sender thread is unlikely to leave a 100 ms gap that ends the drain early.
    w.write_all(b"xxxxxxxx").unwrap();
    let sender = std::thread::spawn(move || {
        while Instant::now() < stop {
            if w.write_all(b"xxxxxxxx").is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let ms = took();
    assert!((1400..2900).contains(&ms), "sending client: {ms} ms");
    sender.join().unwrap();
    drop(s);

    // 3. A client that already closed: the drain sees end-of-stream at once.
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    drop(s);
    let ms = took();
    assert!(ms < 100, "closed client: {ms} ms");

    let st = child.wait().unwrap();
    assert_eq!(st.code(), Some(0));
}
