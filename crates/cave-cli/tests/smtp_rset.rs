//! ADR 0215: `smtp::rset` sends `RSET` and requires `250`; any other reply
//! is `Protocol(code)`. A Rust thread plays the server over plaintext.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;

const PROGRAM: &str = r#"
use std::Result
use smtp::SmtpError
fn show(r: Result<i32, SmtpError>) {
    match r {
        Ok(c) => { print(c) }
        Err(e) => {
            match e {
                Protocol(c) => { print(0 - c) }
                _ => { print(0 - smtp::err_code(e)) }
            }
        }
    }
}
fn main() -> i32 {
    var pb: bytes = seq_new()
    let a = args::get(1, &mut pb)
    var port = 0
    var i = 0
    while i < len(pb) {
        port = port * 10 + (pb[i] - 48) as i32
        i += 1
    }
    match smtp::connect_plaintext_to("127.0.0.1", port, 3000) {
        Ok(s) => {
            var sess = s
            show(smtp::greet(&mut sess))
            show(smtp::rset(&mut sess))
            show(smtp::rset(&mut sess))
            show(smtp::quit(&mut sess))
            smtp::close_session(&sess)
        }
        Err(e) => { return 3 }
    }
    return 0
}
"#;

#[test]
fn smtp_rset_requires_250() {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    if !Command::new(cc)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("smtp-rset-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("p.cave");
    let exe = dir.join("p");
    std::fs::write(&source, PROGRAM).unwrap();
    let smtp = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/smtp/src");
    let output = Command::new(env!("CARGO_BIN_EXE_cave"))
        .arg("build")
        .arg("--dep")
        .arg(format!("smtp={}", smtp.display()))
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        if err.contains("ssl") {
            eprintln!("skipping: no libssl: {err}");
            return;
        }
        panic!("build failed: {err}");
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let server = std::thread::spawn(move || {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let s = loop {
            match listener.accept() {
                Ok((s, _)) => break s,
                Err(_) => {
                    assert!(std::time::Instant::now() < end, "no connection");
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        };
        s.set_nonblocking(false).unwrap();
        let mut w = s.try_clone().unwrap();
        let mut r = BufReader::new(s);
        w.write_all(b"220 test ESMTP\r\n").unwrap();
        let mut seen = Vec::new();
        for reply in [
            &b"250 flushed\r\n"[..],
            b"502 not today\r\n",
            b"221 bye\r\n",
        ] {
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            seen.push(line);
            w.write_all(reply).unwrap();
        }
        seen
    });
    let out = Command::new(&exe).arg(port.to_string()).output().unwrap();
    let seen = server.join().unwrap();
    assert_eq!(seen, ["RSET\r\n", "RSET\r\n", "QUIT\r\n"]);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "220\n250\n-502\n221\n"
    );
    assert_eq!(out.status.code(), Some(0));
}
