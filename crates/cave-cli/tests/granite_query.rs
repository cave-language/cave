//! Native query decoding through accepted HTTP requests.
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

const SOURCE: &str = r#"use args::get
use fs::create_file
use fs::write_file
use granite::listen
use granite::port_of
use granite::accept_conn
use granite::close_conn
use granite::conn_plain
use granite::Route
use granite::read_typed_request
use granite::ReadResult
use granite::parse_query
use granite::FormResult
use granite::form_len
use granite::form_name_at
use granite::form_value_at
use granite::form_required
use granite::append_str
use granite::append_bytes
use granite::append_decimal
use granite::respond
use std::Result

fn main() -> i32 {
    var path: bytes = seq_new()
    let ok = get(1, &mut path)
    if !ok || !is_utf8(path) { return 2 }
    let p = to_str(path)
    let fd = listen(0)
    var port: bytes = seq_new()
    append_decimal(&mut port, port_of(fd) as i64)
    match create_file(&p) {
        Ok(f) => { let w = write_file(&f, &port) }
        Err(e) => { return 3 }
    }
    let client = accept_conn(fd)
    let conn = conn_plain(client)
    var carry: bytes = seq_new()
    var routes: [Route] = seq_new()
    var out: bytes = seq_new()
    match read_typed_request(&conn, 5000, 5000, true, 0, &mut carry, &routes) {
        Ready(request) => {
            var req = request
            var mode: bytes = seq_new()
            let has_mode = get(2, &mut mode)
            if has_mode && len(mode) > 0 {
                let invalid = "/p?a=%GG"
                req.target = to_bytes(invalid)
            }
            match parse_query(&req, 2, 8) {
                Rejected(code) => {
                    let prefix = "err="
                    append_str(&mut out, &prefix)
                    append_decimal(&mut out, code as i64)
                }
                Parsed(form) => {
                    let prefix = "count="
                    append_str(&mut out, &prefix)
                    append_decimal(&mut out, form_len(&form) as i64)
                    var i = 0
                    while i < form_len(&form) {
                        push(out, 10)
                        let n = form_name_at(&form, i)
                        let v = form_value_at(&form, i)
                        append_bytes(&mut out, &n)
                        push(out, 61)
                        append_bytes(&mut out, &v)
                        i = i + 1
                    }
                    let key = "utf"
                    match form_required(&form, &key) {
                        Ok(v) => {}
                        Err(e) => {
                            if e != 5 {
                                let prefix = "\ntext_err="
                                append_str(&mut out, &prefix)
                                append_decimal(&mut out, e as i64)
                            }
                        }
                    }
                }
            }
        }
        Failed(f) => { let s = "read_error"; append_str(&mut out, &s) }
    }
    let ct = "text/plain"
    let reason = "OK"
    let w = respond(&conn, 5000, 200, &reason, &ct, &out, false)
    let c = close_conn(client)
    let c2 = close_conn(fd)
    return 0
}
"#;

fn fixture() -> &'static PathBuf {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    EXE.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("query-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("main.cave");
        std::fs::write(&source, SOURCE).unwrap();
        let exe = dir.join("fixture");
        let granite = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/granite/src");
        let output = Command::new(env!("CARGO_BIN_EXE_cave"))
            .args(["build", "--dep"])
            .arg(format!("granite={}", granite.display()))
            .arg(source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        exe
    })
}

fn request(target: &str, index: usize) -> Vec<u8> {
    let portfile = fixture().parent().unwrap().join(format!("port-{index}"));
    let _ = std::fs::remove_file(&portfile);
    let mut child = Command::new(fixture())
        .arg(&portfile)
        .arg(if target == "/mutate" { "invalid" } else { "" })
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let port = (0..500)
        .find_map(|_| {
            if let Ok(s) = std::fs::read_to_string(&portfile) {
                if let Ok(port) = s.parse::<u16>() {
                    return Some(port);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
            None
        })
        .expect("server port");
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "GET {target} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    assert!(child.wait().unwrap().success());
    response
        .split(|&b| b == b'\n')
        .skip_while(|line| *line != b"\r")
        .skip(1)
        .flatten()
        .copied()
        .collect()
}

#[test]
fn queries_on_real_requests() {
    if !Command::new(std::env::var("CC").unwrap_or_else(|_| "cc".into()))
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let cases: &[(&str, &[u8])] = &[
        ("/p?a=1&b=x%26y", b"count=2a=1b=x&y"),
        ("/p?a=x%3Dy%3Fz+q", b"count=1a=x=y?z q"),
        ("/p?a=1&%61=2", b"err=4"),
        ("/p?utf=%FF", b"count=1utf=\xfftext_err=6"),
        ("/p?a=1&b=2&c=3", b"err=2"),
        ("/p?a=123456789", b"err=3"),
        ("/p", b"count=0"),
        ("/p?", b"count=0"),
        ("/p?a&&b", b"err=1"),
        ("/p?a=%GG", b"read_error"),
        ("/mutate", b"err=1"),
    ];
    for (i, (target, expected)) in cases.iter().enumerate() {
        assert_eq!(request(target, i), *expected, "{target}");
    }
}
