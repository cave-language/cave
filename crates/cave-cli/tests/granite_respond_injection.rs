//! `granite::respond` refuses a reason phrase or content type that could inject
//! response headers (CR/LF or another control byte) and a status that is not
//! three digits, returning -2 with nothing written; a valid response is
//! unchanged. Found in review of 0ce149a: `respond` used to append both strings
//! verbatim between CRLFs.
use std::io::Read;
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

const FIXTURE: &str = r#"use args::get
use fs::create_file
use fs::write_file
use granite::listen
use granite::port_of
use granite::accept_conn
use granite::close_conn
use granite::conn_plain
use granite::append_decimal
use granite::respond

fn main() -> i32 {
    var path: bytes = seq_new()
    if !get(1, &mut path) || !is_utf8(path) { return 2 }
    let p = to_str(path)
    let fd = listen(0)
    if fd < 0 { return 1 }
    var port: bytes = seq_new()
    append_decimal(&mut port, port_of(fd) as i64)
    match create_file(&p) {
        Ok(f) => { let _w = write_file(&f, &port) }
        Err(_e) => { return 3 }
    }
    let client = accept_conn(fd)
    if client < 0 { return 4 }
    let c = conn_plain(client)
    let empty: bytes = seq_new()
    let ok = "OK"
    let ct = "text/plain"
    let bad_reason = "OK\x0d\x0aX-Evil: reason"
    let bad_ct = "text/plain\x0d\x0aX-Evil: type"
    let nul_ct = "text/plain\x00x"
    let lead = " OK"
    var out: bytes = seq_new()
    std::append_i64_decimal(&mut out, respond(&c, 2000, 200, &bad_reason, &ct, &empty, false) as i64)
    std::append_i64_decimal(&mut out, respond(&c, 2000, 200, &ok, &bad_ct, &empty, false) as i64)
    std::append_i64_decimal(&mut out, respond(&c, 2000, 200, &ok, &nul_ct, &empty, false) as i64)
    std::append_i64_decimal(&mut out, respond(&c, 2000, 200, &lead, &ct, &empty, false) as i64)
    std::append_i64_decimal(&mut out, respond(&c, 2000, 99, &ok, &ct, &empty, false) as i64)
    std::append_i64_decimal(&mut out, respond(&c, 2000, 1000, &ok, &ct, &empty, false) as i64)
    let _w = respond(&c, 2000, 200, &ok, &ct, &out, false)
    let _c = close_conn(client)
    let _l = close_conn(fd)
    return 0
}
"#;

#[test]
fn respond_rejects_header_injection_and_bad_status() {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    if !Command::new(cc)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("respond-injection-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.cave");
    let exe = dir.join("fixture");
    let portfile = dir.join("port");
    let _ = std::fs::remove_file(&portfile);
    std::fs::write(&source, FIXTURE).unwrap();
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
        "fixture build failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    struct Server(std::process::Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let _server = Server(
        Command::new(exe)
            .arg(&portfile)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut port = None;
    for _ in 0..500 {
        if let Ok(s) = std::fs::read_to_string(&portfile) {
            if let Ok(p) = s.trim().parse::<u16>() {
                port = Some(p);
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let port = port.expect("server port");
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    // The fixture answers without reading a request (sending one it never reads
    // would make its close a reset), so the client only reads.
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    // Exactly one response: the rejected calls wrote nothing.
    assert_eq!(response.matches("HTTP/1.1").count(), 1, "{response:?}");
    assert!(!response.contains("X-Evil"), "{response:?}");
    let (head, body) = response.split_once("\r\n\r\n").expect("HTTP response");
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{response:?}");
    assert!(
        head.contains("\r\nContent-Type: text/plain\r\n"),
        "{response:?}"
    );
    assert_eq!(body, "-2-2-2-2-2-2");
}
