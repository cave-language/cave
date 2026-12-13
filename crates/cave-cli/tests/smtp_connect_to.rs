//! ADR 0213: `smtp::connect_plaintext_to` and `connect_implicit_to` reach a
//! server by name, with the connect bounded by the session timeout. A Rust
//! thread plays a minimal SMTP server reached as `localhost`; a full accept
//! queue makes a connect that only a deadline can end. ADR 0214: a peer that
//! closes is `Transport`, and one that goes quiet is `Timeout`.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;

const PROGRAM: &str = r#"
use std::Result
use smtp::SmtpError
fn code(r: Result<smtp::Session, SmtpError>) -> i32 {
    match r {
        Ok(s) => { smtp::close_session(&s) return 0 }
        Err(e) => { return smtp::err_code(e) }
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
    match smtp::connect_plaintext_to("localhost", port, 2000) {
        Ok(s) => {
            var sess = s
            match smtp::greet(&mut sess) {
                Ok(c) => { print(c) }
                Err(e) => { print(0 - smtp::err_code(e)) }
            }
            match smtp::quit(&mut sess) {
                Ok(c) => { print(c) }
                Err(e) => { print(0 - smtp::err_code(e)) }
            }
            smtp::close_session(&sess)
        }
        Err(e) => { print(0 - 100 - smtp::err_code(e)) }
    }
    let full = net::listen_loopback(0, 1)
    let fp = net::local_port(full)
    let f1 = net::connect_loopback(fp)
    let f2 = net::connect_loopback(fp)
    let t0 = net::monotonic_millis()
    print(code(smtp::connect_plaintext_to("127.0.0.1", fp, 300)))
    print(code(smtp::connect_implicit_to("127.0.0.1", fp, "", "mail.test", 300)))
    let dt = net::monotonic_millis() - t0
    print(dt >= 500 && dt < 4000)
    var pc: bytes = seq_new()
    let a2 = args::get(2, &mut pc)
    var cport = 0
    var k = 0
    while k < len(pc) {
        cport = cport * 10 + (pc[k] - 48) as i32
        k += 1
    }
    var round = 0
    while round < 2 {
        match smtp::connect_plaintext_to("127.0.0.1", cport, 400) {
            Ok(s) => {
                var sess = s
                let g = smtp::greet(&mut sess)
                var caps: bytes = seq_new()
                match smtp::ehlo(&mut sess, "t.local", &mut caps) {
                    Ok(c) => { print(c) }
                    Err(e) => { print(smtp::err_code(e)) }
                }
                smtp::close_session(&sess)
            }
            Err(e) => { print(0 - smtp::err_code(e)) }
        }
        round += 1
    }
    let closed = net::listen_loopback(0, 1)
    let cp = net::local_port(closed)
    let c = net::close(closed)
    print(code(smtp::connect_plaintext_to("127.0.0.1", cp, 1000)))
    print(code(smtp::connect_implicit_to("127.0.0.1", cp, "", "mail.test", 1000)))
    print(code(smtp::connect_plaintext_to("", cp, 1000)))
    print(code(smtp::connect_plaintext_to("127.0.0.1", cp, 0)))
    return 0
}
"#;

// Accept within 20 s, so a program that never connects fails the test
// instead of hanging it (review AP).
fn accept_within(l: &TcpListener) -> std::net::TcpStream {
    l.set_nonblocking(true).unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        match l.accept() {
            Ok((s, _)) => {
                s.set_nonblocking(false).unwrap();
                return s;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(std::time::Instant::now() < end, "no connection within 20 s");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(e) => panic!("accept: {e}"),
        }
    }
}

#[test]
fn smtp_connects_by_name_with_a_deadline() {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    if !Command::new(cc)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("smtp-connect-to-{}", std::process::id()));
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
        if err.contains("ssl") || err.contains("openssl") {
            eprintln!("skipping: no libssl: {err}");
            return;
        }
        panic!(
            "build failed: {}{}",
            String::from_utf8_lossy(&output.stdout),
            err
        );
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let s = accept_within(&listener);
        let mut w = s.try_clone().unwrap();
        let mut r = BufReader::new(s);
        w.write_all(b"220 test ESMTP\r\n").unwrap();
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        w.write_all(b"221 bye\r\n").unwrap();
        line
    });
    // Second server: greets, then closes (round 1) or goes quiet (round 2).
    let l2 = TcpListener::bind("127.0.0.1:0").unwrap();
    let port2 = l2.local_addr().unwrap().port();
    let server2 = std::thread::spawn(move || {
        let a = accept_within(&l2);
        let mut w = a.try_clone().unwrap();
        w.write_all(b"220 test ESMTP\r\n").unwrap();
        let mut r = BufReader::new(a);
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        drop(r);
        drop(w);
        let b = accept_within(&l2);
        let mut w = b.try_clone().unwrap();
        w.write_all(b"220 test ESMTP\r\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        drop(b);
        line
    });
    let out = Command::new(&exe)
        .arg(port.to_string())
        .arg(port2.to_string())
        .output()
        .unwrap();
    assert!(server2.join().unwrap().starts_with("EHLO t.local"));
    let quit = server.join().unwrap();
    assert_eq!(quit, "QUIT\r\n");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "220\n221\n4\n4\ntrue\n5\n4\n1\n1\n1\n1\n",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0));
}
