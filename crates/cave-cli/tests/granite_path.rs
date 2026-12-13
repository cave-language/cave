//! `granite::path_is` and `has_query` through accepted HTTP requests.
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
use granite::path_is
use granite::has_query
use granite::append_decimal
use granite::respond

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
        Ready(req) => {
            push(out, if_byte(path_is(&req, "/records.tsv")))
            push(out, if_byte(has_query(&req)))
        }
        Failed(f) => { push(out, 101) }
    }
    let ct = "text/plain"
    let reason = "OK"
    let w = respond(&conn, 5000, 200, &reason, &ct, &out, false)
    let c = close_conn(client)
    let c2 = close_conn(fd)
    return 0
}

fn if_byte(b: bool) -> u8 {
    if b {
        return 49
    }
    return 48
}
"#;

fn fixture() -> &'static PathBuf {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    EXE.get_or_init(|| {
        let dir =
            PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("path-{}", std::process::id()));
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
fn path_is_ignores_the_query_and_has_query_sees_it() {
    if !Command::new(std::env::var("CC").unwrap_or_else(|_| "cc".into()))
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let cases: &[(&str, &[u8])] = &[
        ("/records.tsv", b"10"),
        ("/records.tsv?", b"11"),
        ("/records.tsv?x=1", b"11"),
        ("/records.tsvx", b"00"),
        ("/records.tsv/", b"00"),
        ("/records", b"00"),
        ("/records?x", b"01"),
        ("http://x/records.tsv", b"00"),
    ];
    for (i, (target, expected)) in cases.iter().enumerate() {
        assert_eq!(request(target, i), *expected, "{target}");
    }
}
