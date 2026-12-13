//! The Granite README's "Sketch" is a complete program: build it from the
//! README, serve three requests (two on one kept-alive connection), and check
//! that it exits. Found by the notes-service evaluation (2026-12-08): the old
//! sketch used `loop`, an undeclared `carry` and passed a `Conn` by value.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

fn readme_sketch() -> String {
    let readme = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/granite/README.md");
    let doc = std::fs::read_to_string(readme).unwrap();
    let section = doc.split("\n## Sketch\n").nth(1).expect("Sketch section");
    let section = section.split("\n## ").next().unwrap();
    section
        .split("```cave\n")
        .nth(1)
        .and_then(|c| c.split("```").next())
        .expect("cave block")
        .to_string()
}

// Read one HTTP response (head and Content-Length body) from `r`.
fn read_response(r: &mut BufReader<TcpStream>) -> (String, String) {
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
    (head, String::from_utf8(body).unwrap())
}

#[test]
fn readme_sketch_serves_and_exits() {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    if !Command::new(cc)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("granite-sketch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("sketch.cave");
    let exe = dir.join("sketch");
    std::fs::write(&source, readme_sketch()).unwrap();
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
        "README sketch build failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut child = Command::new(&exe)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    struct Kill(Option<std::process::Child>);
    impl Drop for Kill {
        fn drop(&mut self) {
            if let Some(c) = self.0.as_mut() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut port = String::new();
    out.read_line(&mut port).unwrap();
    let port: u16 = port.trim().parse().expect("port line");
    let mut guard = Kill(Some(child));

    // Two requests on one kept-alive connection.
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut w = s.try_clone().unwrap();
    let mut r = BufReader::new(s);
    w.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let (head, body) = read_response(&mut r);
    assert!(head.starts_with("HTTP/1.1 200 "), "{head}");
    assert!(head.contains("Connection: keep-alive"), "{head}");
    assert_eq!(body, "hello\n");
    w.write_all(b"GET /missing HTTP/1.1\r\nHost: x\r\n\r\n")
        .unwrap();
    let (head, body) = read_response(&mut r);
    assert!(head.starts_with("HTTP/1.1 404 "), "{head}");
    assert_eq!(body, "not found\n");
    drop(w);
    drop(r);

    // The third answer, on a new connection, is the last.
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut w = s.try_clone().unwrap();
    let mut r = BufReader::new(s);
    w.write_all(b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
        .unwrap();
    let (head, body) = read_response(&mut r);
    assert!(head.starts_with("HTTP/1.1 200 "), "{head}");
    assert_eq!(body, "hello\n");

    let mut child = guard.0.take().unwrap();
    let mut status = None;
    for _ in 0..500 {
        if let Some(st) = child.try_wait().unwrap() {
            status = Some(st);
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    match status {
        Some(st) => assert_eq!(st.code(), Some(0), "the sketch exits 0 after three answers"),
        None => {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the sketch did not exit after three answers");
        }
    }
}
