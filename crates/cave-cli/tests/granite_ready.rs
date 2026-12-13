//! ADR 0210: `granite::buffered_request_ready` agrees with the reader. A
//! fixture pre-fills `carry` from a file, prints the helper's answer, then
//! calls `read_request_body` on a connection whose client sends nothing more.
//! When the helper says 1 the reader must return at once with something other
//! than 408 or 0; when it says 0 the reader must wait out its deadline (408).
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const SOURCE: &str = r#"use std::Result
use granite::Conn

fn arg(i: i32) -> bytes {
    var b: bytes = seq_new()
    let ok = args::get(i, &mut b)
    return b
}

fn main() -> i32 {
    let portfile = arg(1)
    let carryfile = arg(2)
    let maxb = arg(3)
    var max_body = 0
    var i = 0
    while i < len(maxb) {
        max_body = max_body * 10 + (maxb[i] - 48) as i32
        i += 1
    }
    var carry: bytes = seq_new()
    match fs::read_all_bytes(&carryfile) {
        Ok(b) => { carry = b }
        Err(e) => { return 3 }
    }
    let ready = granite::buffered_request_ready(&carry, max_body)
    let fd = granite::listen(0)
    var port: bytes = seq_new()
    std::append_i64_decimal(&mut port, granite::port_of(fd) as i64)
    match fs::create_or_truncate_bytes(&portfile) {
        Ok(f) => { let w = fs::write_file(&f, &port) }
        Err(e) => { return 4 }
    }
    let client = granite::accept_conn(fd)
    let conn = granite::conn_plain(client)
    print(ready)
    if ready == 431 { return 0 }
    var method: bytes = seq_new()
    var target: bytes = seq_new()
    var body: bytes = seq_new()
    let st = granite::read_request_body(&conn, 1500, 1500, true, max_body, &mut carry, &mut method, &mut target, &mut body)
    print(st)
    return 0
}
"#;

fn fixture() -> Option<&'static PathBuf> {
    static EXE: OnceLock<Option<PathBuf>> = OnceLock::new();
    EXE.get_or_init(|| {
        let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
        if !Command::new(cc)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return None;
        }
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("ready-{}", std::process::id()));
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
        Some(exe)
    })
    .as_ref()
}

/// Run the fixture with `carry`; returns (helper, reader status or None, elapsed).
fn run(exe: &PathBuf, index: usize, carry: &[u8], max_body: u32) -> (i32, Option<i32>, Duration) {
    let dir = exe.parent().unwrap();
    let portfile = dir.join(format!("port-{index}"));
    let carryfile = dir.join(format!("carry-{index}"));
    let _ = std::fs::remove_file(&portfile);
    std::fs::write(&carryfile, carry).unwrap();
    let child = Command::new(exe)
        .arg(&portfile)
        .arg(&carryfile)
        .arg(max_body.to_string())
        .stdout(Stdio::piped())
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
    // Connect and send nothing; keep the connection open until the fixture exits.
    let stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let t0 = Instant::now();
    let out = child.wait_with_output().unwrap();
    let elapsed = t0.elapsed();
    drop(stream);
    assert!(out.status.success(), "fixture failed: {:?}", out.status);
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines().map(|l| l.parse::<i32>().unwrap());
    let helper = lines.next().unwrap();
    (helper, lines.next(), elapsed)
}

/// (label, carry, max_body, helper answer, reader status when the answer is 1)
type Case = (&'static str, Vec<u8>, u32, i32, Option<i32>);

#[test]
fn buffered_request_ready_agrees_with_the_reader() {
    let Some(exe) = fixture() else {
        return;
    };
    let mut big_header = b"GET / HTTP/1.1\r\nX: ".to_vec();
    big_header.extend(std::iter::repeat(b'a').take(9000));
    big_header.extend_from_slice(b"\r\n\r\n");
    let no_end = vec![b'a'; 8196];
    let at_cap = vec![b'a'; 8192];
    let cap_plus_3 = vec![b'a'; 8195];
    // 8190 bytes of header, then CR LF CR: 8193 bytes, no header end yet, but
    // one more LF would end it at 8190, within the cap (review AK).
    let mut partial_end = b"GET / HTTP/1.1\r\nX: ".to_vec();
    partial_end.resize(8190, b'a');
    partial_end.extend_from_slice(b"\r\n\r");
    let cases: Vec<Case> = vec![
        ("empty", b"".to_vec(), 64, 0, None),
        (
            "half header",
            b"GET / HTTP/1.1\r\nHost: x\r\n".to_vec(),
            64,
            0,
            None,
        ),
        (
            "get",
            b"GET / HTTP/1.1\r\nHost: x\r\n\r\n".to_vec(),
            64,
            1,
            Some(200),
        ),
        (
            "get 1.0",
            b"GET / HTTP/1.0\r\n\r\n".to_vec(),
            64,
            1,
            Some(205),
        ),
        (
            "cl 0",
            b"POST /a HTTP/1.1\r\nContent-Length: 0\r\n\r\n".to_vec(),
            64,
            1,
            Some(206),
        ),
        (
            "partial body",
            b"POST /a HTTP/1.1\r\nContent-Length: 5\r\n\r\nabc".to_vec(),
            64,
            0,
            None,
        ),
        (
            "body",
            b"POST /a HTTP/1.1\r\nContent-Length: 5\r\n\r\nabcde".to_vec(),
            64,
            1,
            Some(206),
        ),
        (
            "body and more",
            b"POST /a HTTP/1.1\r\nContent-Length: 5\r\n\r\nabcdeGET".to_vec(),
            64,
            1,
            Some(206),
        ),
        (
            "body at max",
            b"POST /a HTTP/1.1\r\nContent-Length: 3\r\n\r\nabc".to_vec(),
            3,
            1,
            Some(206),
        ),
        (
            "too big",
            b"POST /a HTTP/1.1\r\nContent-Length: 100\r\n\r\n".to_vec(),
            64,
            1,
            Some(413),
        ),
        (
            "bad cl",
            b"POST /a HTTP/1.1\r\nContent-Length: x\r\n\r\n".to_vec(),
            64,
            1,
            Some(400),
        ),
        (
            "two cl",
            b"POST /a HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\na".to_vec(),
            64,
            1,
            Some(400),
        ),
        (
            "chunked",
            b"POST /a HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec(),
            64,
            1,
            Some(400),
        ),
        ("garbage", b"HELLO\r\n\r\n".to_vec(), 64, 1, Some(400)),
        ("header past cap", big_header, 64, 1, Some(431)),
        ("no end, at cap", at_cap, 64, 0, None),
        ("no end, cap + 3", cap_plus_3, 64, 0, None),
        ("partial end past cap", partial_end, 64, 0, None),
        ("no end, past cap + 3", no_end, 64, 431, None),
    ];
    for (i, (label, carry, max_body, want, status)) in cases.into_iter().enumerate() {
        let (helper, st, elapsed) = run(exe, i, &carry, max_body);
        assert_eq!(helper, want, "{label}: helper");
        match want {
            1 => {
                assert_eq!(st, status, "{label}: reader status");
                assert!(
                    elapsed < Duration::from_millis(1000),
                    "{label}: reader waited {elapsed:?}"
                );
            }
            0 => {
                assert_eq!(st, Some(408), "{label}: the reader waits for more input");
                assert!(
                    elapsed >= Duration::from_millis(1400),
                    "{label}: {elapsed:?}"
                );
            }
            _ => assert_eq!(st, None, "{label}"),
        }
    }
}
