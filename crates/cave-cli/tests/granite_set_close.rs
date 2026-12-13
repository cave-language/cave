//! ADR 0156: `set_close` makes `send_response` answer with `Connection: close`
//! even when the request allowed keep-alive, and `response_keep` tells the
//! serving loop to stop. Found by the notes-service evaluation (2026-12-08):
//! the typed layer had no way to end a kept-alive connection politely; the
//! records app sent `Connection: keep-alive` on its last allowed request and
//! then closed anyway.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

// Serves ONE connection. `GET /` answers normally; `GET /bye` answers with
// set_close. After the loop it prints how many requests it answered and whether
// the last `response_keep` was true, then exits.
const SERVER: &str = r#"use granite::listen
use granite::port_of
use granite::accept_conn
use granite::close_conn
use granite::conn_plain
use granite::append_decimal
use granite::add_route
use granite::read_typed_request
use granite::request_route
use granite::response_keep
use granite::set_close
use granite::new_response
use granite::send_response
use granite::Route
use granite::ReadResult
use granite::RouteMatch

fn main() -> i32 {
    let lfd = listen(0)
    if lfd < 0 { return 1 }
    var line: bytes = seq_new()
    append_decimal(&mut line, port_of(lfd) as i64)
    push(line, 10)
    let w = fs::write_all(1, &line)
    var routes: [Route] = seq_new()
    let get = "GET"
    let root = "/"
    let bye = "/bye"
    add_route(&mut routes, &get, &root, 1)
    add_route(&mut routes, &get, &bye, 2)
    let fd = accept_conn(lfd)
    if fd < 0 { return 1 }
    let conn = conn_plain(fd)
    var carry: bytes = seq_new()
    var first = true
    var open = true
    var answered = 0
    var last_keep = 0
    let text = "text/plain"
    while open {
        match read_typed_request(&conn, 5000, 5000, first, 65536, &mut carry, &routes) {
            Ready(req) => {
                var body: bytes = seq_new()
                let ok = "ok\n"
                std::append_str(&mut body, &ok)
                var resp = new_response(200, &text, body)
                match request_route(&req) {
                    Matched(id) => { if id == 2 { set_close(&mut resp) } }
                    NoMatch => {}
                }
                let r = send_response(&conn, 5000, &req, &resp)
                answered = answered + 1
                open = r == 0 && response_keep(&req, &resp)
                if open { last_keep = 1 } else { last_keep = 0 }
            }
            Failed(f) => { open = false }
        }
        first = false
    }
    let c = close_conn(fd)
    let l = close_conn(lfd)
    var out: bytes = seq_new()
    append_decimal(&mut out, answered as i64)
    push(out, 32)
    append_decimal(&mut out, last_keep as i64)
    push(out, 10)
    let w2 = fs::write_all(1, &out)
    return 0
}
"#;

fn read_response(r: &mut BufReader<TcpStream>) -> String {
    let mut head = String::new();
    loop {
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        if line == "\r\n" || line.is_empty() {
            break;
        }
        head.push_str(&line);
    }
    let n: usize = head
        .lines()
        .find_map(|l| l.strip_prefix("Content-Length: "))
        .expect("Content-Length")
        .trim()
        .parse()
        .unwrap();
    let mut body = vec![0u8; n];
    r.read_exact(&mut body).unwrap();
    assert_eq!(body, b"ok\n");
    head
}

#[test]
fn set_close_ends_a_kept_alive_connection_with_connection_close() {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    if !Command::new(cc)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("granite-set-close-{}", std::process::id()));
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

    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut w = s.try_clone().unwrap();
    let mut r = BufReader::new(s);
    // A normal keep-alive exchange first.
    w.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let head = read_response(&mut r);
    assert!(head.contains("Connection: keep-alive\r\n"), "{head}");
    // The handler calls set_close: the client is told, and the server closes.
    w.write_all(b"GET /bye HTTP/1.1\r\nHost: x\r\n\r\n")
        .unwrap();
    let head = read_response(&mut r);
    assert!(head.starts_with("HTTP/1.1 200 "), "{head}");
    assert!(head.contains("Connection: close\r\n"), "{head}");
    assert!(!head.contains("keep-alive"), "{head}");
    let mut rest = Vec::new();
    r.read_to_end(&mut rest).unwrap();
    assert!(rest.is_empty(), "the server closed after the response");

    let mut summary = String::new();
    out.read_line(&mut summary).unwrap();
    assert_eq!(summary, "2 0\n", "two answers; response_keep was false");
    let st = child.wait().unwrap();
    assert_eq!(st.code(), Some(0));
}
