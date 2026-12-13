//! Build and exercise the actual starter over loopback.
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Server {
    child: Child,
    dir: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn request(port: u16, request: &[u8]) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(6)))
        .unwrap();
    stream.write_all(request).unwrap();
    read_response(&mut stream)
}

fn read_response(stream: &mut TcpStream) -> String {
    let mut headers = Vec::new();
    while !headers.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        headers.push(byte[0]);
    }
    let header_text = std::str::from_utf8(&headers).unwrap();
    let length: usize = header_text
        .lines()
        .find_map(|line| line.strip_prefix("Content-Length: "))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let mut body = vec![0; length];
    stream.read_exact(&mut body).unwrap();
    headers.extend(body);
    String::from_utf8(headers).unwrap()
}

fn assert_json_note(port: u16, expected: &str) {
    let response = request(
        port,
        b"GET /note.json HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(response.starts_with("HTTP/1.1 200 "), "{response}");
    assert!(
        response.contains("Content-Type: application/json; charset=utf-8\r\n"),
        "{response}"
    );
    assert_eq!(response.split_once("\r\n\r\n").unwrap().1, expected);
}

#[test]
fn starter_serves_escaped_page_and_errors() {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    if !Command::new(cc)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!(
        "granite-starter-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("starter");
    let output = Command::new(env!("CARGO_BIN_EXE_cave"))
        .current_dir(&root)
        .args([
            "build",
            "--dep",
            "granite=packages/granite/src",
            "--dep",
            "quartz=packages/quartz/src",
            "examples/granite-starter/main.cave",
            "-o",
        ])
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(Command::new(&exe).status().unwrap().code(), Some(2));
    let portfile = dir.join("port");
    let db = dir.join("notes.db");
    for bad_db in [dir.join("missing/notes.db"), dir.join("corrupt.db")] {
        if bad_db.ends_with("corrupt.db") {
            std::fs::write(&bad_db, b"not a database").unwrap();
        }
        let result = Command::new(&exe)
            .arg(dir.join("unused-port"))
            .arg(&bad_db)
            .arg("note")
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&result.stderr)
            .contains("could not open, initialize, or read database"));
        assert!(!dir.join("unused-port").exists());
    }
    let result = Command::new(&exe)
        .arg(dir.join("unused-port"))
        .arg("")
        .arg("note")
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("invalid path or note"));
    let result = Command::new(&exe)
        .arg(dir.join("unused-port"))
        .arg(":memory:")
        .arg("note")
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("database must be backed by a named file")
    );
    assert!(!dir.join("unused-port").exists());
    let child = Command::new(&exe)
        .arg(&portfile)
        .arg(&db)
        .arg("Hello <Granite> & friends!")
        .spawn()
        .unwrap();
    let mut server = Server {
        child,
        dir: dir.clone(),
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    let port: u16 = loop {
        if let Ok(s) = std::fs::read_to_string(&portfile) {
            if s.ends_with('\n') {
                break s.trim().parse().unwrap();
            }
        }
        assert!(
            server.child.try_wait().unwrap().is_none(),
            "server exited before publishing port"
        );
        assert!(Instant::now() < deadline, "server startup timed out");
        std::thread::sleep(Duration::from_millis(20));
    };
    // A pipelined second request exercises Granite's per-connection carry buffer.
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(6)))
        .unwrap();
    stream.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\nGET /missing HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
    let first = read_response(&mut stream);
    assert!(
        first.starts_with("HTTP/1.1 200 ") && first.contains("Connection: keep-alive\r\n"),
        "{first}"
    );
    let second = read_response(&mut stream);
    assert!(
        second.starts_with("HTTP/1.1 404 ") && second.contains("Connection: close\r\n"),
        "{second}"
    );
    let mut remaining = Vec::new();
    stream.read_to_end(&mut remaining).unwrap();
    assert!(remaining.is_empty());

    // Sequential requests also work when the second arrives after the first response.
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(6)))
        .unwrap();
    stream
        .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: keep-alive\r\n\r\n")
        .unwrap();
    let first = read_response(&mut stream);
    assert!(first.contains("Connection: keep-alive\r\n"), "{first}");
    stream
        .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .unwrap();
    let second = read_response(&mut stream);
    assert!(second.contains("Connection: close\r\n"), "{second}");
    let mut remaining = Vec::new();
    stream.read_to_end(&mut remaining).unwrap();
    assert!(remaining.is_empty());
    let ok = request(
        port,
        b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(ok.starts_with("HTTP/1.1 200 "), "{ok}");
    assert!(
        ok.contains("Content-Type: text/html; charset=utf-8\r\n"),
        "{ok}"
    );
    assert!(
        ok.contains(
            "<!doctype html><h1><span>Hello &lt;Granite&gt; &amp; friends!</span></h1>\n<form"
        ),
        "{ok}"
    );
    assert_json_note(port, "{\"note\":\"Hello <Granite> & friends!\"}\n");
    let wrong_method = request(
        port,
        b"POST /note.json HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    );
    assert!(
        wrong_method.starts_with("HTTP/1.1 404 ") && wrong_method.ends_with("Not found\n"),
        "{wrong_method}"
    );
    for target in ["/missing", "/?x=1"] {
        let response = request(
            port,
            format!("GET {target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        );
        assert!(
            response.starts_with("HTTP/1.1 404 ") && response.ends_with("Not found\n"),
            "{response}"
        );
    }
    let bad = request(
        port,
        b"GET / HTTP/1.1\r\nHost: localhost\r\nContent-Length: nope\r\n\r\n",
    );
    assert!(
        bad.starts_with("HTTP/1.1 400 ") && bad.ends_with("Request rejected\n"),
        "{bad}"
    );
    let post = |body: &str| {
        request(
            port,
            format!("POST / HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes(),
        )
    };
    let boundary = post(&format!("note={}", "a".repeat(512)));
    assert!(boundary.starts_with("HTTP/1.1 200 "), "{boundary}");
    assert_json_note(port, &format!("{{\"note\":\"{}\"}}\n", "a".repeat(512)));
    let empty = post("note=");
    assert!(empty.starts_with("HTTP/1.1 200 "), "{empty}");
    assert!(empty.contains("<h1><span></span></h1>"), "{empty}");
    assert_json_note(port, "{\"note\":\"\"}\n");
    let updated = post("note=%3Cscript%3E%26%27+SQL%3B--");
    assert!(updated.starts_with("HTTP/1.1 200 "), "{updated}");
    assert!(
        updated.contains("Content-Type: text/html; charset=utf-8\r\n"),
        "{updated}"
    );
    assert!(
        updated.contains("<h1><span>&lt;script&gt;&amp;&#39; SQL;--</span></h1>"),
        "{updated}"
    );
    // A malformed HEAD must close without a payload and preserve the stored note.
    let mut head = TcpStream::connect(("127.0.0.1", port)).unwrap();
    head.set_read_timeout(Some(Duration::from_secs(6))).unwrap();
    head.write_all(b"HEAD / HTTP/1.1\r\nBad Header: x\r\n\r\n")
        .unwrap();
    let mut response = Vec::new();
    head.read_to_end(&mut response).unwrap();
    let response_text = String::from_utf8_lossy(&response);
    let header_end = response
        .windows(4)
        .position(|bytes| bytes == b"\r\n\r\n")
        .unwrap_or_else(|| panic!("HEAD response missing header terminator: {response_text}"));
    let headers = String::from_utf8_lossy(&response[..header_end]);
    assert!(headers.starts_with("HTTP/1.1 400 "), "{response_text}");
    assert!(
        headers.lines().any(|line| line == "Content-Length: 17"),
        "{response_text}"
    );
    assert!(
        headers.lines().any(|line| line == "Connection: close"),
        "{response_text}"
    );
    assert!(response[header_end + 4..].is_empty(), "{response_text}");
    assert_json_note(port, "{\"note\":\"<script>&' SQL;--\"}\n");
    // An incomplete form must not update the note or prevent later requests.
    let mut truncated = TcpStream::connect(("127.0.0.1", port)).unwrap();
    truncated
        .set_read_timeout(Some(Duration::from_secs(6)))
        .unwrap();
    truncated
        .write_all(b"POST / HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 100\r\nConnection: close\r\n\r\nnote=changed")
        .unwrap();
    truncated.shutdown(Shutdown::Write).unwrap();
    let mut response = Vec::new();
    truncated.read_to_end(&mut response).unwrap();
    assert!(response.is_empty(), "unexpected response: {response:?}");
    assert_json_note(port, "{\"note\":\"<script>&' SQL;--\"}\n");
    // Keep the write side open so the incomplete body reaches the five-second deadline.
    let mut stalled = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stalled
        .set_read_timeout(Some(Duration::from_secs(15)))
        .unwrap();
    stalled
        .write_all(b"POST / HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 100\r\nConnection: close\r\n\r\nnote=changed")
        .unwrap();
    let response = read_response(&mut stalled);
    assert!(
        response.starts_with("HTTP/1.1 408 ") && response.ends_with("Request rejected\n"),
        "{response}"
    );
    let mut remaining = Vec::new();
    stalled.read_to_end(&mut remaining).unwrap();
    assert!(
        remaining.is_empty(),
        "unexpected trailing bytes: {remaining:?}"
    );
    assert_json_note(port, "{\"note\":\"<script>&' SQL;--\"}\n");
    for body in [
        "note=%",
        "note=one&note=two",
        "other=x",
        "note=%FF",
        "note=x&extra=y",
        &format!("note={}", "a".repeat(513)),
    ] {
        let rejected = post(body);
        assert!(rejected.starts_with("HTTP/1.1 400 "), "{body}: {rejected}");
        assert!(
            rejected.contains("Content-Type: text/html; charset=utf-8\r\n"),
            "{rejected}"
        );
        let unchanged = request(
            port,
            b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        );
        assert!(
            unchanged.contains("<h1><span>&lt;script&gt;&amp;&#39; SQL;--</span></h1>"),
            "{unchanged}"
        );
        assert_json_note(port, "{\"note\":\"<script>&' SQL;--\"}\n");
    }
    // Reject the declared size before waiting for any body bytes.
    let mut headers_only = TcpStream::connect(("127.0.0.1", port)).unwrap();
    headers_only
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    headers_only
        .write_all(b"POST / HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 4097\r\nConnection: close\r\n\r\n")
        .unwrap();
    let response = read_response(&mut headers_only);
    assert!(
        response.starts_with("HTTP/1.1 413 ") && response.ends_with("Request rejected\n"),
        "{response}"
    );
    let mut remaining = Vec::new();
    headers_only.read_to_end(&mut remaining).unwrap();
    assert!(
        remaining.is_empty(),
        "unexpected trailing bytes: {remaining:?}"
    );
    assert_json_note(port, "{\"note\":\"<script>&' SQL;--\"}\n");
    let oversized = post(&format!("note={}", "a".repeat(4096)));
    assert!(oversized.starts_with("HTTP/1.1 413 "), "{oversized}");
    let unchanged = request(
        port,
        b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(
        unchanged.contains("<h1><span>&lt;script&gt;&amp;&#39; SQL;--</span></h1>"),
        "{unchanged}"
    );
    assert_json_note(port, "{\"note\":\"<script>&' SQL;--\"}\n");
    let escaped = post("note=quote%22+slash%5C+line%0A+tab%09+control%01+%E2%98%83");
    assert!(escaped.starts_with("HTTP/1.1 200 "), "{escaped}");
    assert!(
        escaped.contains("<h1><span>quote&quot; slash\\ line\n tab\t control\u{1} ☃</span></h1>"),
        "{escaped}"
    );
    let json = "{\"note\":\"quote\\\" slash\\\\ line\\n tab\\t control\\u0001 ☃\"}\n";
    assert_json_note(port, json);
    let rejected = post("note=%FF");
    assert!(rejected.starts_with("HTTP/1.1 400 "), "{rejected}");
    assert_json_note(port, json);
    // Make the database path temporarily unopenable, then restore the same file.
    let saved_db = dir.join("saved-notes.db");
    std::fs::rename(&db, &saved_db).unwrap();
    std::fs::create_dir(&db).unwrap();
    let failed = post("note=must+not+replace");
    assert!(failed.starts_with("HTTP/1.1 500 "), "{failed}");
    assert_json_note(port, json);
    std::fs::remove_dir(&db).unwrap();
    std::fs::rename(&saved_db, &db).unwrap();
    server.child.kill().unwrap();
    server.child.wait().unwrap();
    std::fs::remove_file(&portfile).unwrap();
    server.child = Command::new(&exe)
        .arg(&portfile)
        .arg(&db)
        .arg("replacement")
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let port: u16 = loop {
        if let Ok(s) = std::fs::read_to_string(&portfile) {
            if s.ends_with('\n') {
                break s.trim().parse().unwrap();
            }
        }
        assert!(server.child.try_wait().unwrap().is_none());
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    };
    let persisted = request(
        port,
        b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(
        persisted.contains("<h1><span>quote&quot; slash\\ line\n tab\t control\u{1} ☃</span></h1>"),
        "{persisted}"
    );
    assert_json_note(port, json);
    assert_eq!(
        Command::new(&exe)
            .arg(&portfile)
            .arg(&db)
            .arg("ignored")
            .status()
            .unwrap()
            .code(),
        Some(1)
    );
}

// A trigger makes SQLite itself reject the UPDATE, after the database has opened
// and the statement has been prepared and bound.
#[test]
fn starter_recovers_from_sqlite_update_failure() {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    if !Command::new(&cc)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!(
        "granite-update-failure-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let exe = dir.join("starter");
    let output = Command::new(env!("CARGO_BIN_EXE_cave"))
        .current_dir(&root)
        .args([
            "build",
            "--dep",
            "granite=packages/granite/src",
            "--dep",
            "quartz=packages/quartz/src",
            "examples/granite-starter/main.cave",
            "-o",
        ])
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    // Run SQL on a separate connection, printing each result column on a line.
    let source = dir.join("sql.c");
    std::fs::write(
        &source,
        r#"#include <sqlite3.h>
#include <stdio.h>
static int print_row(void *unused, int count, char **values, char **names) {
    for (int i = 0; i < count; i++) puts(values[i] ? values[i] : "NULL");
    return 0;
}
int main(int argc, char **argv) {
    sqlite3 *db = 0;
    char *error = 0;
    if (argc != 3) return 2;
    if (sqlite3_open_v2(argv[1], &db, SQLITE_OPEN_READWRITE, 0) != SQLITE_OK) return 1;
    int rc = sqlite3_exec(db, argv[2], print_row, 0, &error);
    if (error) fprintf(stderr, "%s\n", error);
    sqlite3_free(error);
    if (sqlite3_close(db) != SQLITE_OK) return 1;
    return rc == SQLITE_OK ? 0 : 1;
}
"#,
    )
    .unwrap();
    let sql_tool = dir.join("sql");
    let output = Command::new(&cc)
        .arg(&source)
        .arg("-lsqlite3")
        .arg("-o")
        .arg(&sql_tool)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let portfile = dir.join("port");
    let db = dir.join("notes.db");
    let sql = |script: &str| -> String {
        let output = Command::new(&sql_tool)
            .arg(&db)
            .arg(script)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{script}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let child = Command::new(&exe)
        .arg(&portfile)
        .arg(&db)
        .arg("original <note> & more")
        .spawn()
        .unwrap();
    let mut server = Server {
        child,
        dir: dir.clone(),
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    let port: u16 = loop {
        if let Ok(s) = std::fs::read_to_string(&portfile) {
            if s.ends_with('\n') {
                break s.trim().parse().unwrap();
            }
        }
        assert!(
            server.child.try_wait().unwrap().is_none(),
            "server exited before publishing port"
        );
        assert!(Instant::now() < deadline, "server startup timed out");
        std::thread::sleep(Duration::from_millis(20));
    };
    let post = |body: &str| {
        request(
            port,
            format!("POST / HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes(),
        )
    };
    let stored = "SELECT id, body FROM starter_note";
    let original = "{\"note\":\"original <note> & more\"}\n";
    assert_json_note(port, original);
    assert_eq!(sql(stored), "1\noriginal <note> & more\n");

    sql(
        "CREATE TRIGGER reject_update BEFORE UPDATE ON starter_note \
         BEGIN SELECT RAISE(ABORT, 'rejected'); END",
    );
    let failed = post("note=replacement+note");
    assert!(failed.starts_with("HTTP/1.1 500 "), "{failed}");
    assert!(
        failed.contains("Content-Type: text/html; charset=utf-8\r\n"),
        "{failed}"
    );
    assert_eq!(
        failed.split_once("\r\n\r\n").unwrap().1,
        "Update rejected\n"
    );
    assert_json_note(port, original);
    assert_eq!(sql(stored), "1\noriginal <note> & more\n");

    sql("DROP TRIGGER reject_update");
    let updated = post("note=replacement+note");
    assert!(updated.starts_with("HTTP/1.1 200 "), "{updated}");
    assert_json_note(port, "{\"note\":\"replacement note\"}\n");
    assert_eq!(sql(stored), "1\nreplacement note\n");
}

// Exercise the built artifact without the source tree as its working directory.
#[cfg(target_os = "linux")]
#[test]
fn staged_starter_persists_in_clean_directory() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!(
        "granite-staged-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let exe = dir.join("starter");
    let build = Command::new(env!("CARGO_BIN_EXE_cave"))
        .current_dir(&root)
        .args([
            "build",
            "--dep",
            "granite=packages/granite/src",
            "--dep",
            "quartz=packages/quartz/src",
            "examples/granite-starter/main.cave",
            "-o",
        ])
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "staging requires a C compiler and SQLite development library: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let preflight = Command::new("bash")
        .arg(root.join("examples/granite-starter/check-dependencies.sh"))
        .arg(&exe)
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(
        preflight.status.success(),
        "{}",
        String::from_utf8_lossy(&preflight.stderr)
    );
    assert_eq!(preflight.stdout, b"Dependency check passed.\n");
    assert!(preflight.stderr.is_empty());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    let portfile = dir.join("port");
    let db = dir.join("notes.db");
    let sentinel = dir.join("unrelated");
    std::fs::write(&sentinel, b"leave me alone\n").unwrap();
    let start = |initial: &str| {
        Command::new(&exe)
            .current_dir(&dir)
            .arg(&portfile)
            .arg(&db)
            .arg(initial)
            .spawn()
            .unwrap()
    };
    let mut server = Server {
        child: start("first"),
        dir: dir.clone(),
    };
    let wait_port = |child: &mut Child| -> u16 {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(s) = std::fs::read_to_string(&portfile) {
                if s.ends_with('\n') {
                    return s.trim().parse().unwrap();
                }
            }
            assert!(
                child.try_wait().unwrap().is_none(),
                "staged server exited before publishing port"
            );
            assert!(Instant::now() < deadline, "staged server startup timed out");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let port = wait_port(&mut server.child);
    assert_json_note(port, "{\"note\":\"first\"}\n");
    let body = "note=stored+%3C%26%27%3E";
    let response = request(port, format!("POST / HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
    assert!(response.starts_with("HTTP/1.1 200 "), "{response}");
    assert!(
        response.contains("Content-Type: text/html; charset=utf-8\r\n"),
        "{response}"
    );
    assert!(
        response.contains("<h1><span>stored &lt;&amp;&#39;&gt;</span></h1>"),
        "{response}"
    );
    let bad_body = "note=%";
    let rejected = request(port, format!("POST / HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{bad_body}", bad_body.len()).as_bytes());
    assert!(rejected.starts_with("HTTP/1.1 400 "), "{rejected}");
    assert!(
        rejected.contains("Content-Type: text/html; charset=utf-8\r\n"),
        "{rejected}"
    );
    server.child.kill().unwrap();
    server.child.wait().unwrap();
    std::fs::remove_file(&portfile).unwrap();
    server.child = start("replacement");
    let port = wait_port(&mut server.child);
    assert_json_note(port, "{\"note\":\"stored <&'>\"}\n");
    server.child.kill().unwrap();
    server.child.wait().unwrap();

    let port_before = std::fs::read(&portfile).unwrap();
    let db_before = std::fs::read(&db).unwrap();
    let failed = Command::new(&exe)
        .current_dir(&dir)
        .arg(&portfile)
        .arg(&db)
        .arg("ignored")
        .output()
        .unwrap();
    assert_eq!(failed.status.code(), Some(1));
    assert_eq!(std::fs::read(&portfile).unwrap(), port_before);
    assert_eq!(std::fs::read(&db).unwrap(), db_before);
    let corrupt = dir.join("corrupt.db");
    std::fs::write(&corrupt, b"not a database").unwrap();
    let unused = dir.join("unused-port");
    let failed = Command::new(&exe)
        .current_dir(&dir)
        .arg(&unused)
        .arg(&corrupt)
        .arg("ignored")
        .output()
        .unwrap();
    assert_eq!(failed.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&failed.stderr)
        .contains("could not open, initialize, or read database"));
    assert!(!unused.exists());
    assert_eq!(std::fs::read(&corrupt).unwrap(), b"not a database");
    assert_eq!(std::fs::read(&sentinel).unwrap(), b"leave me alone\n");
    assert_eq!(std::fs::read(&db).unwrap(), db_before);
}

#[cfg(not(target_os = "linux"))]
#[test]
#[ignore = "staged starter smoke test requires Linux"]
fn staged_starter_persists_in_clean_directory() {}

#[cfg(target_os = "linux")]
#[test]
fn dependency_preflight_reports_failures_without_running_starter() {
    use std::os::unix::fs::PermissionsExt;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = root.join("examples/granite-starter/check-dependencies.sh");
    let dir = std::env::temp_dir().join(format!(
        "granite-preflight-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let bin = dir.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let exe = dir.join("starter");
    let marker = dir.join("invoked");
    let state = dir.join("state");
    std::fs::write(&state, b"unchanged").unwrap();
    std::fs::write(&exe, format!("#!/bin/sh\n: > '{}'\n", marker.display())).unwrap();
    let run = |path: &std::path::Path| {
        Command::new("/bin/bash")
            .arg(&script)
            .arg(path)
            .current_dir(&dir)
            .env("PATH", &bin)
            .output()
            .unwrap()
    };
    let check = |output: std::process::Output, diagnostic: &str| {
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(diagnostic),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!marker.exists());
        assert_eq!(std::fs::read(&state).unwrap(), b"unchanged");
    };
    check(run(&dir.join("missing")), "missing or non-executable");
    check(run(&exe), "missing or non-executable");
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(Command::new(&exe)
        .env("PATH", &bin)
        .status()
        .unwrap()
        .success());
    assert!(marker.exists());
    std::fs::remove_file(&marker).unwrap();
    check(run(&exe), "ldd is unavailable");
    let ldd = bin.join("ldd");
    std::fs::write(&ldd, "#!/bin/sh\nprintf 'libmissing.so => not found\n'\n").unwrap();
    std::fs::set_permissions(&ldd, std::fs::Permissions::from_mode(0o755)).unwrap();
    check(run(&exe), "missing runtime dependency");
    std::fs::write(&ldd, "#!/bin/sh\nprintf 'inspection broke\n' >&2\nexit 1\n").unwrap();
    check(run(&exe), "inspection broke");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
    std::fs::remove_dir_all(dir).unwrap();
}
