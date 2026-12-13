//! Native loopback coverage for the typed request Content-Type accessors.
use std::io::{Read, Write};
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
use granite::append_str
use granite::read_typed_request
use granite::request_content_type
use granite::request_media_type_is
use granite::respond
use granite::Route
use granite::ReadResult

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
    var running = true
    while running {
        let client = accept_conn(fd)
        if client < 0 { running = false } else {
            let c = conn_plain(client)
            var carry: bytes = seq_new()
            var routes: [Route] = seq_new()
            match read_typed_request(&c, 2000, 2000, true, 64, &mut carry, &routes) {
                Ready(req) => {
                    var value = request_content_type(&req)
                    let media = "application/x-www-form-urlencoded"
                    if request_media_type_is(&req, &media) { let yes = "|true"; append_str(&mut value, &yes) } else { let no = "|false"; append_str(&mut value, &no) }
                    let reason = "OK"
                    let ct = "text/plain"
                    let _w = respond(&c, 2000, 200, &reason, &ct, &value, false)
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
fn content_type_values_and_media_types() {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    if !Command::new(cc)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("content-type-{}", std::process::id()));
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
    for (headers, expected) in [
        ("", "|false"),
        ("Content-Type: application/x-www-form-urlencoded\r\n", "application/x-www-form-urlencoded|true"),
        ("content-TYPE: Application/X-WWW-Form-Urlencoded\r\n", "Application/X-WWW-Form-Urlencoded|true"),
        ("Content-Type: application/x-www-form-urlencoded; charset=utf-8\r\n", "application/x-www-form-urlencoded; charset=utf-8|true"),
        ("Content-Type: \t application/x-www-form-urlencoded \t; charset=utf-8 \t\r\n", "application/x-www-form-urlencoded \t; charset=utf-8|true"),
        ("Content-Type: text/plain\r\n", "text/plain|false"),
        ("Content-Type: application/x-www-form-urlencodedx\r\n", "application/x-www-form-urlencodedx|false"),
        ("Content-Type: application/x-www-form-urlencoded\r\ncontent-type: application/x-www-form-urlencoded\r\n", "|false"),
        ("Content-Type: \r\nContent-Type: application/x-www-form-urlencoded\r\n", "|false"),
    ] {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(stream, "GET / HTTP/1.1\r\nHost: localhost\r\n{headers}Connection: close\r\n\r\n").unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        let (head, body) = response.split_once("\r\n\r\n").expect("HTTP response");
        assert!(head.starts_with("HTTP/1.1 200"), "{response:?}");
        assert_eq!(body, expected, "headers: {headers:?}");
    }
}
