//! Granite's session and CSRF helpers (ADR 0100; design ADR 0098).
//!
//! `session_helpers_classify_compare_and_serialize` runs a pure Cave program over
//! the helpers: cookie classification, CSRF field comparison, `Origin` checks and
//! `Set-Cookie` validation. `session_helpers_on_real_requests` serves loopback
//! requests and checks the request-level wrappers and the exact `Set-Cookie`
//! line on the wire. Both skip cleanly without a C compiler.
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

fn have_cc() -> bool {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    Command::new(cc)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn granite_dep() -> String {
    let granite = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/granite/src");
    format!("granite={}", granite.display())
}

fn scratch(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("session-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Exits 0 when every case holds, else the number of the first failing case.
const PURE: &str = r#"use std::Result
use granite::SessionCookie
use granite::HeaderLookup
use granite::FormResult

fn text(s: &str) -> bytes {
    var out: bytes = seq_new()
    std::append_str(&mut out, s)
    return out
}

// 1 absent, 2 present, 3 invalid; 4 present but wrong id.
fn classify(header: str, want_id: &str) -> i32 {
    let h = text(&header)
    let cs = granite::parse_cookies(&h)
    match granite::session_cookie_in(&cs) {
        Absent => { return 1 }
        Invalid => { return 3 }
        Present(id) => {
            if std::bytes_eq_str(&id, want_id) { return 2 }
            return 4
        }
    }
}

// The same classification from a raw Cookie header value.
fn classify_header(h: &bytes, want_id: &str) -> i32 {
    match granite::session_cookie_in_header(h) {
        Absent => { return 1 }
        Invalid => { return 3 }
        Present(id) => {
            if std::bytes_eq_str(&id, want_id) { return 2 }
            return 4
        }
    }
}

// `tok` with the character at `at` replaced by byte `b`.
fn token_with(tok: &str, at: i32, b: u8) -> bytes {
    var out: bytes = seq_new()
    std::append_str(&mut out, tok)
    out[at] = b
    return out
}

fn csrf(body: str, expected: &str) -> bool {
    let b = text(&body)
    let e = text(expected)
    match granite::parse_form(&b, 16, 256) {
        Parsed(f) => { return granite::csrf_matches(&f, &e) }
        Rejected(_) => { return false }
    }
}

fn main() -> i32 {
    let tok = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
    let empty0 = ""
    let abc0 = "abc"
    // Cookie classification.
    if classify("", &tok) != 1 { return 10 }
    if classify("theme=dark", &tok) != 1 { return 11 }
    if classify("theme=dark; __Host-sid=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", &tok) != 2 { return 12 }
    if classify("__Host-sid=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef; __Host-sid=f123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", &tok) != 3 { return 13 }
    if classify("__Host-sid=0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef", &tok) != 3 { return 14 }
    if classify("__Host-sid=0123456789abcdef", &tok) != 3 { return 15 }
    if classify("__Host-sid=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0", &tok) != 3 { return 16 }
    if classify("__Host-sid=", &tok) != 3 { return 17 }
    if classify("__host-sid=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", &tok) != 1 { return 18 }
    if classify("sid=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", &tok) != 1 { return 19 }
    // CSRF field check.
    if !csrf("title=a&csrf=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", &tok) { return 20 }
    if csrf("title=a&csrf=f123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", &tok) { return 21 }
    if csrf("title=a", &tok) { return 22 }
    if csrf("csrf=", &empty0) { return 23 }
    if csrf("csrf=abc", &abc0) { return 24 }
    if csrf("csrf=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde", &tok) { return 25 }
    if csrf("csrf=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef&csrf=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", &tok) { return 26 }
    // Origin check.
    let app = "https://app.example"
    let ct = "text/plain"
    if !granite::origin_value_allowed(HeaderLookup::Absent, &app) { return 30 }
    if granite::origin_value_allowed(HeaderLookup::Repeated, &app) { return 31 }
    if !granite::origin_value_allowed(HeaderLookup::One(text(&app)), &app) { return 32 }
    let evil = "https://evil.example"
    if granite::origin_value_allowed(HeaderLookup::One(text(&evil)), &app) { return 33 }
    let null = "null"
    if granite::origin_value_allowed(HeaderLookup::One(text(&null)), &app) { return 34 }
    let empty = ""
    if granite::origin_value_allowed(HeaderLookup::One(text(&empty)), &empty) { return 35 }
    let slash = "https://app.example/"
    if granite::origin_value_allowed(HeaderLookup::One(text(&slash)), &app) { return 36 }
    // Raw-header classification sees past the parser's cap and malformed pairs.
    let others = "a=1; "
    let sid = "__Host-sid="
    var h1: bytes = seq_new()
    var i = 0
    while i < 64 { std::append_str(&mut h1, &others); i = i + 1 }
    std::append_str(&mut h1, &sid)
    std::append_str(&mut h1, &tok)
    if classify_header(&h1, &tok) != 2 { return 50 }
    var h2: bytes = seq_new()
    std::append_str(&mut h2, &sid)
    std::append_str(&mut h2, &tok)
    let sep = "; "
    i = 0
    while i < 63 { std::append_str(&mut h2, &sep); let o = "a=1"; std::append_str(&mut h2, &o); i = i + 1 }
    std::append_str(&mut h2, &sep)
    std::append_str(&mut h2, &sid)
    std::append_str(&mut h2, &tok)
    if classify_header(&h2, &tok) != 3 { return 51 }
    var h3: bytes = seq_new()
    std::append_str(&mut h3, &sid)
    std::append_str(&mut h3, &tok)
    let bad = "; __Host-sid=bad\\val"
    std::append_str(&mut h3, &bad)
    if classify_header(&h3, &tok) != 3 { return 52 }
    var h4: bytes = seq_new()
    let spaced = " __Host-sid = "
    std::append_str(&mut h4, &spaced)
    std::append_str(&mut h4, &tok)
    if classify_header(&h4, &tok) != 2 { return 53 }
    let h5 = text(&empty0)
    if classify_header(&h5, &tok) != 1 { return 54 }
    // Token alphabet boundaries: '/', ':', '`', 'g', '@', 'G' and '0'-'1' neighbours.
    let edges = [47, 58, 96, 103, 64, 71]
    var e = 0
    while e < 6 {
        let t = token_with(&tok, 5, edges[e] as u8)
        if granite::is_session_token(&t) { return 55 }
        e = e + 1
    }
    let ok_edges = [48, 57, 97, 102]
    e = 0
    while e < 4 {
        let t = token_with(&tok, 5, ok_edges[e] as u8)
        if !granite::is_session_token(&t) { return 56 }
        e = e + 1
    }
    // An opaque origin is refused even when `allowed` is literally "null".
    if granite::origin_value_allowed(HeaderLookup::One(text(&null)), &null) { return 57 }
    // Cookie serialization: a well-formed id is accepted, anything else blocks the response.
    var good = granite::new_response(200, &ct, seq_new())
    granite::set_session_cookie(&mut good, &tok)
    if granite::check_response(&good) != 0 { return 40 }
    var cleared = granite::new_response(200, &ct, seq_new())
    granite::clear_session_cookie(&mut cleared)
    if granite::check_response(&cleared) != 0 { return 41 }
    var bad = granite::new_response(200, &ct, seq_new())
    let weird = "abc; Domain=evil.example"
    granite::set_session_cookie(&mut bad, &weird)
    if granite::check_response(&bad) != granite::rejected_cookie() { return 42 }
    if granite::session_token_chars() != 64 { return 43 }
    // A fresh token from crypto is accepted as a session id.
    match crypto::token_hex(32) {
        Ok(t) => {
            var r = granite::new_response(200, &ct, seq_new())
            granite::set_session_cookie(&mut r, &t)
            if granite::check_response(&r) != 0 { return 44 }
        }
        Err(_) => { return 45 }
    }
    return 0
}
"#;

#[test]
fn session_helpers_classify_compare_and_serialize() {
    if !have_cc() {
        return;
    }
    let dir = scratch("pure");
    let source = dir.join("main.cave");
    std::fs::write(&source, PURE).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_cave"))
        .arg("run")
        .arg("--dep")
        .arg(granite_dep())
        .arg(&source)
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "first failing case is the exit code; stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

const FIXTURE: &str = r#"use args::get
use fs::create_file
use fs::write_file
use granite::listen
use granite::port_of
use granite::accept_conn
use granite::close_conn
use granite::conn_plain
use granite::append_decimal
use granite::append_str
use granite::read_typed_request
use granite::Route
use granite::ReadResult
use granite::SessionCookie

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
    let app = "http://127.0.0.1"
    let ct = "text/plain"
    var running = true
    while running {
        let client = accept_conn(fd)
        if client < 0 { running = false } else {
            let c = conn_plain(client)
            var carry: bytes = seq_new()
            var routes: [Route] = seq_new()
            match read_typed_request(&c, 2000, 2000, true, 64, &mut carry, &routes) {
                Ready(req) => {
                    var body: bytes = seq_new()
                    match granite::request_session_cookie(&req) {
                        Absent => { let s = "absent"; append_str(&mut body, &s) }
                        Invalid => { let s = "invalid"; append_str(&mut body, &s) }
                        Present(id) => { let s = "present:"; append_str(&mut body, &s); granite::append_bytes(&mut body, &id) }
                    }
                    if granite::origin_allowed(&req, &app) {
                        let s = "|origin-ok"; append_str(&mut body, &s)
                    } else {
                        let s = "|origin-denied"; append_str(&mut body, &s)
                    }
                    var resp = granite::new_response(200, &ct, body)
                    match crypto::token_hex(32) {
                        Ok(t) => { granite::set_session_cookie(&mut resp, &t) }
                        Err(_) => { return 4 }
                    }
                    let _s = granite::send_response(&c, 2000, &req, &resp)
                }
                Failed(_f) => {}
            }
            let _c = close_conn(client)
        }
    }
    let _c = close_conn(fd)
    return 0
}
"#;

#[test]
fn session_helpers_on_real_requests() {
    if !have_cc() {
        return;
    }
    let dir = scratch("wire");
    let source = dir.join("main.cave");
    let exe = dir.join("fixture");
    let portfile = dir.join("port");
    let _ = std::fs::remove_file(&portfile);
    std::fs::write(&source, FIXTURE).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cave"))
        .arg("build")
        .arg("--dep")
        .arg(granite_dep())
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
    let id = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let mut issued = Vec::new();
    for (headers, expected) in [
        (String::new(), "absent|origin-ok".to_string()),
        (
            format!("Cookie: theme=dark; __Host-sid={id}\r\n"),
            format!("present:{id}|origin-ok"),
        ),
        (
            format!("Cookie: __Host-sid={id}\r\nCookie: __Host-sid={id}\r\n"),
            "invalid|origin-ok".to_string(),
        ),
        (
            "Cookie: __Host-sid=attacker-chosen\r\n".to_string(),
            "invalid|origin-ok".to_string(),
        ),
        (
            "Origin: http://127.0.0.1\r\n".to_string(),
            "absent|origin-ok".to_string(),
        ),
        (
            "Origin: https://evil.example\r\n".to_string(),
            "absent|origin-denied".to_string(),
        ),
        (
            "Origin: null\r\n".to_string(),
            "absent|origin-denied".to_string(),
        ),
        (
            "Origin: http://127.0.0.1\r\nOrigin: http://127.0.0.1\r\n".to_string(),
            "absent|origin-denied".to_string(),
        ),
    ] {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        write!(
            stream,
            "GET / HTTP/1.1\r\nHost: localhost\r\n{headers}Connection: close\r\n\r\n"
        )
        .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        let (head, body) = response.split_once("\r\n\r\n").expect("HTTP response");
        assert!(head.starts_with("HTTP/1.1 200"), "{response:?}");
        assert_eq!(body, expected, "headers: {headers:?}");
        let cookie: Vec<&str> = head
            .split("\r\n")
            .filter(|l| l.to_ascii_lowercase().starts_with("set-cookie:"))
            .collect();
        assert_eq!(cookie.len(), 1, "{head}");
        let value = cookie[0]["set-cookie:".len()..].trim();
        let (pair, attrs) = value.split_once("; ").expect("attributes");
        assert_eq!(attrs, "Path=/; Secure; HttpOnly; SameSite=Lax");
        let token = pair.strip_prefix("__Host-sid=").expect("cookie name");
        assert_eq!(token.len(), 64);
        assert!(token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        issued.push(token.to_string());
    }
    issued.sort();
    issued.dedup();
    assert_eq!(
        issued.len(),
        8,
        "every response issued a distinct session id"
    );
}
