//! Integrated HTTP + SQLite tests for the experimental `records` example app
//! (`packages/records/app/src/main.cave`, A3): Granite typed routing and
//! responses, Quartz HTML escaping and the std `sqlite` binding, composed into
//! `GET /records`, `POST /records` and `GET /records/<id>`.
//!
//! The app is built once per test binary with the shipped `cave` driver
//! (`cave build --dep granite=… --dep quartz=…`, generated C, `-lsqlite3` added
//! because the program uses `sqlite`). Each test runs its own server process on
//! an OS-assigned loopback port against a fresh temporary database and talks to
//! it with `std::net::TcpStream`. Gated on a C compiler and a linkable
//! libsqlite3: each test skips cleanly when either is absent.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

fn cave_bin() -> &'static str {
    env!("CARGO_BIN_EXE_cave")
}

fn cc() -> String {
    std::env::var("CC").unwrap_or_else(|_| "cc".to_string())
}

fn pkg(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages")
        .join(rel)
}

/// A per-test scratch directory, removed on drop.
struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(tag: &str) -> Scratch {
        use std::time::{SystemTime, UNIX_EPOCH};
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("cave-records-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch { dir }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Whether a C compiler can build and run a program against libsqlite3.
fn toolchain_ok() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        let s = Scratch::new("probe");
        let c = s.dir.join("p.c");
        std::fs::write(
            &c,
            "#include <sqlite3.h>\nint main(void){sqlite3*db=0;int rc=sqlite3_open(\":memory:\",&db);sqlite3_close(db);return rc;}\n",
        )
        .unwrap();
        let exe = s.dir.join("p");
        let built = Command::new(cc())
            .arg(&c)
            .arg("-lsqlite3")
            .arg("-o")
            .arg(&exe)
            .output();
        match built {
            Ok(o) if o.status.success() => Command::new(&exe)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false),
            _ => false,
        }
    })
}

/// Build the app once per test binary.
fn app() -> &'static Path {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    EXE.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("records-app-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("records");
        let out = Command::new(cave_bin())
            .arg("build")
            .arg("--dep")
            .arg(format!("granite={}", pkg("granite/src").display()))
            .arg("--dep")
            .arg(format!("quartz={}", pkg("quartz/src").display()))
            .arg(pkg("records/app/src/main.cave"))
            .arg("-o")
            .arg(&exe)
            .output()
            .expect("spawn cave");
        assert!(
            out.status.success(),
            "records app build failed:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        exe
    })
}

struct Server {
    child: std::process::Child,
    port: u16,
    /// The test client's session (ADR 0101): the `__Host-sid` id and the CSRF
    /// token from the first form page, created lazily and reused, so that
    /// pages render the same token and submissions pass the CSRF gate.
    session: std::cell::RefCell<Option<(String, String)>>,
    /// The database, when known, so the client can add its user (ADR 0104).
    db: Option<PathBuf>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(db: &Path, dir: &Path) -> Server {
    start_with(app(), db, dir)
}

/// `start` with a given executable (a staged release, ADR 0105).
fn start_with(exe: &Path, db: &Path, dir: &Path) -> Server {
    let portfile = dir.join("port");
    let _ = std::fs::remove_file(&portfile);
    let child = Command::new(exe)
        .arg("serve")
        .arg(db)
        .arg(&portfile)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn records app");
    let mut srv = await_port(child, &portfile);
    srv.db = Some(db.to_path_buf());
    srv
}

/// Wait for `child` to publish its port in `portfile`.
fn await_port(child: std::process::Child, portfile: &Path) -> Server {
    let mut srv = Server {
        child,
        port: 0,
        session: std::cell::RefCell::new(None),
        db: None,
    };
    for _ in 0..500 {
        // The port is published only once its terminating newline is present.
        if let Ok(s) = std::fs::read_to_string(portfile) {
            if let Some(port) = s.strip_suffix('\n').and_then(|d| d.parse::<u16>().ok()) {
                srv.port = port;
                return srv;
            }
        }
        if let Ok(Some(st)) = srv.child.try_wait() {
            panic!("records app exited early: {st}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("records app did not report its port");
}

struct Reply {
    status: u16,
    head: String,
    body: String,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().skip(1).find_map(|l| {
            let (n, v) = l.split_once(':')?;
            n.eq_ignore_ascii_case(name).then(|| v.trim())
        })
    }
}

fn send_raw(srv: &Server, raw: &[u8]) -> Reply {
    let mut s = std::net::TcpStream::connect(("127.0.0.1", srv.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let _ = s.write_all(raw);
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let text = String::from_utf8(buf).expect("UTF-8 response");
    let (head, body) = text
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("incomplete response {text:?}"));
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("bad status line {head:?}"));
    let cl: usize = head
        .lines()
        .find_map(|l| l.strip_prefix("Content-Length: "))
        .and_then(|v| v.parse().ok())
        .expect("Content-Length");
    assert_eq!(body.len(), cl, "body length matches Content-Length");
    Reply {
        status,
        head: head.to_string(),
        body: body.to_string(),
    }
}

/// The session id from a reply's `Set-Cookie`, if it set one.
fn set_cookie_id(r: &Reply) -> Option<String> {
    let v = r.header("Set-Cookie")?;
    let id = v.strip_prefix("__Host-sid=")?.split(';').next()?;
    Some(id.to_string())
}

/// The CSRF token embedded in a form page.
fn page_csrf(body: &str) -> Option<String> {
    let start = body.find("name=\"csrf\" value=\"")? + "name=\"csrf\" value=\"".len();
    Some(body[start..start + 64].to_string())
}

/// The name and password of the test client's user (ADR 0104).
const CLIENT_USER: &str = "tester";
const CLIENT_PASSWORD: &str = "tester password";

/// The test client's signed-in (session id, CSRF token), created on first use:
/// the user `tester` is added to the server's database (if absent), then it
/// signs in through `GET /login` and `POST /login`.
fn session(srv: &Server) -> (String, String) {
    if let Some(s) = srv.session.borrow().as_ref() {
        return s.clone();
    }
    let db = srv.db.as_ref().expect("the server's database path");
    let (code, err) = adduser(db, CLIENT_USER, format!("{CLIENT_PASSWORD}\n").as_bytes());
    assert!(code == Some(0) || code == Some(1), "adduser: {err}");
    let (cookie, token) = fresh_session(srv);
    let r = login(srv, &cookie, &token, CLIENT_USER, CLIENT_PASSWORD);
    assert_eq!(r.status, 303, "client sign-in: {}", r.body);
    let id = set_cookie_id(&r).expect("a rotated session cookie");
    let me = send_raw(
        srv,
        format!("GET /login HTTP/1.1\r\nHost: x\r\nCookie: __Host-sid={id}\r\nConnection: close\r\n\r\n").as_bytes(),
    );
    let token = page_csrf(&me.body).expect("a CSRF field");
    *srv.session.borrow_mut() = Some((id.clone(), token.clone()));
    (id, token)
}

/// `Cookie: __Host-sid=<id>\r\n` for the test client's session.
fn cookie_header(srv: &Server) -> String {
    format!("Cookie: __Host-sid={}\r\n", session(srv).0)
}

/// `body` with the session's CSRF field appended.
fn with_csrf(srv: &Server, body: &str) -> String {
    let token = session(srv).1;
    if body.is_empty() {
        format!("csrf={token}")
    } else {
        format!("{body}&csrf={token}")
    }
}

fn get(srv: &Server, target: &str) -> Reply {
    let cookie = cookie_header(srv);
    send_raw(
        srv,
        format!("GET {target} HTTP/1.1\r\nHost: x\r\n{cookie}Connection: close\r\n\r\n").as_bytes(),
    )
}

fn post_form(srv: &Server, body: &str) -> Reply {
    post_to(srv, "/records", body)
}

fn post_to(srv: &Server, target: &str, body: &str) -> Reply {
    let cookie = cookie_header(srv);
    let body = with_csrf(srv, body);
    send_raw(
        srv,
        format!(
            "POST {target} HTTP/1.1\r\nHost: x\r\n{cookie}Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    )
}

fn list_items(r: &Reply) -> usize {
    r.body.matches("<li>").count()
}

#[test]
fn records_submission_media_types() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("submission-media-types");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    let send = |target: &str, headers: &str, body: &str| {
        let cookie = cookie_header(&srv);
        let body = with_csrf(&srv, body);
        send_raw(&srv, format!("POST {target} HTTP/1.1\r\nHost: x\r\n{cookie}{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes())
    };
    for header in [
        "Content-Type: Application/X-WWW-Form-Urlencoded\r\n",
        "Content-Type: application/x-www-form-urlencoded; charset=utf-8\r\n",
    ] {
        assert_eq!(send("/records", header, "title=Created").status, 303);
        assert_eq!(
            send("/records/1", header, "title=Updated&note=Kept").status,
            303
        );
        for target in ["/records", "/records/1", "/records/999"] {
            assert_eq!(send(target, header, "title=%").status, 400);
            assert_eq!(send(target, header, "title=").status, 422);
        }
        assert_eq!(send("/records/999", header, "title=Valid").status, 404);
    }
    let list = get(&srv, "/records").body;
    let detail = get(&srv, "/records/1").body;
    assert!(detail.contains("Updated") && detail.contains("Kept"));
    for target in ["/records", "/records/1", "/records/999"] {
        for header in [
            "Content-Type: text/plain\r\n",
            "",
            "Content-Type: application/x-www-form-urlencoded\r\nContent-Type: application/x-www-form-urlencoded\r\n",
        ] {
            let reply = send(target, header, "title=Changed&note=%3Cscript%3E");
            assert_eq!(reply.status, 415, "{target} {header:?}");
            assert_eq!(reply.header("Content-Type"), Some("text/html; charset=utf-8"));
            assert_eq!(reply.body, "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Error</title></head><body>\n<h1>Error</h1>\n<p>unsupported media type</p>\n<p><a href=\"/records\">All records</a></p>\n</body></html>\n");
            assert_eq!(get(&srv, "/records").body, list);
            assert_eq!(get(&srv, "/records/1").body, detail);
        }
        for header in ["", "Content-Type: text/plain\r\n"] {
            assert_eq!(send(target, header, &"x".repeat(4097)).status, 413);
        }
    }
    let deleted = send("/records/1/delete", "", "");
    assert_eq!(deleted.status, 303);
    assert_eq!(deleted.header("Location"), Some("/records"));
    assert_eq!(get(&srv, "/records/1").status, 404);
}

#[test]
fn records_list_total_and_query_failure() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("count");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    let r = get(&srv, "/records");
    assert_eq!(r.status, 200);
    assert!(r.body.contains("<p>Total records: 0</p>"), "{}", r.body);
    assert_eq!(list_items(&r), 0);

    assert_eq!(post_form(&srv, "title=First").status, 303);
    let r = get(&srv, "/records");
    assert_eq!(r.status, 200);
    assert!(r.body.contains("<p>Total records: 1</p>"), "{}", r.body);
    assert_eq!(list_items(&r), 1);

    sql_rows(&db, "WITH RECURSIVE n(x) AS (VALUES(2) UNION ALL SELECT x+1 FROM n WHERE x<205) INSERT INTO records (title, note) SELECT 'More', '' FROM n");
    let r = get(&srv, "/records");
    assert_eq!(r.status, 200);
    assert!(r.body.contains("<p>Total records: 205</p>"), "{}", r.body);
    assert_eq!(list_items(&r), 200);
    assert!(r.body.contains("/records/205\""));
    assert!(!r.body.contains("/records/5\""));

    sql(&db, "DROP TABLE records");
    let r = get(&srv, "/records");
    assert_eq!(r.status, 500, "{}", r.body);
    assert!(r.body.contains("storage error"), "{}", r.body);
    assert!(!r.body.contains("Total records:"), "{}", r.body);
}

#[test]
fn records_list_template_preserves_full_response_and_falls_back_at_limit() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("list-template");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    assert_eq!(
        post_form(&srv, "title=%26%3C%3E%22%27%26amp%3B%7B%7Bx%7D%7D%C3%A9").status,
        303
    );
    // 99 ampersands render to exactly 495 bytes; 100 force the fallback.
    sql_rows(
        &db,
        &format!(
            "INSERT INTO records (title, note) VALUES ('{}', ''), ('{}', '')",
            "&".repeat(99),
            "&".repeat(100)
        ),
    );
    let r = get(&srv, "/records");
    assert_eq!(r.status, 200);
    assert_eq!(r.header("Content-Type"), Some("text/html; charset=utf-8"));
    let expected = format!(concat!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Records</title></head><body>\n<h1>Records</h1>\n",
        "<p>Total records: 3</p>\n<form method=\"get\" action=\"/records\">\n<label>Filter by exact title <textarea name=\"title\" maxlength=\"100\" required></textarea></label>\n<button type=\"submit\">Filter</button>\n<a href=\"/records\">Reset</a>\n</form>\n<ul>\n",
        "<li><a href=\"/records/3\">{}</a></li>\n<li><a href=\"/records/2\">{}</a></li>\n",
        "<li><a href=\"/records/1\">&amp;&lt;&gt;&quot;&#39;&amp;amp;{{{{x}}}}é</a></li>\n</ul>\n",
        "<h2>New record</h2>\n<form method=\"post\" action=\"/records\">\n<input type=\"hidden\" name=\"csrf\" value=\"{}\">\n<label>Title <input name=\"title\" maxlength=\"100\" required></label>\n<label>Note <textarea name=\"note\" maxlength=\"1000\"></textarea></label>\n<button type=\"submit\">Add</button>\n</form>\n</body></html>\n"
    ), "&amp;".repeat(100), "&amp;".repeat(99), session(&srv).1);
    assert_eq!(r.body, expected);
    sql(&db, "DROP TABLE records");
    let r = get(&srv, "/records");
    assert_eq!(r.status, 500);
    assert_eq!(r.header("Content-Type"), Some("text/html; charset=utf-8"));
    assert_eq!(r.body, "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Error</title></head><body>\n<h1>Error</h1>\n<p>storage error</p>\n<p><a href=\"/records\">All records</a></p>\n</body></html>\n");
}

#[test]
fn records_exact_title_filter() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("title-filter");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    let initial = get(&srv, "/records");
    assert!(initial
        .body
        .contains("<form method=\"get\" action=\"/records\">"));
    assert!(initial
        .body
        .contains("<textarea name=\"title\" maxlength=\"100\" required></textarea>"));
    assert!(initial
        .body
        .contains("<button type=\"submit\">Filter</button>"));
    assert!(initial.body.contains("<a href=\"/records\">Reset</a>"));
    assert_eq!(post_form(&srv, "title=Other").status, 303);
    assert_eq!(post_form(&srv, "title=%3Ctag%3E%27+OR+1%3D1--").status, 303);
    assert_eq!(post_form(&srv, "title=%3Ctag%3E%27+OR+1%3D1--").status, 303);
    let r = get(&srv, "/records?title=%3Ctag%3E%27+OR+1%3D1--");
    assert_eq!(r.status, 200);
    assert_eq!(list_items(&r), 2);
    assert!(r
        .body
        .contains("required>&lt;tag&gt;&#39; OR 1=1--</textarea>"));
    assert!(!r.body.contains("/records/1\""));
    assert!(r.body.contains("&lt;tag&gt;"));
    assert!(r.body.contains("<p>Total records: 3</p>"));
    assert!(r.body.find("/records/3").unwrap() < r.body.find("/records/2").unwrap());
    assert_eq!(list_items(&get(&srv, "/records?title=Other")), 1);
    assert_eq!(list_items(&get(&srv, "/records?title=missing")), 0);
    let reset = get(&srv, "/records");
    assert_eq!(list_items(&reset), 3);
    assert!(reset.body.contains("required></textarea>"));
    assert_eq!(
        post_form(&srv, "title=%3C%2Ftextarea%3E%26%22%27").status,
        303
    );
    let escaped = get(&srv, "/records?title=%3C%2Ftextarea%3E%26%22%27");
    assert_eq!(escaped.status, 200);
    assert_eq!(list_items(&escaped), 1);
    assert!(escaped
        .body
        .contains("required>&lt;/textarea&gt;&amp;&quot;&#39;</textarea>"));
    for (query, status) in [
        ("title=", 422),
        ("title=%", 400),
        ("title=x&unknown=y", 400),
        ("title=x&title=x", 400),
        ("title=%FF", 422),
        ("title=%00", 422),
    ] {
        assert_eq!(
            get(&srv, &format!("/records?{query}")).status,
            status,
            "{query}"
        );
    }
    assert_eq!(
        get(&srv, &format!("/records?title={}", "a".repeat(101))).status,
        422
    );
    assert_eq!(
        get(&srv, &format!("/records?title={}", "a".repeat(100))).status,
        200
    );
    assert_eq!(
        get(&srv, &format!("/records?title={}", "a".repeat(4091))).status,
        413
    );
    assert_eq!(list_items(&get(&srv, "/records?title=other")), 0);
    sql_rows(&db, "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<205) INSERT INTO records (title, note) SELECT 'Other', '' FROM n");
    let capped = get(&srv, "/records?title=Other");
    assert_eq!(capped.status, 200);
    assert_eq!(list_items(&capped), 200);
    sql(&db, "DROP TABLE records");
    assert_eq!(get(&srv, "/records?title=Other").status, 500);
}

#[test]
fn records_json_list_is_bounded_escaped_and_reports_errors() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("json");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    let r = get(&srv, "/records.json");
    assert_eq!(r.status, 200);
    assert_eq!(
        r.header("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(r.body, "[]");
    assert_eq!(
        post_form(&srv, "title=%3Cscript%3E%22%5C%C3%A9").status,
        303
    );
    let r = get(&srv, "/records.json");
    assert_eq!(r.body, "[{\"id\":1,\"title\":\"<script>\\\"\\\\é\"}]");
    sql_rows(&db, "WITH RECURSIVE n(x) AS (VALUES(2) UNION ALL SELECT x+1 FROM n WHERE x<205) INSERT INTO records (title, note) SELECT 'More', '' FROM n");
    let r = get(&srv, "/records.json");
    let expected = format!(
        "[{}]",
        (6..=205)
            .rev()
            .map(|id| format!("{{\"id\":{id},\"title\":\"More\"}}"))
            .collect::<Vec<_>>()
            .join(",")
    );
    assert_eq!(r.body, expected);
    let r = send_raw(
        &srv,
        format!(
            "POST /records.json HTTP/1.1\r\nHost: x\r\n{}Connection: close\r\nContent-Length: 0\r\n\r\n",
            cookie_header(&srv)
        )
        .as_bytes(),
    );
    assert_eq!(r.status, 405);
    assert_eq!(r.header("Allow"), Some("GET"));
    sql(&db, "DROP TABLE records");
    let r = get(&srv, "/records.json");
    assert_eq!(r.status, 500);
    assert_eq!(
        r.header("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(r.body, "{\"error\":\"storage error\"}");
}

#[test]
fn records_json_list_discards_partial_output_and_recovers() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("json-partial");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    assert_eq!(post_form(&srv, "title=First").status, 303);
    assert_eq!(post_form(&srv, "title=Second").status, 303);
    // Descending ID order renders the valid second row before reading this title.
    sql(
        &db,
        "UPDATE records SET title = CAST(X'FF' AS TEXT) WHERE id = 1",
    );
    let r = get(&srv, "/records.json?before=3");
    assert_eq!(r.status, 500);
    assert_eq!(
        r.header("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(r.body, "{\"error\":\"storage error\"}");

    sql(&db, "UPDATE records SET title = 'First' WHERE id = 1");
    let r = get(&srv, "/records.json");
    assert_eq!(r.status, 200);
    assert_eq!(
        r.header("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(
        r.body,
        "[{\"id\":2,\"title\":\"Second\"},{\"id\":1,\"title\":\"First\"}]"
    );
}

#[test]
fn records_json_cursor_pages_and_filters() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("json-cursor");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    sql_rows(&db, "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<610) INSERT INTO records(id,title,note) SELECT x, CASE WHEN x % 5 = 0 THEN 'other' ELSE 'match' END, CASE WHEN x % 3 = 0 THEN '' ELSE char(39) || ' OR 1=1--<script>' END FROM n; DELETE FROM records WHERE id=302;");
    let note = "%27+OR+1%3D1--%3Cscript%3E";
    for (filter, kind) in [
        ("", 0),
        ("title=match", 1),
        ("note=%27+OR+1%3D1--%3Cscript%3E", 2),
        ("title=match&note=%27+OR+1%3D1--%3Cscript%3E", 3),
    ] {
        let expected: Vec<i64> = (1..=610)
            .rev()
            .filter(|id| {
                *id != 302
                    && (kind != 1 && kind != 3 || id % 5 != 0)
                    && (kind != 2 && kind != 3 || id % 3 != 0)
            })
            .collect();
        let mut seen = Vec::new();
        let mut cursor = 9223372036854775807_i64;
        loop {
            let target = if filter.is_empty() {
                format!("/records.json?before={cursor}")
            } else {
                format!("/records.json?{filter}&before={cursor}")
            };
            let r = get(&srv, &target);
            assert_eq!(r.status, 200, "{target}: {}", r.body);
            assert_eq!(
                r.header("Content-Type"),
                Some("application/json; charset=utf-8")
            );
            let ids: Vec<i64> = r
                .body
                .split("{\"id\":")
                .skip(1)
                .map(|part| part.split(',').next().unwrap().parse().unwrap())
                .collect();
            assert!(ids.len() <= 200);
            if ids.is_empty() {
                assert_eq!(r.body, "[]");
                break;
            }
            assert!(ids.iter().all(|id| *id < cursor));
            cursor = *ids.last().unwrap();
            seen.extend(ids);
        }
        assert_eq!(seen, expected);
    }
    for query in [
        format!("before=8&note={note}&title=match"),
        format!("note={note}&before=8&title=match"),
        format!("title=match&before=8&note={note}"),
    ] {
        assert_eq!(get(&srv, &format!("/records.json?{query}")).body, "[{\"id\":7,\"title\":\"match\"},{\"id\":4,\"title\":\"match\"},{\"id\":2,\"title\":\"match\"},{\"id\":1,\"title\":\"match\"}]");
    }
    assert_eq!(
        get(&srv, "/records.json?before=5&note=").body,
        "[{\"id\":3,\"title\":\"match\"}]"
    );
    sql_rows(
        &db,
        "INSERT INTO records(id,title,note) VALUES (611, 'a b', '')",
    );
    assert_eq!(
        get(&srv, "/records.json?title=a+b&before=612&note=").body,
        "[{\"id\":611,\"title\":\"a b\"}]"
    );
    for query in [
        "before=",
        "before=0",
        "before=01",
        "before=abc",
        "before=9223372036854775808",
        "before=2&before=1",
        "title=match&before=2&before=1",
    ] {
        let r = get(&srv, &format!("/records.json?{query}"));
        assert_eq!(r.status, 400, "{query}");
        assert_eq!(
            r.header("Content-Type"),
            Some("application/json; charset=utf-8")
        );
        let message = if query.contains("&before=") {
            "malformed title filter"
        } else {
            "invalid before cursor"
        };
        assert_eq!(r.body, format!("{{\"error\":\"{message}\"}}"), "{query}");
    }
    for (query, status) in [
        ("before=2&title=", 422),
        ("note=%FF&before=2", 422),
        ("before=2&title=x&title=y", 400),
    ] {
        let r = get(&srv, &format!("/records.json?{query}"));
        assert_eq!(r.status, status);
        assert!(r.body.starts_with("{\"error\":\""));
    }
    let r = get(&srv, "/records.json?before=2&note=%");
    assert_eq!(r.status, 400);
    assert_eq!(r.header("Content-Type"), Some("text/html; charset=utf-8"));
}

#[test]
fn records_json_exact_title_filter() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("json-title-filter");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    assert_eq!(post_form(&srv, "title=Other").status, 303);
    let hostile = "%27+OR+1%3D1--%22%5C%C3%A9";
    assert_eq!(post_form(&srv, &format!("title={hostile}")).status, 303);
    assert_eq!(post_form(&srv, &format!("title={hostile}")).status, 303);
    let r = get(&srv, &format!("/records.json?title={hostile}"));
    assert_eq!(r.status, 200);
    assert_eq!(
        r.header("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(r.body, "[{\"id\":3,\"title\":\"' OR 1=1--\\\"\\\\é\"},{\"id\":2,\"title\":\"' OR 1=1--\\\"\\\\é\"}]");
    assert_eq!(get(&srv, "/records.json?title=other").body, "[]");
    assert_eq!(get(&srv, "/records.json?title=missing").body, "[]");
    for (query, status) in [
        ("title=", 422),
        ("title=x&unknown=y", 400),
        ("title=x&title=x", 400),
        ("title=%FF", 422),
        ("title=%00", 422),
    ] {
        let r = get(&srv, &format!("/records.json?{query}"));
        assert_eq!(r.status, status, "{query}");
        assert_eq!(
            r.header("Content-Type"),
            Some("application/json; charset=utf-8")
        );
        assert!(r.body.starts_with("{\"error\":\""), "{}", r.body);
    }
    // Granite rejects malformed request targets before the application sees them.
    let r = get(&srv, "/records.json?title=%");
    assert_eq!(r.status, 400);
    assert_eq!(r.header("Content-Type"), Some("text/html; charset=utf-8"));
    assert_eq!(
        get(&srv, &format!("/records.json?title={}", "a".repeat(101))).status,
        422
    );
    assert_eq!(
        get(&srv, &format!("/records.json?title={}", "a".repeat(4091))).status,
        413
    );
    sql_rows(&db, "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<205) INSERT INTO records (title, note) SELECT 'Other', '' FROM n");
    let r = get(&srv, "/records.json?title=Other");
    let expected = format!(
        "[{}]",
        (9..=208)
            .rev()
            .map(|id| format!("{{\"id\":{id},\"title\":\"Other\"}}"))
            .collect::<Vec<_>>()
            .join(",")
    );
    assert_eq!(r.body, expected);
    sql(&db, "DROP TABLE records");
    let r = get(&srv, "/records.json?title=Other");
    assert_eq!(r.status, 500);
    assert_eq!(r.body, "{\"error\":\"storage error\"}");
}

#[test]
fn records_json_detail_round_trips_and_reports_errors() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("json_detail");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    assert_eq!(
        post_form(&srv, "title=%22%5C%C3%A9&note=line%0A%22%5C%E9%9B%AA%09%0D").status,
        303
    );
    let html = get(&srv, "/records/1");
    let r = get(&srv, "/records/1.json");
    assert_eq!(r.status, 200);
    assert_eq!(
        r.header("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(
        r.body,
        "{\"id\":1,\"title\":\"\\\"\\\\é\",\"note\":\"line\\n\\\"\\\\雪\\t\\r\"}"
    );
    assert_eq!(get(&srv, "/records/1").body, html.body);
    let r = get(&srv, "/records/2.json");
    assert_eq!(r.status, 404);
    assert_eq!(
        r.header("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(r.body, "{\"error\":\"no such record\"}");
    let html_missing = get(&srv, "/records/2");
    assert_eq!(html_missing.status, 404);
    assert_eq!(
        html_missing.header("Content-Type"),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(html_missing.body, "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Error</title></head><body>\n<h1>Error</h1>\n<p>no such record</p>\n<p><a href=\"/records\">All records</a></p>\n</body></html>\n");
    for target in [
        "/records/.json",
        "/records/0.json",
        "/records/01.json",
        "/records/x.json",
        "/records/9223372036854775808.json",
        "/records/1.json?x=1",
    ] {
        let r = get(&srv, target);
        assert_eq!(r.status, 404, "{target}");
        assert_eq!(r.header("Content-Type"), Some("text/html; charset=utf-8"));
    }
    // Other methods on a well-formed JSON path are 405 (Allow: GET), whether
    // or not the record exists; a malformed id stays 404.
    for target in ["/records/1.json", "/records/2.json"] {
        let r = post_to(&srv, target, "");
        assert_eq!(r.status, 405, "{target}");
        assert_eq!(r.header("Allow"), Some("GET"));
    }
    assert_eq!(post_to(&srv, "/records/0.json", "").status, 404);
    sql(&db, "DROP TABLE records");
    let html_error = get(&srv, "/records/1");
    assert_eq!(html_error.status, 500);
    assert_eq!(
        html_error.header("Content-Type"),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(html_error.body, "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Error</title></head><body>\n<h1>Error</h1>\n<p>storage error</p>\n<p><a href=\"/records\">All records</a></p>\n</body></html>\n");
    let r = get(&srv, "/records/1.json");
    assert_eq!(r.status, 500);
    assert_eq!(
        r.header("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(r.body, "{\"error\":\"storage error\"}");
}

#[test]
fn records_json_detail_recovers_from_invalid_note() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("json-detail-invalid-note");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    assert_eq!(post_form(&srv, "title=First&note=original").status, 303);
    assert_eq!(post_form(&srv, "title=Second&note=untouched").status, 303);
    sql(
        &db,
        "UPDATE records SET note = CAST(X'FF' AS TEXT) WHERE id = 1",
    );

    let r = get(&srv, "/records/1.json");
    assert_eq!(r.status, 500);
    assert_eq!(
        r.header("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(r.body, "{\"error\":\"storage error\"}");

    let r = get(&srv, "/records/2.json");
    assert_eq!(r.status, 200);
    assert_eq!(
        r.header("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(
        r.body,
        "{\"id\":2,\"title\":\"Second\",\"note\":\"untouched\"}"
    );

    sql(&db, "UPDATE records SET note = 'repaired' WHERE id = 1");
    let r = get(&srv, "/records/1.json");
    assert_eq!(r.status, 200);
    assert_eq!(
        r.header("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(
        r.body,
        "{\"id\":1,\"title\":\"First\",\"note\":\"repaired\"}"
    );
}

/// The local address of the listening TCP socket on `port`, from
/// `/proc/net/tcp` (Linux); `None` when unavailable.
fn listen_addr(port: u16) -> Option<String> {
    let table = std::fs::read_to_string("/proc/net/tcp").ok()?;
    let want = format!(":{port:04X}");
    table.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (f.len() > 3 && f[1].ends_with(&want) && f[3] == "0A").then(|| f[1].to_string())
    })
}

// List, create and show over HTTP against a temporary SQLite database; stored
// text is escaped in HTML; records persist across a server restart; the server
// listens on 127.0.0.1 only.
#[test]
fn records_list_create_show_and_persist() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("crud");
    let db = s.dir.join("app.db");
    {
        let srv = start(&db, &s.dir);
        if std::path::Path::new("/proc/net/tcp").exists() {
            let addr = listen_addr(srv.port).expect("listening socket in /proc/net/tcp");
            assert!(
                addr.starts_with("0100007F:"),
                "listener bound to {addr}, expected 127.0.0.1"
            );
        }

        let r = get(&srv, "/records");
        assert_eq!(r.status, 200, "{}", r.head);
        assert_eq!(r.header("Content-Type"), Some("text/html; charset=utf-8"));
        assert_eq!(list_items(&r), 0);
        assert!(r
            .body
            .contains("<form method=\"post\" action=\"/records\">"));

        // `+` is a space; %XX decodes; markup in data must come back escaped.
        let r = post_form(
            &srv,
            "title=%3Cscript%3Ealert(1)%3C%2Fscript%3E+%26+%22O%27Brien%22&note=line1%0Aline2+%C3%A9",
        );
        assert_eq!(r.status, 303, "{}\n{}", r.head, r.body);
        assert_eq!(r.header("Location"), Some("/records/1"));

        let r = post_form(&srv, "title=Second");
        assert_eq!(r.status, 303, "{}", r.body);
        assert_eq!(r.header("Location"), Some("/records/2"));

        let r = get(&srv, "/records/1");
        assert_eq!(r.status, 200);
        assert!(
            r.body.contains(
                "<h2>&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;O&#39;Brien&quot;</h2>"
            ),
            "{}",
            r.body
        );
        assert!(r.body.contains("<pre>line1\nline2 é</pre>"), "{}", r.body);
        assert!(!r.body.contains("<script>"));

        let r = get(&srv, "/records/2");
        assert_eq!(r.status, 200);
        assert!(r.body.contains("<h2>Second</h2><") || r.body.contains("<h2>Second</h2>\n"));
        assert!(r.body.contains("<pre></pre>"), "empty note: {}", r.body);

        let r = get(&srv, "/records");
        assert_eq!(list_items(&r), 2);
        // Newest first.
        let p2 = r.body.find("<a href=\"/records/2\">Second</a>").unwrap();
        let p1 = r
            .body
            .find("<a href=\"/records/1\">&lt;script&gt;")
            .unwrap();
        assert!(p2 < p1, "{}", r.body);
    }
    // Check SQLite storage directly: both values are TEXT, never NULL, and
    // their bytes match the submitted notes exactly.
    sql(
        &db,
        "CREATE TEMP TABLE assertion (ok INTEGER CHECK(ok = 1)); \
         INSERT INTO assertion SELECT count(*) = 2 FROM records WHERE \
         (id = 1 AND typeof(note) = 'text' AND hex(note) = '6C696E65310A6C696E653220C3A9') OR \
         (id = 2 AND typeof(note) = 'text' AND hex(note) = '');",
    );
    // Restart on the same database file: the records are still there.
    let srv = start(&db, &s.dir);
    let r = get(&srv, "/records");
    assert_eq!(r.status, 200);
    assert_eq!(list_items(&r), 2, "{}", r.body);
    let r = get(&srv, "/records/2");
    assert_eq!(r.status, 200);
    assert!(r.body.contains("Second"));
    assert!(r.body.contains("<pre></pre>"));
    let r = get(&srv, "/records/1");
    assert!(r.body.contains("<pre>line1\nline2 é</pre>"));
    let r = post_form(&srv, "title=Third&note=n");
    assert_eq!(r.header("Location"), Some("/records/3"));
}

// Exercise the complete mutation journey through real server processes, including
// persistence of the edited and deleted states and isolation of a second row.
#[test]
fn records_mutation_journey_survives_restart() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("mutation_journey");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    for (body, location) in [
        ("title=First&note=original", "/records/1"),
        ("title=Other&note=untouched", "/records/2"),
    ] {
        let r = post_form(&srv, body);
        assert_eq!(r.status, 303, "{}", r.body);
        assert_eq!(r.header("Location"), Some(location));
    }
    let detail = get(&srv, "/records/1");
    assert_eq!(detail.status, 200);
    assert!(detail.body.contains("<h2>First</h2>"));
    assert!(detail.body.contains("<pre>original</pre>"));
    assert!(detail.body.contains("href=\"/records/1/edit\""));
    let edit = get(&srv, "/records/1/edit");
    assert_eq!(edit.status, 200);
    assert!(edit.body.contains("First</textarea>"));
    assert!(edit.body.contains("original</textarea>"));
    let rejected = post_to(&srv, "/records/1", "title=");
    assert_eq!(rejected.status, 422);
    assert!(rejected.header("Location").is_none());
    assert_eq!(get(&srv, "/records/1").body, detail.body);
    let updated = post_to(
        &srv,
        "/records/1",
        "title=%3Cedited%3E+%26&note=line%0A%C3%A9",
    );
    assert_eq!(updated.status, 303);
    assert_eq!(updated.header("Location"), Some("/records/1"));
    drop(srv);

    // Static SQL literals assert exact rows and bytes independently of HTML.
    sql(&db, "CREATE TEMP TABLE assertion (ok INTEGER CHECK(ok = 1)); \
        INSERT INTO assertion SELECT count(*) = 2 FROM records; \
        INSERT INTO assertion SELECT count(*) = 1 FROM records WHERE id = 1 AND title = '<edited> &' AND hex(note) = '6C696E650AC3A9'; \
        INSERT INTO assertion SELECT count(*) = 1 FROM records WHERE id = 2 AND title = 'Other' AND note = 'untouched';");
    let srv = start(&db, &s.dir);
    let detail = get(&srv, "/records/1");
    assert_eq!(detail.status, 200);
    assert!(detail.body.contains("<h2>&lt;edited&gt; &amp;</h2>"));
    assert!(detail.body.contains("<pre>line\né</pre>"));
    assert!(detail.body.contains("href=\"/records/1/delete\""));
    let confirmation = get(&srv, "/records/1/delete");
    assert_eq!(confirmation.status, 200);
    assert!(confirmation.body.contains("<h2>&lt;edited&gt; &amp;</h2>"));
    assert!(confirmation.body.contains("action=\"/records/1/delete\""));
    assert_eq!(get(&srv, "/records/1").body, detail.body);
    let deleted = post_to(&srv, "/records/1/delete", "");
    assert_eq!(deleted.status, 303);
    assert_eq!(deleted.header("Location"), Some("/records"));
    assert_eq!(post_to(&srv, "/records/1/delete", "").status, 404);
    drop(srv);

    sql(&db, "CREATE TEMP TABLE assertion (ok INTEGER CHECK(ok = 1)); \
        INSERT INTO assertion SELECT count(*) = 1 FROM records; \
        INSERT INTO assertion SELECT count(*) = 1 FROM records WHERE id = 2 AND title = 'Other' AND note = 'untouched';");
    let srv = start(&db, &s.dir);
    assert_eq!(get(&srv, "/records/1").status, 404);
    assert_eq!(get(&srv, "/records/1/delete").status, 404);
    let other = get(&srv, "/records/2");
    assert_eq!(other.status, 200);
    assert!(other.body.contains("<h2>Other</h2>"));
    assert!(other.body.contains("<pre>untouched</pre>"));
    let list = get(&srv, "/records");
    assert_eq!(list.status, 200);
    assert_eq!(list_items(&list), 1);
    assert!(list.body.contains("<a href=\"/records/2\">Other</a>"));
}

#[test]
fn records_edit_navigation_round_trip() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("edit_navigation");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    assert_eq!(post_form(&srv, "title=untouched&note=keep").status, 303);
    let created = post_form(&srv, "title=old+%26+value&note=%3Cold%3E");
    assert_eq!(created.status, 303);
    let detail = created.header("Location").unwrap();
    assert_eq!(detail, "/records/2");
    let page = get(&srv, detail);
    assert_eq!(page.status, 200);
    let link = format!("<a href=\"{detail}/edit\">Edit</a>");
    assert!(page.body.contains(&link), "{}", page.body);
    let edit = get(&srv, &format!("{detail}/edit"));
    assert_eq!(edit.status, 200);
    assert!(edit.body.contains("old &amp; value</textarea>"));
    assert!(edit.body.contains("&lt;old&gt;</textarea>"));
    assert!(edit.body.contains(&format!("action=\"{detail}\"")));
    let rejected = post_to(&srv, detail, "title=");
    assert_eq!(rejected.status, 422);
    assert!(rejected.header("Location").is_none());
    assert_eq!(get(&srv, detail).body, page.body);
    let updated = post_to(&srv, detail, "title=%3Cnew%3E+%26+%27&note=%3Cscript%3E");
    assert_eq!(updated.status, 303);
    assert_eq!(updated.header("Location"), Some(detail));
    let reloaded = get(&srv, updated.header("Location").unwrap());
    assert_eq!(reloaded.status, 200);
    assert!(reloaded.body.contains("<h2>&lt;new&gt; &amp; &#39;</h2>"));
    assert!(reloaded.body.contains("<pre>&lt;script&gt;</pre>"));
    assert!(reloaded.body.contains(&link));
    let other = get(&srv, "/records/1");
    assert!(other.body.contains("<h2>untouched</h2>"));
    assert!(other.body.contains("<pre>keep</pre>"));
    assert!(other.body.contains("<a href=\"/records/1/edit\">Edit</a>"));
    assert_eq!(get(&srv, "/records/3").status, 404);
}

#[test]
fn records_edit_form_escapes_values_and_handles_errors() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("edit");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    let created = post_form(
        &srv,
        "title=%3C%2Ftextarea%3E%26%22%27&note=%0A%3Cscript%3E%26%22%27%0D%3C%2Ftextarea%3E",
    );
    assert_eq!(created.status, 303);
    let r = get(&srv, "/records/1/edit");
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.header("Content-Type"), Some("text/html; charset=utf-8"));
    assert!(r
        .body
        .contains("<form method=\"post\" action=\"/records/1\">"));
    assert!(
        r.body
            .contains("&lt;/textarea&gt;&amp;&quot;&#39;</textarea>"),
        "{}",
        r.body
    );
    assert!(
        r.body
            .contains("\n\n&lt;script&gt;&amp;&quot;&#39;&#13;&lt;/textarea&gt;</textarea>"),
        "{}",
        r.body
    );
    for target in [
        "/records/2/edit",
        "/records/01/edit",
        "/records/0/edit",
        "/records/9223372036854775808/edit",
        "/records/1/edit?x=1",
    ] {
        assert_eq!(get(&srv, target).status, 404, "{target}");
    }
    sql(&db, "DROP TABLE records");
    let r = get(&srv, "/records/1/edit");
    assert_eq!(r.status, 500);
    assert!(r.body.contains("storage error"));
}

// Invalid forms are rejected with a predictable status and store nothing;
// unknown ids and routes are 404, other verbs on /records are 405, and Granite's
// own read failures (oversized body) are answered without reaching the app.
#[test]
fn records_rejects_bad_input_and_routes() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("bad");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);

    let long_title = format!("title={}", "a".repeat(101));
    let long_note = format!("title=t&note={}", "b".repeat(1001));
    let cases: Vec<(&str, u16, &str)> = vec![
        // Malformed encoding (400).
        ("title", 400, "name=value"),
        ("title=a&", 400, "name=value"),
        ("&title=a", 400, "name=value"),
        ("title=a&&note=b", 400, "name=value"),
        ("title=%zz", 400, "percent-escape"),
        ("title=abc%4", 400, "percent-escape"),
        ("title=a&title=b", 400, "repeated field title"),
        ("title=a&note=b&note=c", 400, "repeated field note"),
        ("title=a&admin=1", 400, "unknown field"),
        ("title=a&%74itle=b", 400, "repeated field title"),
        ("title=a&%61dmin=1", 400, "unknown field"),
        ("title=a&note", 400, "name=value"),
        ("title=a&admin=%zz", 400, "percent-escape"),
        ("title=%FF&title=b", 400, "repeated field title"),
        ("title=%FF&admin=x", 400, "unknown field"),
        ("title=a&=x", 400, "unknown field"),
        // Invalid values (422).
        ("", 422, "title is required"),
        ("note=x", 422, "title is required"),
        ("title=", 422, "title is required"),
        (&long_title, 422, "at most 100 bytes"),
        (&long_note, 422, "at most 1000 bytes"),
        ("title=%FF", 422, "valid UTF-8"),
        ("title=a&note=%FF", 422, "valid UTF-8"),
        ("title=a\u{7f}", 422, "control characters"),
        ("title=a%0Ab", 422, "control characters"),
        ("title=a&note=%00", 422, "control characters"),
        ("title=a%7F", 422, "control characters"),
    ];
    for (body, status, why) in &cases {
        let r = post_form(&srv, body);
        assert_eq!(r.status, *status, "body {body:?}: {}", r.body);
        assert!(r.body.contains(why), "body {body:?}: {}", r.body);
    }
    // Boundary values are accepted.
    let ok_title = format!("title={}&note={}", "a".repeat(100), "b".repeat(1000));
    let r = post_form(&srv, &ok_title);
    assert_eq!(r.status, 303, "{}", r.body);
    assert_eq!(r.header("Location"), Some("/records/1"));
    let r = get(&srv, "/records");
    assert_eq!(list_items(&r), 1, "only the valid record is stored");

    let r = post_form(&srv, "note=line%0Araw é&%74itle=A+B%3DC");
    assert_eq!(r.status, 303, "{}", r.body);
    let r = get(&srv, "/records/2");
    assert!(r.body.contains("A B=C"), "{}", r.body);
    assert!(r.body.contains("line\nraw é"), "{}", r.body);
    sql(
        &db,
        "CREATE TEMP TABLE assertion (ok INTEGER CHECK(ok = 1)); \
         INSERT INTO assertion SELECT count(*) = 1 FROM records WHERE id = 2 AND \
         hex(title) = '4120423D43' AND hex(note) = '6C696E650A72617720C3A9';",
    );

    for t in [
        "/records/0",
        "/records/01",
        "/records/3",
        "/records/abc",
        "/records/1x",
        "/records/-1",
        "/records/1?x=1",
        "/records/",
        "/records?x=1",
        "/",
        "/nope",
    ] {
        let r = get(&srv, t);
        assert_eq!(r.status, 404, "GET {t}: {}", r.body);
    }
    let r = send_raw(
        &srv,
        b"DELETE /records HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(r.status, 405);
    assert_eq!(r.header("Allow"), Some("GET, POST"));
    let r = send_raw(
        &srv,
        b"DELETE /records/1 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(r.status, 405);
    assert_eq!(r.header("Allow"), Some("GET, POST"));

    // Oversized body: Granite answers 413 before reading it.
    let r = send_raw(
        &srv,
        b"POST /records HTTP/1.1\r\nHost: x\r\nContent-Length: 5000\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(r.status, 413);
    // Malformed request line: 400 from the reader.
    let r = send_raw(&srv, b"GARBAGE\r\n\r\n");
    assert_eq!(r.status, 400);

    // Still serving, and only the two valid submissions were stored.
    let r = get(&srv, "/records/1");
    assert_eq!(r.status, 200);
    let r = get(&srv, "/records");
    assert_eq!(list_items(&r), 2);
}

// Usage errors exit 2 without serving; an unopenable database exits 1.
#[test]
fn records_usage_errors() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("usage");
    let pf = s.dir.join("port");
    let run = |args: &[&str]| {
        Command::new(app())
            .args(args)
            .output()
            .expect("run records")
            .status
            .code()
    };
    let pfs = pf.to_str().unwrap();
    let dbs = s.dir.join("u.db");
    let dbs = dbs.to_str().unwrap();
    assert_eq!(run(&[]), Some(2));
    assert_eq!(run(&["list", dbs, pfs]), Some(2));
    assert_eq!(run(&["serve", dbs]), Some(2));
    assert_eq!(run(&["serve", dbs, pfs, "70000"]), Some(2));
    assert_eq!(run(&["serve", dbs, pfs, "x"]), Some(2));
    assert_eq!(run(&["serve", dbs, pfs, "0", "0"]), Some(2));
    let bad_db = s.dir.join("missing-dir").join("x.db");
    assert_eq!(run(&["serve", bad_db.to_str().unwrap(), pfs]), Some(1));
    assert!(!pf.exists(), "no port file on a failed start");
}

#[test]
fn records_configuration_validation() {
    if !toolchain_ok() {
        return;
    }
    let s = Scratch::new("config");
    let db = s.dir.join("missing").join("db");
    let pf = s.dir.join("port");
    let db = db.to_str().unwrap();
    let pf = pf.to_str().unwrap();
    let usage = "records: usage: serve <db> <portfile> [port] [timeout_ms]\n       records adduser <db> <username> (password on stdin)\n       records claim <db> <username>\n       records backup <db> <dest>\n";
    let command = "records: expected serve command\n";
    let port = "records: port must be 1 to 9 decimal digits in 0..65535\n";
    let timeout = "records: timeout must be 1 to 9 decimal digits in 1..999999999\n";
    for (args, expected) in [
        (vec![], usage),
        (vec!["serve", db], usage),
        (vec!["wrong", db, pf], command),
        (vec!["serve", db, pf, ""], port),
        (vec!["serve", db, pf, "-1"], port),
        (vec!["serve", db, pf, "65536"], port),
        (vec!["serve", db, pf, "0000000000"], port),
        (vec!["serve", db, pf, "0", ""], timeout),
        (vec!["serve", db, pf, "0", "0"], timeout),
        (vec!["serve", db, pf, "0", "-1"], timeout),
        (vec!["serve", db, pf, "0", "1000000000"], timeout),
        (vec!["serve", db, pf, "bad", "bad"], port),
    ] {
        let out = Command::new(app())
            .args(&args)
            .env("RECORDS_SECRET", "sentinel-secret")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty());
        assert_eq!(out.stderr, expected.as_bytes(), "{args:?}");
        assert!(!s.dir.join("port").exists());
    }
    // An unopenable database proves validation passed without relying on a free fixed port.
    for args in [
        vec!["serve", db, pf],
        vec!["serve", db, pf, "65535", "999999999"],
        vec!["serve", db, pf, "000000000", "000000001", "ignored"],
    ] {
        let out = Command::new(app()).args(&args).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        // ADR 0105: a startup failure says why on stderr.
        assert_eq!(
            out.stderr, b"records: cannot open the database\n",
            "{args:?}"
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let invalid = std::ffi::OsStr::from_bytes(b"bad\xff");
        for path_index in [2, 3] {
            let mut cmd = Command::new(app());
            cmd.arg("serve");
            cmd.arg(if path_index == 2 {
                invalid
            } else {
                std::ffi::OsStr::new(db)
            });
            cmd.arg(if path_index == 3 {
                invalid
            } else {
                std::ffi::OsStr::new(pf)
            });
            let out = cmd.output().unwrap();
            assert_eq!(out.status.code(), Some(2));
            assert_eq!(
                out.stderr,
                b"records: database and port file paths must be UTF-8\n"
            );
            assert!(out.stdout.is_empty());
        }
    }
}

#[cfg(unix)]
#[test]
fn records_configuration_diagnostic_write_failures_exit_two() {
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::process::Stdio;

    if !toolchain_ok() {
        return;
    }
    let (reader, writer) = UnixStream::pair().unwrap();
    drop(reader);
    // Reset inherited dispositions so the test exercises the application's setup.
    let status = Command::new("sh")
        .arg("-c")
        .arg("trap - PIPE; exec \"$0\"")
        .arg(app())
        .stderr(Stdio::from(OwnedFd::from(writer)))
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(2));

    let s = Scratch::new("config-stderr-limit");
    let stderr = std::fs::File::create(s.dir.join("stderr")).unwrap();
    let status = Command::new("sh")
        .arg("-c")
        .arg("trap - XFSZ; ulimit -f 0 && exec \"$0\"")
        .arg(app())
        .stderr(Stdio::from(stderr))
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(2));
}

/// Build (once) a tiny C helper that runs one SQL script against a database
/// file with `sqlite3_exec`, so tests can prepare states the HTTP surface cannot
/// reach (huge rowids, a UTF-16 database).
fn sql_tool() -> &'static Path {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    EXE.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("records-sqltool-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let c = dir.join("sqlx.c");
        std::fs::write(
            &c,
            concat!(
                "#include <sqlite3.h>\n#include <stdio.h>\n",
                "int main(int c, char **v) {\n",
                "  sqlite3 *db = 0; char *e = 0;\n",
                "  if (c != 3) return 2;\n",
                "  if (sqlite3_open(v[1], &db) != SQLITE_OK) return 1;\n",
                "  int rc = sqlite3_exec(db, v[2], 0, 0, &e);\n",
                "  if (e) fprintf(stderr, \"%s\\n\", e);\n",
                "  sqlite3_close(db);\n",
                "  return rc == SQLITE_OK ? 0 : 1;\n",
                "}\n"
            ),
        )
        .unwrap();
        let exe = dir.join("sqlx");
        let out = Command::new(cc())
            .arg(&c)
            .arg("-lsqlite3")
            .arg("-o")
            .arg(&exe)
            .output()
            .expect("spawn cc");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        exe
    })
}

/// A helper that opens `argv[1]`, takes SQLite's exclusive lock (BEGIN
/// EXCLUSIVE, which in rollback-journal mode blocks readers too), prints
/// "locked", holds the lock for `argv[2]` milliseconds, then commits.
fn lock_tool() -> &'static Path {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    EXE.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("records-locktool2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let c = dir.join("lockx.c");
        std::fs::write(
            &c,
            concat!(
                "#include <sqlite3.h>\n#include <stdio.h>\n#include <stdlib.h>\n",
                "#include <unistd.h>\n",
                "int main(int c, char **v) {\n",
                "  sqlite3 *db = 0;\n",
                "  if (c != 3) return 2;\n",
                "  if (sqlite3_open(v[1], &db) != SQLITE_OK) return 1;\n",
                "  if (sqlite3_exec(db, \"BEGIN EXCLUSIVE\", 0, 0, 0) != SQLITE_OK) return 1;\n",
                "  printf(\"locked\\n\"); fflush(stdout);\n",
                "  usleep((useconds_t)atoi(v[2]) * 1000);\n",
                "  int rc = sqlite3_exec(db, \"COMMIT\", 0, 0, 0);\n",
                "  sqlite3_close(db);\n",
                "  return rc == SQLITE_OK ? 0 : 1;\n",
                "}\n"
            ),
        )
        .unwrap();
        let exe = dir.join("lockx");
        let out = Command::new(cc())
            .arg(&c)
            .arg("-lsqlite3")
            .arg("-o")
            .arg(&exe)
            .output()
            .expect("spawn cc");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        exe
    })
}

/// Take the write lock on `db` for `ms` milliseconds; returns once it is held.
fn hold_lock(db: &Path, ms: u32) -> std::process::Child {
    use std::io::BufRead;
    let mut child = Command::new(lock_tool())
        .arg(db)
        .arg(ms.to_string())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn lock helper");
    let mut line = String::new();
    std::io::BufReader::new(child.stdout.as_mut().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(line, "locked\n");
    child
}

/// Run `script` with its `INSERT INTO records` rows owned by the test
/// client's user (ADR 0104), adding the user first if needed. The rows go
/// through a temporary table whose trigger copies each one, in order, into
/// `records` with the owner, so the scripts keep their two- or three-column
/// form and any later statement sees the rows.
fn sql_rows(db: &Path, script: &str) {
    let (code, err) = adduser(db, CLIENT_USER, format!("{CLIENT_PASSWORD}\n").as_bytes());
    assert!(code == Some(0) || code == Some(1), "adduser: {err}");
    assert!(script.contains("INSERT INTO records"), "{script}");
    let prelude = "CREATE TEMP TABLE t (id INTEGER, title TEXT, note TEXT); \
        CREATE TEMP TRIGGER t_copy AFTER INSERT ON t BEGIN \
        INSERT INTO records (id, title, note, owner_id) VALUES (NEW.id, NEW.title, NEW.note, \
        (SELECT id FROM users WHERE username = 'tester')); END; ";
    let body = script
        .replace("INSERT INTO records (", "INSERT INTO temp.t (")
        .replace("INSERT INTO records(", "INSERT INTO temp.t (");
    sql(db, &format!("{prelude}{body}"));
}

fn sql(db: &Path, script: &str) {
    let out = Command::new(sql_tool())
        .arg(db)
        .arg(script)
        .output()
        .expect("run sql helper");
    assert!(
        out.status.success(),
        "sql {script:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Wait up to ~10 s for `child` to exit; kill it and return `None` otherwise.
fn wait_exit(mut child: std::process::Child) -> Option<i32> {
    for _ in 0..1000 {
        if let Ok(Some(st)) = child.try_wait() {
            return st.code();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

#[test]
fn records_before_cursor_pages() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("cursor");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    let empty = get(&srv, "/records");
    assert_eq!(list_items(&empty), 0);
    assert!(!empty.body.contains(">Older records</a>"));
    sql_rows(&db, "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<405) INSERT INTO records(id,title,note) SELECT x, 'row', '' FROM n; DELETE FROM records WHERE id=203;");
    let mut seen = Vec::new();
    let mut target = "/records".to_string();
    loop {
        let r = get(&srv, &target);
        assert_eq!(r.status, 200, "{target}: {}", r.body);
        let ids: Vec<i64> = r
            .body
            .split("<li><a href=\"/records/")
            .skip(1)
            .map(|part| part.split('\"').next().unwrap().parse().unwrap())
            .collect();
        assert!(ids.len() <= 200);
        let links: Vec<_> = r.body.split("<a href=\"/records?before=").skip(1).collect();
        assert!(links.len() <= 1);
        if let Some(link) = links.first() {
            let cursor = link.split("\">Older records</a>").next().unwrap();
            let id: i64 = cursor.parse().unwrap();
            assert_eq!(cursor, id.to_string());
            assert_eq!(Some(&id), ids.last());
            target = format!("/records?before={cursor}");
        }
        seen.extend(ids);
        if links.is_empty() {
            break;
        }
    }
    let expected: Vec<i64> = (1..=405).rev().filter(|id| *id != 203).collect();
    assert_eq!(seen, expected);
    for (target, items, link) in [
        ("/records?before=201", 200, false),
        ("/records?before=202", 200, true),
        ("/records?before=1", 0, false),
        ("/records?title=row", 200, true),
        ("/records?title=missing", 0, false),
    ] {
        let r = get(&srv, target);
        assert_eq!(list_items(&r), items, "{target}");
        assert_eq!(r.body.contains(">Older records</a>"), link, "{target}");
    }
    for target in [
        "/records?before=",
        "/records?before=0",
        "/records?before=01",
        "/records?before=-1",
        "/records?before=1x",
        "/records?before=1&x=2",
        "/records?before=9223372036854775808",
        "/records?before=99999999999999999999",
    ] {
        assert_eq!(get(&srv, target).status, 400, "{target}");
    }
    assert_eq!(list_items(&get(&srv, "/records?before=1")), 0);
    assert_eq!(
        list_items(&get(&srv, "/records?before=9223372036854775807")),
        200
    );
    assert_eq!(get(&srv, "/records?other=1").status, 404);
}

#[test]
fn records_filtered_cursor_pages() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("filtered-cursor");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    sql_rows(&db, "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<610) INSERT INTO records(id,title,note) SELECT x, CASE WHEN x % 3 = 0 THEN 'other' ELSE '<tag>'' OR 1=1--' END, '' FROM n; DELETE FROM records WHERE id=302;");
    let mut seen = Vec::new();
    let mut target = "/records?title=%3Ctag%3E%27+OR+1%3D1--".to_string();
    loop {
        let r = get(&srv, &target);
        assert_eq!(r.status, 200, "{target}: {}", r.body);
        assert!(r
            .body
            .contains("required>&lt;tag&gt;&#39; OR 1=1--</textarea>"));
        let ids: Vec<i64> = r
            .body
            .split("<li><a href=\"/records/")
            .skip(1)
            .map(|part| part.split('"').next().unwrap().parse().unwrap())
            .collect();
        assert!(ids.len() <= 200);
        if ids.is_empty() {
            break;
        }
        target = format!(
            "/records?before={}&title=%3Ctag%3E%27+OR+1%3D1--",
            ids.last().unwrap()
        );
        seen.extend(ids);
    }
    let expected: Vec<i64> = (1..=610)
        .rev()
        .filter(|id| id % 3 != 0 && *id != 302)
        .collect();
    assert_eq!(seen, expected);
    let reversed = get(&srv, "/records?title=%3Ctag%3E%27+OR+1%3D1--&before=5");
    assert_eq!(reversed.status, 200);
    assert_eq!(list_items(&reversed), 3);
    for (query, status) in [
        ("title=x&before=0", 400),
        ("before=01&title=x", 400),
        ("title=x&before=9223372036854775808", 400),
        ("before=2&title=", 422),
        ("title=%FF&before=2", 422),
        ("before=2&title=%", 400),
        ("title=x&before=2&before=1", 400),
        ("before=2&title=x&title=x", 400),
        ("before=2&title=x&other=y", 400),
    ] {
        assert_eq!(
            get(&srv, &format!("/records?{query}")).status,
            status,
            "{query}"
        );
    }
}

// Every id SQLite can assign is retrievable at the URL the app publishes,
// including 19-digit ids up to i64::MAX; anything beyond is 404, not an
// overflow.
#[test]
fn records_large_ids_are_retrievable() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("bigid");
    let db = s.dir.join("app.db");
    drop(start(&db, &s.dir)); // creates the app's schema
    sql_rows(
        &db,
        "INSERT INTO records (id, title, note) VALUES (999999999999999999, 'eighteen', '')",
    );
    let srv = start(&db, &s.dir);
    let r = post_form(&srv, "title=nineteen&note=n19");
    assert_eq!(r.status, 303, "{}", r.body);
    assert_eq!(r.header("Location"), Some("/records/1000000000000000000"));
    let r = get(&srv, "/records/1000000000000000000");
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.contains("<h2>nineteen</h2>"), "{}", r.body);
    assert!(r.body.contains("<pre>n19</pre>"), "{}", r.body);
    let r = get(&srv, "/records");
    assert!(r
        .body
        .contains("<a href=\"/records/1000000000000000000\">nineteen</a>"));
    drop(srv);

    sql_rows(
        &db,
        "INSERT INTO records (id, title, note) VALUES (9223372036854775807, 'max', '')",
    );
    let srv = start(&db, &s.dir);
    let r = get(&srv, "/records.json");
    assert!(
        r.body
            .starts_with("[{\"id\":9223372036854775807,\"title\":\"max\"}"),
        "{}",
        r.body
    );
    let r = get(&srv, "/records/9223372036854775807");
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.contains("<h2>max</h2>"), "{}", r.body);
    for t in [
        "/records/9223372036854775806",
        "/records/9223372036854775808",
        "/records/9999999999999999999",
        "/records/10000000000000000000",
        "/records/01000000000000000000",
    ] {
        let r = get(&srv, t);
        assert_eq!(r.status, 404, "GET {t}: {}", r.body);
    }
    // At i64::MAX, AUTOINCREMENT cannot assign another id: a predictable 500,
    // and nothing is stored.
    let r = post_form(&srv, "title=overflow");
    assert_eq!(r.status, 500, "{}", r.body);
    assert!(r.body.contains("storage error"));
    let r = get(&srv, "/records");
    assert_eq!(list_items(&r), 3, "{}", r.body);
}

// A database that is not UTF-8 is refused at startup (the schema's byte limits
// would disagree with the validator's UTF-8 limits), with no port published.
#[test]
fn records_refuses_utf16_database() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("utf16");
    let db = s.dir.join("u16.db");
    sql(&db, "PRAGMA encoding = 'UTF-16le'; CREATE TABLE other (x);");
    let pf = s.dir.join("port");
    let child = Command::new(app())
        .arg("serve")
        .arg(&db)
        .arg(&pf)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn records");
    assert_eq!(wait_exit(child), Some(1), "UTF-16 database must be refused");
    assert!(!pf.exists(), "no port file on a refused database");
}

// If the port cannot be fully written to the freshly created port file, the
// server exits 1 instead of serving on an unpublished port, and leaves no
// newline-terminated (i.e. published) port behind. The write failure is forced
// with a zero file-size limit; the launcher RESETS SIGXFSZ to its default
// (fatal) disposition, so the clean exit 1 (not death by signal, 128+25) shows
// the app itself makes the signal non-fatal. The database is prepared
// beforehand so startup needs no database writes.
#[test]
fn records_port_file_write_failure_exits() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    if !Path::new("/bin/sh").exists() {
        eprintln!("skipping: no /bin/sh");
        return;
    }
    let s = Scratch::new("portfail");
    let db = s.dir.join("app.db");
    drop(start(&db, &s.dir)); // schema exists; startup is then read-only
    let pf = s.dir.join("port2");
    let child = spawn_limited(&db, &pf, 0);
    assert_eq!(wait_exit(child), Some(1), "server must not keep serving");
    let content = std::fs::read(&pf).expect("port file was created");
    assert!(!content.ends_with(b"\n"), "no published port: {content:?}");
}

/// Run `records serve <db> <pf>` under a file-size limit of `blocks` shell
/// blocks with SIGXFSZ reset to its default (fatal) disposition.
fn spawn_limited(db: &Path, pf: &Path, blocks: u32) -> std::process::Child {
    Command::new("/bin/sh")
        .arg("-c")
        .arg(format!(
            "trap - XFSZ; ulimit -f {blocks} && exec \"$0\" serve \"$1\" \"$2\""
        ))
        .arg(app())
        .arg(db)
        .arg(pf)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn sh")
}

// A database write that exceeds the process file-size limit while serving is
// a 500 with nothing stored, not process death (SIGXFSZ is left at its default
// by the launcher), and the server keeps serving afterwards.
#[test]
fn records_db_write_limit_is_500() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    if !Path::new("/bin/sh").exists() {
        eprintln!("skipping: no /bin/sh");
        return;
    }
    let s = Scratch::new("dblimit");
    let db = s.dir.join("app.db");
    // The schema and the client's session exist before the limit: creating a
    // session is itself a write. Refreshing it later is best effort.
    let first = start(&db, &s.dir);
    let client = session(&first);
    drop(first);
    let pf = s.dir.join("port2");
    // One shell block (512 or 1024 bytes) admits the few-byte port file but no
    // write at a database page offset or of a full journal page.
    let mut srv = await_port(spawn_limited(&db, &pf, 1), &pf);
    *srv.session.borrow_mut() = Some(client);
    let r = post_form(&srv, "title=too+big&note=x");
    assert_eq!(r.status, 500, "{}", r.body);
    assert!(r.body.contains("storage error"), "{}", r.body);
    assert!(r.header("Location").is_none());
    assert!(
        srv.child.try_wait().expect("poll server").is_none(),
        "server must survive the failed write"
    );
    let r = get(&srv, "/records");
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(list_items(&r), 0, "{}", r.body);
}

// A pre-existing `records` table with any other definition is refused at
// startup. In particular `id INT PRIMARY KEY` does not alias SQLite's rowid:
// inserts would store `id = NULL`, so the `/records/<rowid>` URL returned for a
// successful POST would never resolve.
#[test]
fn records_refuses_incompatible_table() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("badschema");
    let ddls = [
        "CREATE TABLE records (id INT PRIMARY KEY, title TEXT NOT NULL, note TEXT NOT NULL)",
        "CREATE TABLE records (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, note TEXT NOT NULL)",
        "CREATE TABLE records (x)",
    ];
    for (i, ddl) in ddls.iter().enumerate() {
        let db = s.dir.join(format!("bad{i}.db"));
        sql(&db, ddl);
        let pf = s.dir.join(format!("port{i}"));
        let child = Command::new(app())
            .arg("serve")
            .arg(&db)
            .arg(&pf)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("spawn records");
        assert_eq!(wait_exit(child), Some(1), "{ddl}: must be refused");
        assert!(!pf.exists(), "{ddl}: no port file on a refused schema");
    }
}

// If the table is replaced by a non-rowid-aliasing one while the server runs
// (after the startup check), a POST is a 500 with nothing committed rather than
// a 303 to a URL that cannot resolve.
#[test]
fn records_insert_requires_retrievable_row() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("swapped");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    session(&srv); // sign in before the table is swapped
    sql(
        &db,
        "DROP TABLE records; CREATE TABLE records (id INT PRIMARY KEY, title TEXT NOT NULL, note TEXT NOT NULL)",
    );
    let r = post_form(&srv, "title=lost&note=x");
    assert_eq!(r.status, 500, "{}", r.body);
    assert!(r.body.contains("storage error"), "{}", r.body);
    assert!(r.header("Location").is_none());
    drop(srv);
    // Nothing was committed: this CHECK fails (and `sql` panics) unless the
    // table is still empty.
    sql(
        &db,
        "CREATE TABLE chk (n CHECK (n = 0)); INSERT INTO chk SELECT count(*) FROM records;",
    );
}

// A POST whose INSERT completes without inserting a row is a 500, never a 303
// to an older record. A BEFORE INSERT trigger with RAISE(IGNORE) leaves the
// table definition exactly the app's (so startup accepts it) but makes SQLite
// skip the row with zero changes while `last_insert_rowid()` still names the
// previous insert on this connection.
#[test]
fn records_ignored_insert_is_not_acknowledged() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("ignored");
    let db = s.dir.join("app.db");
    drop(start(&db, &s.dir)); // creates the app's schema
    sql(
        &db,
        "CREATE TRIGGER skip_second BEFORE INSERT ON records \
         WHEN NEW.title = 'Second' BEGIN SELECT RAISE(IGNORE); END",
    );
    let srv = start(&db, &s.dir);
    let r = post_form(&srv, "title=First&note=one");
    assert_eq!(r.status, 303, "{}", r.body);
    assert_eq!(r.header("Location"), Some("/records/1"));
    let r = post_form(&srv, "title=Second&note=two");
    assert_eq!(r.status, 500, "{}", r.body);
    assert!(r.body.contains("storage error"), "{}", r.body);
    assert!(r.header("Location").is_none());
    let r = post_form(&srv, "title=Second");
    assert_eq!(r.status, 500, "empty-note path: {}", r.body);
    assert!(r.header("Location").is_none());
    let r = get(&srv, "/records");
    assert_eq!(list_items(&r), 1, "{}", r.body);
    assert!(!r.body.contains("Second"), "{}", r.body);
    // Genuine inserts still succeed afterwards.
    let r = post_form(&srv, "title=Third");
    assert_eq!(r.status, 303, "{}", r.body);
    let loc = r.header("Location").expect("Location").to_string();
    let r = get(&srv, &loc);
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.contains("<h2>Third</h2>"), "{}", r.body);
}

// A failed INSERT rolls back its trigger's side effect and leaves the server
// able to accept another record.
#[test]
fn records_recovers_after_insert_statement_error() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("insert-abort");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    let seed = post_form(&srv, "title=Original&note=unchanged");
    assert_eq!(seed.status, 303, "{}", seed.body);
    assert_eq!(seed.header("Location"), Some("/records/1"));
    sql(
        &db,
        "CREATE TRIGGER abort_insert BEFORE INSERT ON records \
         WHEN NEW.title = 'Rejected' BEGIN \
         UPDATE records SET title = 'Modified', note = 'changed' WHERE id = 1; \
         SELECT RAISE(ABORT, 'rejected'); END",
    );
    let r = post_form(&srv, "title=Rejected&note=failed");
    assert_eq!(r.status, 500, "{}", r.body);
    assert_eq!(r.header("Content-Type"), Some("text/html; charset=utf-8"));
    assert_eq!(r.body, "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Error</title></head><body>\n<h1>Error</h1>\n<p>storage error</p>\n<p><a href=\"/records\">All records</a></p>\n</body></html>\n");
    assert!(r.header("Location").is_none());
    let original = "{\"id\":1,\"title\":\"Original\",\"note\":\"unchanged\"}";
    let r = get(&srv, "/records/1.json");
    assert_eq!(r.status, 200);
    assert_eq!(r.body, original);
    let r = get(&srv, "/records.json");
    assert_eq!(r.status, 200);
    assert_eq!(r.body, "[{\"id\":1,\"title\":\"Original\"}]");

    sql(&db, "DROP TRIGGER abort_insert");
    let r = post_form(&srv, "title=Recovered&note=success");
    assert_eq!(r.status, 303, "{}", r.body);
    let location = r.header("Location").expect("Location");
    let r = get(&srv, &format!("{location}.json"));
    assert_eq!(r.status, 200);
    assert!(r
        .body
        .contains("\"title\":\"Recovered\",\"note\":\"success\""));
    let r = get(&srv, "/records/1.json");
    assert_eq!(r.status, 200);
    assert_eq!(r.body, original);
}

// A row rewritten by a trigger so that it no longer holds the submitted values
// is not acknowledged either: the read-back matches title and note, and the
// transaction is rolled back.
#[test]
fn records_rewritten_insert_is_not_acknowledged() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("rewritten");
    let db = s.dir.join("app.db");
    drop(start(&db, &s.dir));
    sql(
        &db,
        "CREATE TRIGGER rewrite AFTER INSERT ON records WHEN NEW.title = 'Changed' \
         BEGIN UPDATE records SET note = 'other' WHERE id = NEW.id; END",
    );
    let srv = start(&db, &s.dir);
    let r = post_form(&srv, "title=Changed&note=mine");
    assert_eq!(r.status, 500, "{}", r.body);
    assert!(r.header("Location").is_none());
    let r = post_form(&srv, "title=Changed&note=");
    assert_eq!(r.status, 500, "{}", r.body);
    assert!(r.header("Location").is_none());
    let r = get(&srv, "/records");
    assert_eq!(list_items(&r), 0, "rolled back: {}", r.body);
}

// A database not backed by a named file (SQLite's in-memory `:memory:`, or the
// private temporary database an empty filename opens) would lose every
// acknowledged record at exit, so startup refuses it with no port published.
#[test]
fn records_refuses_non_file_database() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("memdb");
    let spawn = |dbarg: &str, pf: &Path| {
        Command::new(app())
            .current_dir(&s.dir)
            .arg("serve")
            .arg(dbarg)
            .arg(pf)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("spawn records")
    };
    for (i, dbarg) in [":memory:", ""].iter().enumerate() {
        let pf = s.dir.join(format!("port{i}"));
        assert_eq!(
            wait_exit(spawn(dbarg, &pf)),
            Some(1),
            "{dbarg:?}: must be refused"
        );
        assert!(!pf.exists(), "{dbarg:?}: no port file");
    }
    // A plain relative filename is still a file-backed database.
    let pf = s.dir.join("port-rel");
    let mut srv = await_port(spawn("rel.db", &pf), &pf);
    srv.db = Some(s.dir.join("rel.db"));
    let r = post_form(&srv, "title=kept");
    assert_eq!(r.status, 303, "{}", r.body);
    drop(srv);
    assert!(s.dir.join("rel.db").exists());
}

// Length validation keeps the original error ordering and byte-count contract for
// both creation and updates, including malformed UTF-8 at the byte limits.
#[test]
fn records_form_length_contract() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("length_contract");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    assert_eq!(post_form(&srv, "title=original&note=keep").status, 303);
    let original = get(&srv, "/records/1").body;
    let cases = [
        ("note=x".to_string(), 422, "title is required"),
        ("title=".to_string(), 422, "title is required"),
        (
            "title=%zz".to_string(),
            400,
            "malformed form: bad percent-escape",
        ),
        ("title=%FF".to_string(), 422, "fields must be valid UTF-8"),
        (
            format!("title={}%FF", "a".repeat(100)),
            422,
            "title must be at most 100 bytes",
        ),
        (
            format!("title=x&note={}%FF", "b".repeat(1000)),
            422,
            "note must be at most 1000 bytes",
        ),
        (
            format!("title={}", "é".repeat(51)),
            422,
            "title must be at most 100 bytes",
        ),
        (
            format!("title=x&note={}", "é".repeat(501)),
            422,
            "note must be at most 1000 bytes",
        ),
    ];
    for target in ["/records", "/records/1"] {
        for (body, status, message) in &cases {
            let r = post_to(&srv, target, body);
            assert_eq!(r.status, *status, "{target}: {body:?}");
            assert_eq!(r.body, format!("<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Error</title></head><body>\n<h1>Error</h1>\n<p>{message}</p>\n<p><a href=\"/records\">All records</a></p>\n</body></html>\n"));
            assert_eq!(get(&srv, "/records/1").body, original);
            assert_eq!(list_items(&get(&srv, "/records")), 1);
        }
        let oversized = send_raw(&srv, format!("POST {target} HTTP/1.1\r\nHost: x\r\nContent-Length: 5000\r\nConnection: close\r\n\r\n").as_bytes());
        assert_eq!(oversized.status, 413);
        assert_eq!(get(&srv, "/records/1").body, original);
    }
    let boundary = format!("title={}&note={}", "é".repeat(50), "é".repeat(500));
    for target in ["/records", "/records/1"] {
        let r = post_to(&srv, target, &boundary);
        assert_eq!(r.status, 303, "{}", r.body);
        let detail = get(&srv, r.header("Location").unwrap());
        assert!(detail
            .body
            .contains(&format!("<h2>{}</h2>", "é".repeat(50))));
        assert!(detail
            .body
            .contains(&format!("<pre>{}</pre>", "é".repeat(500))));
    }
    sql(&db, "CREATE TEMP TABLE assertion (ok INTEGER CHECK(ok = 1)); \
        INSERT INTO assertion SELECT count(*) = 2 FROM records; \
        INSERT INTO assertion SELECT count(*) = 2 FROM records WHERE length(CAST(title AS BLOB)) = 100 AND length(CAST(note AS BLOB)) = 1000 AND hex(title) = replace(hex(zeroblob(50)), '00', 'C3A9') AND hex(note) = replace(hex(zeroblob(500)), '00', 'C3A9');");
}

#[test]
fn records_update_submission() {
    if !toolchain_ok() {
        return;
    }
    let s = Scratch::new("update");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    assert_eq!(post_form(&srv, "title=original&note=keep").status, 303);
    assert_eq!(post_form(&srv, "title=other&note=untouched").status, 303);
    let r = post_to(
        &srv,
        "/records/1",
        "title=%27%3B+DROP+TABLE+records%3B--&note=%3Cscript%3E",
    );
    assert_eq!(r.status, 303, "{}", r.body);
    assert_eq!(r.header("Location"), Some("/records/1"));
    assert_eq!(
        post_to(
            &srv,
            "/records/1",
            "title=%27%3B+DROP+TABLE+records%3B--&note=%3Cscript%3E"
        )
        .status,
        303
    );
    let before = get(&srv, "/records/1").body;
    assert!(before.contains("&#39;; DROP TABLE records;--"), "{before}");
    assert!(before.contains("&lt;script&gt;"), "{before}");
    for (body, status) in [
        ("title=x&title=y", 400),
        ("title=%zz", 400),
        ("title=x&unknown=y", 400),
        ("title=", 422),
        ("title=%FF", 422),
        ("title=x&note=%00", 422),
        (&format!("title={}", "a".repeat(101)), 422),
        (&format!("title=x&note={}", "b".repeat(1001)), 422),
    ] {
        assert_eq!(post_to(&srv, "/records/1", body).status, status, "{body}");
        assert_eq!(get(&srv, "/records/1").body, before);
    }
    for target in [
        "/records/3",
        "/records/01",
        "/records/0",
        "/records/9223372036854775808",
    ] {
        assert_eq!(post_to(&srv, target, "title=x").status, 404, "{target}");
    }
    assert_eq!(post_to(&srv, "/records/3", "title=").status, 422);
    let oversized = send_raw(
        &srv,
        b"POST /records/1 HTTP/1.1\r\nHost: x\r\nContent-Length: 5000\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(oversized.status, 413);
    assert_eq!(get(&srv, "/records/1").body, before);
    assert!(get(&srv, "/records/2")
        .body
        .contains("<pre>untouched</pre>"));
    sql(
        &db,
        "CREATE TRIGGER skip_update BEFORE UPDATE ON records BEGIN SELECT RAISE(IGNORE); END",
    );
    assert_eq!(post_to(&srv, "/records/1", "title=ignored").status, 500);
    assert_eq!(get(&srv, "/records/1").body, before);
    sql(&db, "DROP TRIGGER skip_update; CREATE TRIGGER rewrite_update AFTER UPDATE ON records BEGIN UPDATE records SET note = 'rewritten' WHERE id = NEW.id; END");
    assert_eq!(
        post_to(&srv, "/records/1", "title=changed&note=mine").status,
        500
    );
    assert_eq!(get(&srv, "/records/1").body, before);
    sql(&db, "DROP TRIGGER rewrite_update; CREATE TRIGGER change_other AFTER UPDATE ON records WHEN NEW.id = 1 BEGIN UPDATE records SET note = 'changed' WHERE id = 2; END");
    assert_eq!(
        post_to(&srv, "/records/1", "title=valid&note=mine").status,
        500
    );
    assert_eq!(get(&srv, "/records/1").body, before);
    assert!(get(&srv, "/records/2")
        .body
        .contains("<pre>untouched</pre>"));
}

#[test]
fn records_aborted_update_rolls_back_and_recovers() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("update-abort");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    assert_eq!(post_form(&srv, "title=First&note=original").status, 303);
    assert_eq!(post_form(&srv, "title=Second&note=untouched").status, 303);
    sql(
        &db,
        "CREATE TRIGGER abort_update BEFORE UPDATE ON records \
         WHEN OLD.id = 1 BEGIN \
         UPDATE records SET title = 'Modified', note = 'changed' WHERE id = 2; \
         SELECT RAISE(ABORT, 'rejected'); END",
    );
    let r = post_to(&srv, "/records/1", "title=Rejected&note=failed");
    assert_eq!(r.status, 500, "{}", r.body);
    assert_eq!(r.header("Content-Type"), Some("text/html; charset=utf-8"));
    assert_eq!(r.body, "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Error</title></head><body>\n<h1>Error</h1>\n<p>storage error</p>\n<p><a href=\"/records\">All records</a></p>\n</body></html>\n");
    assert!(r.header("Location").is_none());
    let first = "{\"id\":1,\"title\":\"First\",\"note\":\"original\"}";
    let second = "{\"id\":2,\"title\":\"Second\",\"note\":\"untouched\"}";
    for (target, expected) in [("/records/1.json", first), ("/records/2.json", second)] {
        let r = get(&srv, target);
        assert_eq!(r.status, 200);
        assert_eq!(r.body, expected);
    }

    sql(&db, "DROP TRIGGER abort_update");
    let r = post_to(&srv, "/records/1", "title=Recovered&note=success");
    assert_eq!(r.status, 303, "{}", r.body);
    assert_eq!(r.header("Location"), Some("/records/1"));
    for (target, expected) in [
        (
            "/records/1.json",
            "{\"id\":1,\"title\":\"Recovered\",\"note\":\"success\"}",
        ),
        ("/records/2.json", second),
    ] {
        let r = get(&srv, target);
        assert_eq!(r.status, 200);
        assert_eq!(r.body, expected);
    }
}

// RAISE(FAIL) keeps the trigger's earlier update pending in the transaction, so
// the original values come back only if the app rolls the transaction back.
#[test]
fn records_failed_delete_rolls_back_and_recovers() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("delete-fail");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    assert_eq!(post_form(&srv, "title=First&note=original").status, 303);
    assert_eq!(post_form(&srv, "title=Second&note=untouched").status, 303);
    sql(
        &db,
        "CREATE TRIGGER fail_delete BEFORE DELETE ON records \
         WHEN OLD.id = 1 BEGIN \
         UPDATE records SET title = 'Modified', note = 'changed' WHERE id = 2; \
         SELECT RAISE(FAIL, 'rejected'); END",
    );
    let r = post_to(&srv, "/records/1/delete", "");
    assert_eq!(r.status, 500, "{}", r.body);
    assert_eq!(r.header("Content-Type"), Some("text/html; charset=utf-8"));
    assert_eq!(r.body, "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Error</title></head><body>\n<h1>Error</h1>\n<p>storage error</p>\n<p><a href=\"/records\">All records</a></p>\n</body></html>\n");
    assert!(r.header("Location").is_none());
    let first = "{\"id\":1,\"title\":\"First\",\"note\":\"original\"}";
    let second = "{\"id\":2,\"title\":\"Second\",\"note\":\"untouched\"}";
    for (target, expected) in [("/records/1.json", first), ("/records/2.json", second)] {
        let r = get(&srv, target);
        assert_eq!(r.status, 200, "{target}: {}", r.body);
        assert_eq!(r.body, expected);
    }

    sql(&db, "DROP TRIGGER fail_delete");
    let r = post_to(&srv, "/records/1/delete", "");
    assert_eq!(r.status, 303, "{}", r.body);
    assert_eq!(r.header("Location"), Some("/records"));
    let r = get(&srv, "/records/1.json");
    assert_eq!(r.status, 404, "{}", r.body);
    assert_eq!(r.body, "{\"error\":\"no such record\"}");
    let r = get(&srv, "/records/2.json");
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body, second);
}

#[test]
fn records_delete_submission() {
    if !toolchain_ok() {
        return;
    }
    let s = Scratch::new("delete");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    assert_eq!(post_form(&srv, "title=first").status, 303);
    assert_eq!(post_form(&srv, "title=second").status, 303);
    for target in [
        "/records/3/delete",
        "/records/01/delete",
        "/records/0/delete",
        "/records/1x/delete",
        "/records/9223372036854775808/delete",
    ] {
        assert_eq!(post_to(&srv, target, "").status, 404, "{target}");
    }
    assert_eq!(get(&srv, "/records/1/delete").status, 200);
    assert_eq!(get(&srv, "/records/1").status, 200);
    sql(
        &db,
        "CREATE TRIGGER skip_delete BEFORE DELETE ON records BEGIN SELECT RAISE(IGNORE); END",
    );
    let r = post_to(&srv, "/records/1/delete", "");
    assert_eq!(r.status, 500, "{}", r.body);
    assert!(r.body.contains("storage error"));
    assert_eq!(get(&srv, "/records/1").status, 200);
    sql(&db, "DROP TRIGGER skip_delete; CREATE TRIGGER other_delete AFTER DELETE ON records WHEN OLD.id = 1 BEGIN DELETE FROM records WHERE id = 2; END");
    assert_eq!(post_to(&srv, "/records/1/delete", "").status, 500);
    assert_eq!(get(&srv, "/records/1").status, 200);
    assert_eq!(get(&srv, "/records/2").status, 200);
    sql(&db, "DROP TRIGGER other_delete");
    let r = post_to(&srv, "/records/1/delete", "");
    assert_eq!(r.status, 303, "{}", r.body);
    assert_eq!(r.header("Location"), Some("/records"));
    assert_eq!(get(&srv, "/records/1").status, 404);
    assert_eq!(get(&srv, "/records/2").status, 200);
    sql(&db, "DROP TABLE records");
    let r = post_to(&srv, "/records/2/delete", "");
    assert_eq!(r.status, 500, "{}", r.body);
    assert!(r.body.contains("storage error"));
    assert!(r.header("Location").is_none());
}

#[test]
fn records_delete_confirmation() {
    if !toolchain_ok() {
        return;
    }
    let s = Scratch::new("delete_confirmation");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    assert_eq!(post_form(&srv, "title=other&note=keep").status, 303);
    assert_eq!(
        post_form(&srv, "title=%3Cscript%3E%26%22%27&note=%3Cb%3E%26").status,
        303
    );
    let detail = get(&srv, "/records/2");
    assert!(detail
        .body
        .contains("<a href=\"/records/2/delete\">Delete</a>"));
    let page = get(&srv, "/records/2/delete");
    assert_eq!(page.status, 200);
    assert_eq!(
        page.header("Content-Type"),
        Some("text/html; charset=utf-8")
    );
    assert!(page.body.contains("<p>id 2</p>"));
    assert!(page
        .body
        .contains("<h2>&lt;script&gt;&amp;&quot;&#39;</h2>"));
    assert!(page.body.contains("<pre>&lt;b&gt;&amp;</pre>"));
    assert!(page
        .body
        .contains("<form method=\"post\" action=\"/records/2/delete\">"));
    assert!(page
        .body
        .contains("<button type=\"submit\">Delete</button>"));
    assert!(page.body.contains("<a href=\"/records/2\">Cancel</a>"));
    assert_eq!(get(&srv, "/records/2").body, detail.body);
    for target in [
        "/records/3/delete",
        "/records/01/delete",
        "/records/0/delete",
        "/records/1x/delete",
        "/records/9223372036854775808/delete",
        "/records/2/delete?x=1",
    ] {
        assert_eq!(get(&srv, target).status, 404, "{target}");
    }
    let r = post_to(&srv, "/records/2/delete", "");
    assert_eq!(r.status, 303);
    assert_eq!(r.header("Location"), Some("/records"));
    assert_eq!(get(&srv, "/records/2/delete").status, 404);
    assert_eq!(get(&srv, "/records/2").status, 404);
    assert!(get(&srv, "/records/1").body.contains("<pre>keep</pre>"));
    sql(&db, "DROP TABLE records");
    let r = get(&srv, "/records/1/delete");
    assert_eq!(r.status, 500);
    assert!(r.body.contains("storage error"));
}

#[test]
fn records_text_element_responses_keep_exact_bytes() {
    if !toolchain_ok() {
        return;
    }
    let s = Scratch::new("text-element");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    assert_eq!(
        post_form(&srv, "title=%3Cscript%3E%26%22%27&note=%3Cb%3E%26").status,
        303
    );
    let detail = get(&srv, "/records/1");
    assert_eq!(detail.status, 200);
    assert_eq!(detail.body, "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Record</title></head><body>\n<h1>Record</h1>\n<p>id 1</p>\n<h2>&lt;script&gt;&amp;&quot;&#39;</h2>\n<pre>&lt;b&gt;&amp;</pre>\n<p><a href=\"/records/1/edit\">Edit</a></p>\n<p><a href=\"/records/1/delete\">Delete</a></p>\n<p><a href=\"/records\">All records</a></p>\n</body></html>\n");
    for (reply, status, message) in [
        (get(&srv, "/records?before=0"), 400, "invalid before cursor"),
        (post_form(&srv, "title="), 422, "title is required"),
        (get(&srv, "/records/2"), 404, "no such record"),
    ] {
        assert_eq!(reply.status, status);
        assert_eq!(
            reply.header("Content-Type"),
            Some("text/html; charset=utf-8")
        );
        assert_eq!(reply.body, format!("<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Error</title></head><body>\n<h1>Error</h1>\n<p>{message}</p>\n<p><a href=\"/records\">All records</a></p>\n</body></html>\n"));
    }
    sql(&db, "DROP TABLE records");
    let error = get(&srv, "/records/1");
    assert_eq!(error.status, 500);
    assert_eq!(error.body, "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Error</title></head><body>\n<h1>Error</h1>\n<p>storage error</p>\n<p><a href=\"/records\">All records</a></p>\n</body></html>\n");
}

#[test]
fn records_exact_note_filter() {
    if !toolchain_ok() {
        return;
    }
    let s = Scratch::new("note-filter");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    for body in [
        "title=empty",
        "title=first&note=%27+OR+1%3D1--%3Cscript%3E",
        "title=second&note=other",
        "title=third&note=%27+OR+1%3D1--%3Cscript%3E",
    ] {
        assert_eq!(post_form(&srv, body).status, 303);
    }
    for base in ["/records", "/records.json"] {
        let all = get(&srv, base);
        assert_eq!(all.status, 200);
        let target = format!("{base}?note=%27+OR+1%3D1--%3Cscript%3E");
        let r = get(&srv, &target);
        assert_eq!(r.status, 200);
        assert!(
            r.body.contains("first") && r.body.contains("third"),
            "{}",
            r.body
        );
        assert!(
            !r.body.contains("second") && !r.body.contains("empty"),
            "{}",
            r.body
        );
        let empty = get(&srv, &format!("{base}?note="));
        assert_eq!(empty.status, 200);
        assert!(empty.body.contains("empty") && !empty.body.contains("second"));
        for query in ["note=other&title=second", "title=second&note=other"] {
            let both = get(&srv, &format!("{base}?{query}"));
            assert_eq!(both.status, 200);
            assert!(both.body.contains("second") && !both.body.contains("first"));
        }
        for (query, status) in [
            ("note=%FF", 422),
            ("note=%00", 422),
            ("note=x&note=y", 400),
            ("note=x&unknown=y", 400),
        ] {
            assert_eq!(
                get(&srv, &format!("{base}?{query}")).status,
                status,
                "{query}"
            );
        }
        assert_eq!(
            get(&srv, &format!("{base}?note={}", "a".repeat(1001))).status,
            422
        );
        assert_eq!(get(&srv, &format!("{base}?note=%zz")).status, 400);
        assert_eq!(get(&srv, base).body, all.body);
    }
    let r = get(&srv, "/records?before=4&note=%27+OR+1%3D1--%3Cscript%3E");
    assert_eq!(r.status, 200);
    assert!(r.body.contains("first") && !r.body.contains("third"));
}

#[test]
fn records_note_cursor_pages() {
    if !toolchain_ok() {
        return;
    }
    let s = Scratch::new("note-cursor");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    sql_rows(&db, "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<610) INSERT INTO records(id,title,note) SELECT x, CASE WHEN x % 5 = 0 THEN 'other' ELSE 'match' END, CASE WHEN x % 3 = 0 THEN 'other' ELSE char(39) || ' OR 1=1--<script>' END FROM n; DELETE FROM records WHERE id=302;");
    let filter = "note=%27+OR+1%3D1--%3Cscript%3E";
    let mut target = format!("/records?{filter}");
    let mut seen = Vec::new();
    loop {
        let r = get(&srv, &target);
        assert_eq!(r.status, 200, "{target}: {}", r.body);
        let ids: Vec<i64> = r
            .body
            .split("<li><a href=\"/records/")
            .skip(1)
            .map(|part| part.split('"').next().unwrap().parse().unwrap())
            .collect();
        assert!(ids.len() <= 200);
        let links: Vec<_> = r.body.split("<a href=\"/records?before=").skip(1).collect();
        assert!(links.len() <= 1);
        if let Some(link) = links.first() {
            let href = link.split("\">Older records</a>").next().unwrap();
            let cursor = href.split('&').next().unwrap();
            assert_eq!(cursor.parse::<i64>().unwrap(), *ids.last().unwrap());
            target = format!("/records?before={}", href.replace("&amp;", "&"));
        }
        seen.extend(ids);
        if links.is_empty() {
            break;
        }
    }
    let expected: Vec<i64> = (1..=610)
        .rev()
        .filter(|id| id % 3 != 0 && *id != 302)
        .collect();
    assert_eq!(seen, expected);
    for query in [
        "note=%27+OR+1%3D1--%3Cscript%3E&before=8&title=match",
        "title=match&before=8&note=%27+OR+1%3D1--%3Cscript%3E",
    ] {
        let r = get(&srv, &format!("/records?{query}"));
        assert_eq!(r.status, 200);
        assert_eq!(list_items(&r), 4);
    }
    sql_rows(
        &db,
        "INSERT INTO records(id,title,note) VALUES (611,'empty',''), (612,'empty','');",
    );
    let empty = get(&srv, "/records?note=&before=612");
    assert_eq!(empty.status, 200);
    assert_eq!(list_items(&empty), 1);
    for (query, status) in [
        ("note=x&before=0", 400),
        ("before=01&note=x", 400),
        ("before=9223372036854775808&note=x", 400),
        ("note=%FF&before=2", 422),
        ("before=2&note=%00", 422),
        ("before=2&note=%zz", 400),
        ("note=x&before=2&before=1", 400),
        ("before=2&note=x&note=y", 400),
        ("note=x&before=2&unknown=y", 400),
    ] {
        assert_eq!(
            get(&srv, &format!("/records?{query}")).status,
            status,
            "{query}"
        );
    }
}

#[test]
fn records_filtered_older_links_round_trip() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    eprintln!("native Records HTTP pagination test running with C compiler and SQLite");
    let s = Scratch::new("filtered-links");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    let title = "Az09-._~\"&%+ é";
    let note = "Az09-._~'\"&%+ \t\n\ré";
    let encoded_title = "Az09-._~%22%26%25%2B%20%C3%A9";
    let encoded_note = "Az09-._~%27%22%26%25%2B%20%09%0A%0D%C3%A9";
    fn sql_text(s: &str) -> String {
        format!(
            "CAST(X'{}' AS TEXT)",
            s.as_bytes()
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<String>()
        )
    }
    fn decode(s: &str) -> Vec<u8> {
        let mut result = Vec::new();
        let mut it = s.bytes();
        while let Some(b) = it.next() {
            if b == b'%' {
                let hex = [it.next().unwrap(), it.next().unwrap()];
                result.push(u8::from_str_radix(std::str::from_utf8(&hex).unwrap(), 16).unwrap());
            } else {
                assert!(b.is_ascii_alphanumeric() || b"-._~".contains(&b));
                result.push(b);
            }
        }
        result
    }
    assert_eq!(decode(encoded_title), title.as_bytes());
    assert_eq!(decode(encoded_note), note.as_bytes());
    sql_rows(&db, &format!("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1000) INSERT INTO records(id,title,note) SELECT x, CASE WHEN x%5=0 THEN 'other' ELSE {} END, CASE WHEN x%3=0 THEN 'other' WHEN x%2=0 THEN '' ELSE {} END FROM n;", sql_text(title), sql_text(note)));
    for (query, suffix, predicate) in [
        (
            format!("title={encoded_title}"),
            format!("&amp;title={encoded_title}"),
            0,
        ),
        (
            format!("note={encoded_note}"),
            format!("&amp;note={encoded_note}"),
            1,
        ),
        (
            format!("title={encoded_title}&note={encoded_note}"),
            format!("&amp;title={encoded_title}&amp;note={encoded_note}"),
            2,
        ),
        ("note=".to_string(), "&amp;note=".to_string(), 3),
        (
            format!("title={encoded_title}&note="),
            format!("&amp;title={encoded_title}&amp;note="),
            4,
        ),
    ] {
        let mut target = format!("/records?{query}");
        let mut seen = Vec::new();
        loop {
            let r = get(&srv, &target);
            assert_eq!(r.status, 200, "{target}: {}", r.body);
            let ids: Vec<i64> = r
                .body
                .split("<li><a href=\"/records/")
                .skip(1)
                .map(|p| p.split('"').next().unwrap().parse().unwrap())
                .collect();
            let links: Vec<_> = r.body.split("<a href=\"/records?before=").skip(1).collect();
            assert!(links.len() <= 1);
            if let Some(link) = links.first() {
                let href = link.split("\">Older records</a>\n").next().unwrap();
                assert_eq!(href, format!("{}{suffix}", ids.last().unwrap()));
                target = format!("/records?before={}", href.replace("&amp;", "&"));
            }
            seen.extend(ids);
            if links.is_empty() {
                break;
            }
        }
        let expected: Vec<i64> = (1..=1000)
            .rev()
            .filter(|id| match predicate {
                0 => id % 5 != 0,
                1 => id % 3 != 0 && id % 2 != 0,
                2 => id % 5 != 0 && id % 3 != 0 && id % 2 != 0,
                3 => id % 3 != 0 && id % 2 == 0,
                _ => id % 5 != 0 && id % 3 != 0 && id % 2 == 0,
            })
            .collect();
        assert!(expected.len() > 200);
        assert_eq!(seen, expected);
    }
    let first = get(&srv, "/records");
    assert!(first
        .body
        .contains("<a href=\"/records?before=801\">Older records</a>\n"));
    for target in [
        "/records?before=201",
        "/records?before=1",
        "/records?title=missing",
    ] {
        let page = get(&srv, target);
        assert_eq!(page.status, 200);
        assert!(!page.body.contains(">Older records</a>"));
    }
    let max_title = "!".repeat(100);
    let max_note = "!".repeat(1000);
    sql_rows(&db, &format!("WITH RECURSIVE n(x) AS (VALUES(1001) UNION ALL SELECT x+1 FROM n WHERE x<1201) INSERT INTO records(id,title,note) SELECT x, {}, {} FROM n", sql_text(&max_title), sql_text(&max_note)));
    let max_query = format!("title={}&note={}", "%21".repeat(100), "%21".repeat(1000));
    let page = get(&srv, &format!("/records?{max_query}"));
    assert_eq!(page.status, 200);
    let href = page
        .body
        .split("<a href=\"")
        .find(|s| s.starts_with("/records?before="))
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    assert_eq!(
        href,
        format!(
            "/records?before=1002&amp;title={}&amp;note={}",
            "%21".repeat(100),
            "%21".repeat(1000)
        )
    );
    let last = get(&srv, &href.replace("&amp;", "&"));
    assert_eq!(last.status, 200);
    assert_eq!(list_items(&last), 1);
    assert!(!last.body.contains(">Older records</a>"));
    sql(&db, "DROP TABLE records");
    let failed = get(&srv, "/records?note=");
    assert_eq!(failed.status, 500);
    assert!(!failed.body.contains(">Older records</a>"));
}

#[test]
fn records_dynamic_routes_preserve_fallback_responses() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("dynamic-compat");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    sql_rows(
        &db,
        "INSERT INTO records(id,title,note) VALUES(5,'Five','Note')",
    );
    assert!(get(&srv, "/records").body.contains("Five"));
    assert_eq!(
        get(&srv, "/records.json").body,
        "[{\"id\":5,\"title\":\"Five\"}]"
    );
    for target in ["/records/5", "/records/5/edit", "/records/5/delete"] {
        let r = get(&srv, target);
        assert_eq!(r.status, 200, "{target}");
        assert!(r.body.contains("Five"), "{target}");
    }
    let not_found = get(&srv, "/missing");
    for target in [
        "/records/0",
        "/records/007",
        "/records/12a",
        "/records/9223372036854775808",
        "/records/1%2F2",
        "/records/5?x=1",
        "/records/5.json/edit",
        "/records/5.json/delete",
        "/records/0.json",
    ] {
        let r = get(&srv, target);
        assert_eq!(r.status, 404, "{target}");
        assert_eq!(r.body, not_found.body, "{target}");
    }
    let long = format!("/records/{}", "1".repeat(257));
    let oversized = get(&srv, &long);
    assert_eq!(oversized.status, 404);
    assert_eq!(oversized.body, not_found.body);
    let missing = get(&srv, "/records/6");
    assert_eq!(missing.status, 404);
    assert!(missing.body.contains("no such record"));
    let json = get(&srv, "/records/5.json");
    assert_eq!(json.status, 200);
    assert_eq!(json.body, "{\"id\":5,\"title\":\"Five\",\"note\":\"Note\"}");
    assert_eq!(
        get(&srv, "/records/6.json").body,
        "{\"error\":\"no such record\"}"
    );
    let r = post_to(&srv, "/records/5.json/delete", "");
    assert_eq!((r.status, r.body), (404, not_found.body.clone()));
    // A record's JSON path is GET-only: POST there is 405, not 404.
    let r = post_to(&srv, "/records/5.json", "");
    assert_eq!(r.status, 405);
    assert_eq!(r.header("Allow"), Some("GET"));
    for (target, allow) in [
        ("/records/5", "GET, POST"),
        ("/records.json", "GET"),
        ("/records/5.json", "GET"),
        ("/records/5/edit", "GET"),
        ("/records/5/delete", "GET, POST"),
    ] {
        let r = send_raw(
            &srv,
            format!("PUT {target} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").as_bytes(),
        );
        assert_eq!(r.status, 405);
        assert_eq!(r.header("Allow"), Some(allow));
        assert!(r.body.contains("method not allowed"));
    }
    for (body, expected) in [("title=%", 400), ("title=", 422), ("title=Valid", 404)] {
        assert_eq!(post_to(&srv, "/records/6", body).status, expected);
    }
    let update = post_to(&srv, "/records/5", "title=Updated&note=New");
    assert_eq!(update.status, 303);
    assert_eq!(update.header("Location"), Some("/records/5"));
    assert!(get(&srv, "/records/5").body.contains("Updated"));
    assert_eq!(post_to(&srv, "/records/6/delete", "").status, 404);
    let delete = post_to(&srv, "/records/5/delete", "");
    assert_eq!(delete.status, 303);
    assert_eq!(delete.header("Location"), Some("/records"));
    assert_eq!(get(&srv, "/records/5").status, 404);
}

#[test]
fn records_dynamic_registration_failure_prevents_port_publication() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("dynamic-registration");
    let source = std::fs::read_to_string(pkg("records/app/src/main.cave")).unwrap();
    let needle = "let edit = \"/records/{id}/edit\"";
    assert_eq!(source.matches(needle).count(), 1);
    let source = source.replace(needle, "let edit = \"/records/{id}\"");
    let input = s.dir.join("main.cave");
    let exe = s.dir.join("records");
    std::fs::write(&input, source).unwrap();
    // The app may be split into sibling modules: copy every other source file
    // too (found by the session-refactor evaluation, 2026-12-09).
    for entry in std::fs::read_dir(pkg("records/app/src")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "cave")
            && path.file_name() != Some("main.cave".as_ref())
        {
            std::fs::copy(&path, s.dir.join(path.file_name().unwrap())).unwrap();
        }
    }
    let build = Command::new(cave_bin())
        .arg("build")
        .arg("--dep")
        .arg(format!("granite={}", pkg("granite/src").display()))
        .arg("--dep")
        .arg(format!("quartz={}", pkg("quartz/src").display()))
        .arg(input)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let port = s.dir.join("port");
    let result = Command::new(exe)
        .arg("serve")
        .arg(s.dir.join("app.db"))
        .arg(&port)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert!(!port.exists());
}

/// Assert an SQL condition on the database: SQLite raises an integer-overflow
/// error from `abs(i64::MIN)` when the condition is false.
fn sql_check(db: &Path, condition: &str) {
    let out = Command::new(sql_tool())
        .arg(db)
        .arg(format!(
            "SELECT CASE WHEN ({condition}) THEN 1 ELSE abs(-9223372036854775807 - 1) END"
        ))
        .output()
        .expect("run sql helper");
    assert!(out.status.success(), "condition failed: {condition}");
}

fn raw_post(srv: &Server, target: &str, headers: &str, body: &str) -> Reply {
    send_raw(
        srv,
        format!(
            "POST {target} HTTP/1.1\r\nHost: x\r\n{headers}Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    )
}

fn raw_get(srv: &Server, target: &str, headers: &str) -> Reply {
    send_raw(
        srv,
        format!("GET {target} HTTP/1.1\r\nHost: x\r\n{headers}Connection: close\r\n\r\n")
            .as_bytes(),
    )
}

/// ADR 0101: anonymous server-side sessions and the CSRF gate.
/// - Form pages set exactly one `__Host-sid` cookie with the fixed attributes.
///   JSON and record pages set none.
/// - Only `sha256(id)` is stored.
/// - Every state-changing POST without a live session, with a missing,
///   wrong, other-session or repeated token, or with a foreign or `null`
///   Origin is refused with no change.
/// - Malformed, client-chosen and expired (idle or absolute) cookies are
///   never accepted.
/// - At the live-session cap (exactly 10,000) a new anonymous session evicts
///   the least recently seen anonymous one; only an all-signed-in table gives
///   503 (ADR 0103).
/// - A form page that fails (404) keeps no session and sets no cookie.
#[test]
fn records_sessions_and_csrf() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("sessions-csrf");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    let port = srv.port;

    // A cookie-less sign-in page creates an anonymous session; JSON and
    // record pages do not (they need a signed-in user, ADR 0104).
    let first = raw_get(&srv, "/login", "");
    assert_eq!(first.status, 200);
    let set = first.header("Set-Cookie").expect("Set-Cookie").to_string();
    let (pair, attrs) = set.split_once("; ").unwrap();
    assert_eq!(attrs, "Path=/; Secure; HttpOnly; SameSite=Lax");
    let id = pair.strip_prefix("__Host-sid=").unwrap().to_string();
    assert_eq!(id.len(), 64);
    let token = page_csrf(&first.body).expect("csrf field");
    assert_ne!(id, token);
    assert!(raw_get(&srv, "/records.json", "")
        .header("Set-Cookie")
        .is_none());
    let cookie = format!("Cookie: __Host-sid={id}\r\n");
    // With the cookie, the same session (same token, no new cookie).
    let again = raw_get(&srv, "/login", &cookie);
    assert!(again.header("Set-Cookie").is_none());
    assert_eq!(page_csrf(&again.body).as_deref(), Some(token.as_str()));

    // Only the digest is stored.
    sql_check(&db, "(SELECT count(*) FROM sessions) = 1");
    // A record page without a signed-in user is sent to sign in, and keeps
    // no session and sets no cookie.
    for target in ["/records/999/edit", "/records/999/delete"] {
        let r = raw_get(&srv, target, "");
        assert_eq!(r.status, 303, "{target}");
        assert_eq!(r.header("Location"), Some("/login"), "{target}");
        assert!(r.header("Set-Cookie").is_none(), "{target}");
    }
    sql_check(&db, "(SELECT count(*) FROM sessions) = 1");
    // A hit refreshes `seen`, extending the idle timeout.
    sql(&db, "UPDATE sessions SET seen = seen - 1000");
    assert_eq!(raw_get(&srv, "/login", &cookie).status, 200);
    sql_check(
        &db,
        "(SELECT count(*) FROM sessions WHERE seen >= CAST(strftime('%s','now') AS INTEGER) - 5) = 1",
    );
    sql_check(
        &db,
        &format!("(SELECT count(*) FROM sessions WHERE id_hash = '{id}' OR csrf = '{id}') = 0"),
    );
    if let Ok(out) = Command::new("sha256sum")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut c| {
            c.stdin.take().unwrap().write_all(id.as_bytes())?;
            c.wait_with_output()
        })
    {
        let digest = String::from_utf8(out.stdout).unwrap();
        let digest = digest.split_whitespace().next().unwrap();
        sql_check(
            &db,
            &format!("(SELECT count(*) FROM sessions WHERE id_hash = '{digest}' AND csrf = '{token}') = 1"),
        );
    }

    // A second, independent session.
    let other = raw_get(&srv, "/login", "");
    let other_id = set_cookie_id(&other).unwrap();
    let other_token = page_csrf(&other.body).unwrap();
    assert_ne!(other_id, id);
    assert_ne!(other_token, token);

    // Sign the first session in as the test client's user: the id and token
    // rotate, and the record forms below use the signed-in session.
    let (code, err) = adduser(&db, CLIENT_USER, format!("{CLIENT_PASSWORD}\n").as_bytes());
    assert_eq!(code, Some(0), "{err}");
    let signed = login(&srv, &cookie, &token, CLIENT_USER, CLIENT_PASSWORD);
    assert_eq!(signed.status, 303, "{}", signed.body);
    let id = set_cookie_id(&signed).unwrap();
    let cookie = format!("Cookie: __Host-sid={id}\r\n");
    let token = page_csrf(&raw_get(&srv, "/login", &cookie).body).unwrap();
    let ok_body = format!("title=Kept&csrf={token}");
    let origin_ok = format!("Origin: http://127.0.0.1:{port}\r\n");
    let origin_localhost = format!("Origin: http://localhost:{port}\r\n");
    // Without a signed-in session the answer is 401 (ADR 0104); with one but
    // a bad token or Origin, 403. Either way nothing is written.
    let unsigned: Vec<(String, String)> = vec![
        (String::new(), ok_body.clone()),               // no session cookie
        (String::new(), "title=Bad&csrf=".to_string()), // no session, empty token
        (
            format!("Cookie: __Host-sid={}\r\n", id.to_uppercase()),
            ok_body.clone(),
        ), // malformed id
        (
            format!("Cookie: __Host-sid={}\r\n", "a".repeat(64)),
            ok_body.clone(),
        ), // client-chosen id
        (
            format!("Cookie: __Host-sid={id}; __Host-sid={id}\r\n"),
            ok_body.clone(),
        ), // repeated cookie
        (
            format!("Cookie: __Host-sid={other_id}\r\n"),
            format!("title=Bad&csrf={other_token}"),
        ), // anonymous session
    ];
    let rejected: Vec<(String, String)> = vec![
        (cookie.clone(), "title=Bad".to_string()), // no token
        (cookie.clone(), format!("title=Bad&csrf={}", "0".repeat(64))), // wrong token
        (cookie.clone(), format!("title=Bad&csrf={other_token}")), // another session's token
        (cookie.clone(), format!("title=Bad&csrf={}", &token[..63])), // truncated
        (
            cookie.clone(),
            format!("title=Bad&csrf={}", token.to_uppercase()),
        ), // case-changed
        (cookie.clone(), "title=Bad&csrf=".to_string()), // empty
        (
            format!("{cookie}Origin: http://evil.example\r\n"),
            ok_body.clone(),
        ),
        (format!("{cookie}Origin: null\r\n"), ok_body.clone()),
        (
            format!("{cookie}Origin: http://127.0.0.1:{}\r\n", port as u32 + 1),
            ok_body.clone(),
        ),
        (format!("{cookie}{origin_ok}{origin_ok}"), ok_body.clone()), // repeated Origin
    ];
    for (headers, body) in &unsigned {
        let r = raw_post(&srv, "/records", headers, body);
        assert_eq!(r.status, 401, "{headers:?} {body:?}: {}", r.body);
    }
    for (headers, body) in &rejected {
        let r = raw_post(&srv, "/records", headers, body);
        assert_eq!(r.status, 403, "{headers:?} {body:?}: {}", r.body);
    }
    sql_check(&db, "(SELECT count(*) FROM records) = 0");
    // A repeated csrf field is a malformed form.
    let r = raw_post(
        &srv,
        "/records",
        &cookie,
        &format!("title=Bad&csrf={token}&csrf={token}"),
    );
    assert_eq!(r.status, 400);
    // Accepted: absent Origin, and either own origin.
    for headers in [
        cookie.clone(),
        format!("{cookie}{origin_ok}"),
        format!("{cookie}{origin_localhost}"),
    ] {
        assert_eq!(
            raw_post(&srv, "/records", &headers, &ok_body).status,
            303,
            "{headers:?}"
        );
    }
    sql_check(&db, "(SELECT count(*) FROM records) = 3");

    // Update and delete are gated the same way.
    let all: Vec<(&(String, String), u16)> = unsigned
        .iter()
        .map(|c| (c, 401))
        .chain(rejected.iter().map(|c| (c, 403)))
        .collect();
    for ((headers, body), status) in all {
        let update = body
            .replace("title=Kept", "title=Changed")
            .replace("title=Bad", "title=Changed");
        assert_eq!(
            raw_post(&srv, "/records/1", headers, &update).status,
            status,
            "{headers:?}"
        );
        let del = body
            .replace("title=Kept&", "")
            .replace("title=Bad&", "")
            .replace("title=Bad", "");
        assert_eq!(
            raw_post(&srv, "/records/1/delete", headers, &del).status,
            status,
            "{headers:?} {del:?}"
        );
    }
    sql_check(
        &db,
        "(SELECT count(*) FROM records WHERE title = 'Kept') = 3",
    );
    assert_eq!(
        raw_post(
            &srv,
            "/records/1",
            &cookie,
            &format!("title=Changed&csrf={token}")
        )
        .status,
        303
    );
    assert_eq!(
        raw_post(&srv, "/records/1/delete", &cookie, &format!("csrf={token}")).status,
        303
    );
    sql_check(&db, "(SELECT count(*) FROM records) = 2");

    // Idle expiry: a session unseen for over 30 minutes is refused and removed.
    sql(
        &db,
        &format!("UPDATE sessions SET seen = seen - 1801 WHERE csrf = '{token}'"),
    );
    // Refused even while deleting the expired row fails.
    sql(
        &db,
        "CREATE TRIGGER keep_sessions BEFORE DELETE ON sessions BEGIN SELECT RAISE(ABORT, 'kept'); END",
    );
    assert_eq!(raw_post(&srv, "/records", &cookie, &ok_body).status, 401);
    sql_check(
        &db,
        &format!("(SELECT count(*) FROM sessions WHERE csrf = '{token}') = 1"),
    );
    sql(&db, "DROP TRIGGER keep_sessions");
    assert_eq!(raw_post(&srv, "/records", &cookie, &ok_body).status, 401);
    sql_check(
        &db,
        &format!("(SELECT count(*) FROM sessions WHERE csrf = '{token}') = 0"),
    );
    let renewed = raw_get(&srv, "/login", &cookie);
    let new_id = set_cookie_id(&renewed).expect("a fresh session replaces the expired one");
    assert_ne!(new_id, id);
    // Absolute expiry: over 12 hours old is refused even when recently seen.
    // The anonymous session's CSRF-gated form is sign-out.
    let other_cookie = format!("Cookie: __Host-sid={other_id}\r\n");
    sql(
        &db,
        &format!("UPDATE sessions SET created = created - 43201 WHERE csrf = '{other_token}'"),
    );
    assert_eq!(
        raw_post(
            &srv,
            "/logout",
            &other_cookie,
            &format!("csrf={other_token}")
        )
        .status,
        403
    );
    sql_check(
        &db,
        &format!("(SELECT count(*) FROM sessions WHERE csrf = '{other_token}') = 0"),
    );
    sql_check(&db, "(SELECT count(*) FROM records) = 2");

    // The live-session cap (ADR 0103): at exactly 10,000 live rows a new
    // anonymous session evicts the least recently seen anonymous one, so a
    // crawler cannot lock visitors out. Only when every live session is signed
    // in is creation refused with 503. Expired rows are swept first.
    let new_cookie = format!("Cookie: __Host-sid={new_id}\r\n");
    sql_check(&db, "(SELECT count(*) FROM sessions) = 1");
    sql(
        &db,
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 9999) \
         INSERT INTO sessions (id_hash, csrf, created, seen) \
         SELECT printf('%064x', i), printf('%064x', i), CAST(strftime('%s','now') AS INTEGER), \
         CAST(strftime('%s','now') AS INTEGER) - 1000 + min(i % 50, 1) * 100 FROM n",
    );
    sql_check(&db, "(SELECT count(*) FROM sessions) = 10000");
    let evicting = raw_get(&srv, "/login", "");
    assert_eq!(evicting.status, 200, "{}", evicting.body);
    assert!(set_cookie_id(&evicting).is_some());
    sql_check(&db, "(SELECT count(*) FROM sessions) = 10000");
    // The evicted row was one of the 199 least recently seen (i % 50 == 0,
    // all with the same oldest `seen`); the client's recent session survives.
    sql_check(
        &db,
        "(SELECT count(*) FROM sessions WHERE seen = (SELECT min(seen) FROM sessions)) = 198",
    );
    let kept = raw_get(&srv, "/login", &new_cookie);
    assert_eq!(kept.status, 200);
    assert!(kept.header("Set-Cookie").is_none());
    // Every live session signed in: no room, 503 and no cookie.
    sql(&db, "UPDATE sessions SET user_id = 1");
    let full = raw_get(&srv, "/login", "");
    assert_eq!(full.status, 503, "{}", full.body);
    assert!(full.header("Set-Cookie").is_none());
    sql_check(&db, "(SELECT count(*) FROM sessions) = 10000");
    sql(
        &db,
        "UPDATE sessions SET seen = seen - 1801 WHERE id_hash LIKE '0000%'",
    );
    let swept = raw_get(&srv, "/login", "");
    assert_eq!(swept.status, 200);
    assert!(set_cookie_id(&swept).is_some());
    sql_check(&db, "(SELECT count(*) FROM sessions) < 10");
}

/// Run `records adduser <db> <user>` with `stdin`; returns (exit code, stderr).
fn adduser(db: &Path, user: &str, stdin: &[u8]) -> (Option<i32>, String) {
    let mut child = Command::new(app())
        .arg("adduser")
        .arg(db)
        .arg(user)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn records adduser");
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.stdout.is_empty(), "adduser prints nothing on stdout");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The CPU time a process has used, in clock ticks: utime + stime from
/// `/proc/<pid>/stat` (fields 14 and 15, counted after the parenthesized
/// command name, which may contain spaces).
fn cpu_ticks(pid: u32) -> u64 {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).expect("read /proc stat");
    let rest = &stat[stat.rfind(')').expect("stat command name") + 2..];
    let fields: Vec<&str> = rest.split_whitespace().collect();
    // `rest` starts at field 3 (state), so fields 14 and 15 are at 11 and 12.
    fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap()
}

/// A fresh anonymous session: (cookie header line, CSRF token).
fn fresh_session(srv: &Server) -> (String, String) {
    let r = raw_get(srv, "/login", "");
    assert_eq!(r.status, 200, "{}", r.body);
    let id = set_cookie_id(&r).expect("session cookie");
    let token = page_csrf(&r.body).expect("csrf field");
    (format!("Cookie: __Host-sid={id}\r\n"), token)
}

fn login(srv: &Server, cookie: &str, token: &str, user: &str, pw: &str) -> Reply {
    let enc = |v: &str| v.bytes().map(|b| format!("%{b:02X}")).collect::<String>();
    raw_post(
        srv,
        "/login",
        cookie,
        &format!("username={}&password={}&csrf={token}", enc(user), enc(pw)),
    )
}

/// ADR 0103: users, login, logout, rotation, attempt limits and audit events.
#[test]
fn records_login_logout_throttling_and_audit() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("login");
    let db = s.dir.join("app.db");

    // adduser: the password comes from stdin's first line; nothing echoes it.
    assert_eq!(adduser(&db, "alice", b"correct horse\n").0, Some(0));
    assert_eq!(
        adduser(&db, "bob", b"tr\xc3\xa8s s\xc3\xbbr\r\n").0,
        Some(0)
    );
    let (code, err) = adduser(&db, "alice", b"other\n");
    assert_eq!(code, Some(1), "duplicate: {err}");
    for (user, input) in [
        ("Alice", &b"pw\n"[..]),
        ("", b"pw\n"),
        (&"a".repeat(65), b"pw\n"),
        ("al ice", b"pw\n"),
        ("carol", b"\n"),
        ("carol", b""),
        ("carol", &[b'x'; 1025]),
    ] {
        let (code, err) = adduser(&db, user, input);
        assert_eq!(code, Some(2), "{user:?}: {err}");
    }
    assert_eq!(adduser(&db, "dave", &[b'x'; 1024]).0, Some(0));
    sql_check(&db, "(SELECT count(*) FROM users) = 3");
    sql_check(
        &db,
        "(SELECT count(*) FROM users WHERE pw_hash LIKE '$argon2id$v=19$m=19456,t=2,p=1$%' AND length(pw_hash) = 97) = 3",
    );
    sql_check(
        &db,
        "(SELECT count(*) FROM users WHERE pw_hash LIKE '%horse%') = 0",
    );

    let srv = start(&db, &s.dir);
    let (cookie, token) = fresh_session(&srv);
    let page = raw_get(&srv, "/login", &cookie);
    assert!(page.body.contains("name=\"password\""), "{}", page.body);
    assert!(page.header("Set-Cookie").is_none());

    // Bad credentials: identical 401 for an unknown user and a wrong password.
    let wrong = login(&srv, &cookie, &token, "alice", "correct horsE");
    let unknown = login(&srv, &cookie, &token, "zed", "correct horse");
    assert_eq!(wrong.status, 401);
    assert_eq!(unknown.status, 401);
    assert_eq!(wrong.body, unknown.body);
    assert!(wrong.header("Set-Cookie").is_none());
    // An unknown user still costs one Argon2id verify (against a dummy hash).
    // Measured as the server process's own CPU time (utime + stime from
    // /proc), which parallel load does not inflate the way it inflates wall
    // time: eight wrong passwords for a real user and eight attempts for
    // unknown names must cost comparable CPU. Without the verify, the unknown
    // names cost almost none. Failures are cleared between attempts so the
    // backoff never applies.
    let pid = srv.child.id();
    let attempts = |user: &str| {
        let before = cpu_ticks(pid);
        for _ in 0..8 {
            assert_eq!(login(&srv, &cookie, &token, user, "nope").status, 401);
            sql(
                &db,
                &format!("DELETE FROM login_failures WHERE username = '{user}'"),
            );
        }
        cpu_ticks(pid) - before
    };
    let known = attempts("bob");
    let unknown_t = attempts("yann");
    assert!(known >= 4, "eight Argon2id verifies used {known} CPU ticks");
    assert!(
        unknown_t * 2 >= known,
        "unknown {unknown_t} vs known {known} CPU ticks"
    );
    // CSRF and shape: 403 without a valid token, 400 for a malformed form,
    // 422 for an invalid username or password; none counts as an attempt.
    assert_eq!(
        login(&srv, "", &token, "alice", "correct horse").status,
        403
    );
    assert_eq!(
        login(&srv, &cookie, &"0".repeat(64), "alice", "correct horse").status,
        403
    );
    assert_eq!(
        raw_post(
            &srv,
            "/login",
            &format!("{cookie}Origin: http://evil.example\r\n"),
            &format!("username=alice&password=x&csrf={token}")
        )
        .status,
        403
    );
    assert_eq!(
        raw_post(
            &srv,
            "/login",
            &cookie,
            &format!("username=alice&csrf={token}")
        )
        .status,
        400
    );
    assert_eq!(
        raw_post(
            &srv,
            "/login",
            &cookie,
            &format!("username=alice&password=x&extra=1&csrf={token}")
        )
        .status,
        400
    );
    assert_eq!(
        raw_post(
            &srv,
            "/login",
            &cookie,
            &format!("username=alice&username=alice&password=x&csrf={token}")
        )
        .status,
        400
    );
    assert_eq!(login(&srv, &cookie, &token, "Alice", "x").status, 422);
    assert_eq!(login(&srv, &cookie, &token, "alice", "").status, 422);
    sql_check(
        &db,
        "(SELECT failures FROM login_failures WHERE username = 'alice') = 1",
    );

    // Success rotates the session: a new id, the old one is gone.
    let ok = login(&srv, &cookie, &token, "alice", "correct horse");
    assert_eq!(ok.status, 303, "{}", ok.body);
    assert_eq!(ok.header("Location"), Some("/records"));
    let new_id = set_cookie_id(&ok).expect("rotated cookie");
    assert!(!cookie.contains(&new_id));
    sql_check(
        &db,
        "(SELECT count(*) FROM login_failures WHERE username = 'alice') = 0",
    );
    let user_cookie = format!("Cookie: __Host-sid={new_id}\r\n");
    let me = raw_get(&srv, "/login", &user_cookie);
    assert!(me.body.contains("Signed in as alice"), "{}", me.body);
    let user_token = page_csrf(&me.body).unwrap();
    assert_ne!(user_token, token);
    // The old anonymous session no longer exists: it is not signed in.
    assert_eq!(
        raw_post(&srv, "/records", &cookie, &format!("title=x&csrf={token}")).status,
        401
    );
    sql_check(&db, "(SELECT count(*) FROM sessions WHERE user_id = (SELECT id FROM users WHERE username = 'alice')) = 1");
    // Non-ASCII passwords work, and so does the longest.
    let (c2, t2) = fresh_session(&srv);
    assert_eq!(login(&srv, &c2, &t2, "bob", "très sûr").status, 303);
    let (c3, t3) = fresh_session(&srv);
    assert_eq!(login(&srv, &c3, &t3, "dave", &"x".repeat(1024)).status, 303);

    // Logout: CSRF-gated; deletes the session and clears the cookie.
    assert_eq!(raw_post(&srv, "/logout", &user_cookie, "csrf=").status, 403);
    let out = raw_post(&srv, "/logout", &user_cookie, &format!("csrf={user_token}"));
    assert_eq!(out.status, 303);
    assert_eq!(out.header("Location"), Some("/login"));
    assert_eq!(
        out.header("Set-Cookie"),
        Some("__Host-sid=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0")
    );
    sql_check(&db, "(SELECT count(*) FROM sessions WHERE user_id = (SELECT id FROM users WHERE username = 'alice')) = 0");
    assert_eq!(
        raw_post(&srv, "/logout", &user_cookie, &format!("csrf={user_token}")).status,
        403
    );
    // Other verbs.
    assert_eq!(raw_get(&srv, "/logout", "").status, 405);

    // Attempt limits: after 5 failures, backoff (429 with Retry-After) even
    // for the right password, identically for an unknown username; nothing
    // is hashed while waiting. Once the wait passes, a success clears it.
    let (c4, t4) = fresh_session(&srv);
    for user in ["alice", "nobody"] {
        // Five free failures: each is answered (401), none is throttled.
        for _ in 0..5 {
            assert_eq!(login(&srv, &c4, &t4, user, "wrong").status, 401);
        }
        sql_check(
            &db,
            &format!("(SELECT failures FROM login_failures WHERE username = '{user}') = 5"),
        );
        // Ten failures mean a 32-second wait (1, 2, 4, ... after five); set
        // it directly so the check does not race the clock.
        sql(&db, &format!("UPDATE login_failures SET failures = 10, last = CAST(strftime('%s','now') AS INTEGER) WHERE username = '{user}'"));
        let throttled = login(&srv, &c4, &t4, user, "correct horse");
        assert_eq!(throttled.status, 429, "{user}");
        let wait: u64 = throttled.header("Retry-After").unwrap().parse().unwrap();
        assert!((30..=32).contains(&wait), "{wait}");
        sql_check(
            &db,
            &format!("(SELECT failures FROM login_failures WHERE username = '{user}') = 10"),
        );
    }
    sql(&db, "UPDATE login_failures SET failures = 30, last = CAST(strftime('%s','now') AS INTEGER) WHERE username = 'nobody'");
    let capped = login(&srv, &c4, &t4, "nobody", "x");
    assert_eq!(capped.status, 429);
    let wait: u64 = capped.header("Retry-After").unwrap().parse().unwrap();
    assert!(
        (899..=900).contains(&wait),
        "backoff is capped at 900 s: {wait}"
    );
    sql(
        &db,
        "UPDATE login_failures SET last = last - 40 WHERE username = 'alice'",
    );
    assert_eq!(login(&srv, &c4, &t4, "alice", "correct horse").status, 303);
    sql_check(
        &db,
        "(SELECT count(*) FROM login_failures WHERE username = 'alice') = 0",
    );

    // At most 10 sessions per user: the oldest are evicted.
    for _ in 0..11 {
        let (c, t) = fresh_session(&srv);
        assert_eq!(login(&srv, &c, &t, "bob", "très sûr").status, 303);
    }
    sql_check(&db, "(SELECT count(*) FROM sessions WHERE user_id = (SELECT id FROM users WHERE username = 'bob')) = 10");

    // Audit: events without secrets.
    sql_check(
        &db,
        "(SELECT count(*) FROM audit WHERE event = 'user_added') = 3",
    );
    sql_check(&db, "(SELECT count(*) FROM audit WHERE event = 'login_ok' AND username = 'alice' AND user_id IS NOT NULL) = 2");
    sql_check(
        &db,
        "(SELECT count(*) FROM audit WHERE event = 'login_fail' AND username = 'zed') = 1",
    );
    sql_check(
        &db,
        "(SELECT count(*) FROM audit WHERE event = 'login_throttled') >= 2",
    );
    sql_check(
        &db,
        "(SELECT count(*) FROM audit WHERE event = 'logout' AND user_id IS NOT NULL) = 1",
    );
    sql_check(
        &db,
        "(SELECT count(*) FROM audit WHERE event = 'csrf_reject') >= 4",
    );
    sql_check(&db, &format!("(SELECT count(*) FROM audit WHERE username LIKE '%horse%' OR username LIKE '%{token}%' OR event LIKE '%horse%') = 0"));
    drop(srv);

    // A user whose stored hash uses other parameters is rehashed on login.
    sql(&db, "INSERT INTO users (username, pw_hash, created) VALUES ('ref', '$argon2id$v=19$m=65536,t=2,p=1$c29tZXNhbHQ$CTFhFdXPJO1aFaMaO6Mm5c8y7cJHAph8ArZWb2GRPPc', 0)");
    let srv = start(&db, &s.dir);
    let (c5, t5) = fresh_session(&srv);
    assert_eq!(login(&srv, &c5, &t5, "ref", "password").status, 303);
    sql_check(&db, "(SELECT count(*) FROM users WHERE username = 'ref' AND pw_hash LIKE '$argon2id$v=19$m=19456,t=2,p=1$%') = 1");
    let (c6, t6) = fresh_session(&srv);
    assert_eq!(login(&srv, &c6, &t6, "ref", "password").status, 303);
}

/// ADR 0103: an ADR 0101 `sessions` table (no `user_id`) is replaced at
/// startup, ending its anonymous sessions; any other definition is refused.
#[test]
fn records_migrates_adr_0101_sessions_table() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("sessions-migrate");
    let db = s.dir.join("old.db");
    sql(
        &db,
        "CREATE TABLE sessions (id_hash TEXT PRIMARY KEY NOT NULL CHECK(length(id_hash) = 64), csrf TEXT NOT NULL CHECK(length(csrf) = 64), created INTEGER NOT NULL, seen INTEGER NOT NULL); \
         INSERT INTO sessions VALUES (printf('%064x', 1), printf('%064x', 1), 0, 0)",
    );
    let srv = start(&db, &s.dir);
    sql_check(&db, "(SELECT count(*) FROM sessions) = 0");
    sql_check(
        &db,
        "(SELECT count(*) FROM pragma_table_info('sessions') WHERE name = 'user_id') = 1",
    );
    assert_eq!(raw_get(&srv, "/login", "").status, 200);
    drop(srv);
    let bad = s.dir.join("bad.db");
    sql(&bad, "CREATE TABLE sessions (x)");
    let pf = s.dir.join("portbad");
    let child = Command::new(app())
        .arg("serve")
        .arg(&bad)
        .arg(&pf)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    assert_eq!(wait_exit(child), Some(1));
}

/// Sign `user` in on a fresh session: (cookie header line, CSRF token).
fn signed_in(srv: &Server, user: &str, pw: &str) -> (String, String) {
    let (cookie, token) = fresh_session(srv);
    let r = login(srv, &cookie, &token, user, pw);
    assert_eq!(r.status, 303, "sign in {user}: {}", r.body);
    let cookie = format!("Cookie: __Host-sid={}\r\n", set_cookie_id(&r).unwrap());
    let token = page_csrf(&raw_get(srv, "/login", &cookie).body).unwrap();
    (cookie, token)
}

fn claim(db: &Path, args: &[&str]) -> (Option<i32>, String) {
    let out = Command::new(app())
        .arg("claim")
        .arg(db)
        .args(args)
        .output()
        .expect("spawn records claim");
    assert!(out.stdout.is_empty(), "claim prints nothing on stdout");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

// ADR 0104: each record belongs to the user who created it. Another user gets
// exactly the response for a missing record on every route, and nothing
// changes; an anonymous visitor is sent to sign in.
#[test]
fn records_owners_are_isolated() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("owners");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    for user in ["alice", "bob"] {
        let (code, err) = adduser(&db, user, format!("{user} password\n").as_bytes());
        assert_eq!(code, Some(0), "{err}");
    }
    let (alice, alice_tok) = signed_in(&srv, "alice", "alice password");
    let (bob, bob_tok) = signed_in(&srv, "bob", "bob password");

    let r = raw_post(
        &srv,
        "/records",
        &alice,
        &format!("title=Secret&note=alice%27s&csrf={alice_tok}"),
    );
    assert_eq!(r.status, 303, "{}", r.body);
    let loc = r.header("Location").unwrap().to_string();
    let id: i64 = loc.strip_prefix("/records/").unwrap().parse().unwrap();
    let r = raw_post(
        &srv,
        "/records",
        &bob,
        &format!("title=Mine&note=&csrf={bob_tok}"),
    );
    assert_eq!(r.status, 303);
    let bob_id: i64 = r.header("Location").unwrap()["/records/".len()..]
        .parse()
        .unwrap();
    let missing = id + 1000;

    // Bob's view of Alice's record is byte-for-byte Bob's view of a missing one.
    for suffix in ["", ".json", "/edit", "/delete"] {
        let theirs = raw_get(&srv, &format!("/records/{id}{suffix}"), &bob);
        let none = raw_get(&srv, &format!("/records/{missing}{suffix}"), &bob);
        assert_eq!(theirs.status, 404, "{suffix}");
        assert_eq!(
            (theirs.status, &theirs.body),
            (none.status, &none.body),
            "{suffix}"
        );
        assert!(!theirs.body.contains("Secret"));
    }
    for (target, body) in [
        (
            format!("/records/{id}"),
            format!("title=Taken&note=&csrf={bob_tok}"),
        ),
        (format!("/records/{id}/delete"), format!("csrf={bob_tok}")),
    ] {
        let r = raw_post(&srv, &target, &bob, &body);
        let none = raw_post(
            &srv,
            &target.replace(&id.to_string(), &missing.to_string()),
            &bob,
            &body,
        );
        assert_eq!(r.status, 404, "{target}");
        assert_eq!(r.body, none.body, "{target}");
    }
    sql_check(
        &db,
        &format!("(SELECT count(*) FROM records WHERE id = {id} AND title = 'Secret') = 1"),
    );
    // Lists, counts and filters show only the user's own records.
    let list = raw_get(&srv, "/records", &bob);
    assert!(
        list.body.contains("<p>Total records: 1</p>"),
        "{}",
        list.body
    );
    assert!(!list.body.contains("Secret"));
    assert!(list.body.contains(&format!("/records/{bob_id}")));
    assert_eq!(
        raw_get(&srv, "/records.json", &bob).body,
        format!("[{{\"id\":{bob_id},\"title\":\"Mine\"}}]")
    );
    assert_eq!(raw_get(&srv, "/records.json?title=Secret", &bob).body, "[]");
    assert_eq!(
        raw_get(&srv, "/records.json?note=alice%27s", &bob).body,
        "[]"
    );
    assert_eq!(
        raw_get(&srv, &format!("/records.json?before={}", id + 1), &bob).body,
        "[]"
    );
    let list = raw_get(&srv, "/records", &alice);
    assert!(list.body.contains("<p>Total records: 1</p>"));
    assert!(list.body.contains("Secret"));
    assert!(raw_get(&srv, &format!("/records/{id}"), &alice)
        .body
        .contains("Secret"));
    // Alice can still change and delete her own record.
    let r = raw_post(
        &srv,
        &format!("/records/{id}"),
        &alice,
        &format!("title=Changed&note=&csrf={alice_tok}"),
    );
    assert_eq!(r.status, 303);
    // Denials of existing records are audited; missing ids are not.
    sql_check(
        &db,
        "(SELECT count(*) FROM audit WHERE event = 'authz_denied' AND user_id = (SELECT id FROM users WHERE username = 'bob')) = 6",
    );

    // Anonymous visitors are sent to sign in, or get 401; nothing is created.
    let r = raw_get(&srv, "/records", "");
    assert_eq!(r.status, 303);
    assert_eq!(r.header("Location"), Some("/login"));
    assert!(r.header("Set-Cookie").is_none());
    for target in [
        format!("/records/{id}"),
        "/records?title=Changed".to_string(),
        format!("/records?before={}", id + 1),
    ] {
        let r = raw_get(&srv, &target, "");
        assert_eq!(r.status, 303, "{target}");
        assert!(!r.body.contains("Changed"), "{target}");
    }
    for target in [
        "/records.json".to_string(),
        format!("/records/{id}.json"),
        "/records.json?title=Changed".to_string(),
    ] {
        let r = raw_get(&srv, &target, "");
        assert_eq!(r.status, 401, "{target}");
        assert_eq!(r.body, "{\"error\":\"sign in required\"}", "{target}");
    }
    let (anon, anon_tok) = fresh_session(&srv);
    for (target, body) in [
        (
            "/records".to_string(),
            format!("title=Anon&csrf={anon_tok}"),
        ),
        (
            format!("/records/{id}"),
            format!("title=Anon&csrf={anon_tok}"),
        ),
        (format!("/records/{id}/delete"), format!("csrf={anon_tok}")),
    ] {
        assert_eq!(
            raw_post(&srv, &target, &anon, &body).status,
            401,
            "{target}"
        );
    }
    sql_check(&db, "(SELECT count(*) FROM records) = 2");
    sql_check(
        &db,
        "(SELECT count(*) FROM records WHERE title = 'Anon') = 0",
    );
    // Other verbs still answer 405 without a session.
    let r = send_raw(
        &srv,
        b"DELETE /records HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(r.status, 405);
    // After signing out, Alice's old cookie no longer reaches her records.
    let r = raw_post(&srv, "/logout", &alice, &format!("csrf={alice_tok}"));
    assert_eq!(r.status, 303);
    assert_eq!(raw_get(&srv, &format!("/records/{id}"), &alice).status, 303);
    // Alice deletes her record from a new session.
    let (alice, alice_tok) = signed_in(&srv, "alice", "alice password");
    let r = raw_post(
        &srv,
        &format!("/records/{id}/delete"),
        &alice,
        &format!("csrf={alice_tok}"),
    );
    assert_eq!(r.status, 303);
    sql_check(&db, "(SELECT count(*) FROM records) = 1");
}

// ADR 0104: a pre-0104 `records` table is migrated with its rows unowned (no
// user sees them) and its id high-water mark kept; `records claim` gives them
// to a user.
#[test]
fn records_migrates_and_claims_unowned_records() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("claim");
    let db = s.dir.join("app.db");
    sql(
        &db,
        "CREATE TABLE records (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL CHECK(length(CAST(title AS BLOB)) BETWEEN 1 AND 100), note TEXT NOT NULL CHECK(length(CAST(note AS BLOB)) <= 1000)); \
         INSERT INTO records (id, title, note) VALUES (1, 'One', 'a'), (2, 'Two', 'b'), (7, 'Seven', ''); \
         DELETE FROM records WHERE id = 7;",
    );
    let srv = start(&db, &s.dir);
    sql_check(&db, "(SELECT count(*) FROM records WHERE owner_id = 0) = 2");
    sql_check(
        &db,
        "(SELECT seq FROM sqlite_sequence WHERE name = 'records') = 7",
    );
    sql_check(&db, "(SELECT count(*) FROM sqlite_sequence) = 1");
    sql_check(
        &db,
        "(SELECT count(*) FROM sqlite_master WHERE name = 'records_pre_0104') = 0",
    );
    let r = get(&srv, "/records");
    assert!(r.body.contains("<p>Total records: 0</p>"), "{}", r.body);
    assert_eq!(get(&srv, "/records/1").status, 404);
    // Bad uses of claim.
    for (args, code) in [
        (&["Tester"][..], 2),
        (&[][..], 2),
        (&["tester", "extra"][..], 2),
        (&["nobody"][..], 1),
    ] {
        assert_eq!(claim(&db, args).0, Some(code), "{args:?}");
    }
    sql_check(&db, "(SELECT count(*) FROM records WHERE owner_id = 0) = 2");
    // Another user's record is not claimed; it also shows that the deleted
    // id 7 is not reused.
    let (code, err) = adduser(&db, "alice", b"alice password\n");
    assert_eq!(code, Some(0), "{err}");
    let (alice, alice_tok) = signed_in(&srv, "alice", "alice password");
    let r = raw_post(
        &srv,
        "/records",
        &alice,
        &format!("title=Hers&csrf={alice_tok}"),
    );
    assert_eq!(r.header("Location"), Some("/records/8"));
    let (code, err) = claim(&db, &[CLIENT_USER]);
    assert_eq!(code, Some(0), "{err}");
    let r = get(&srv, "/records");
    assert!(r.body.contains("<p>Total records: 2</p>"), "{}", r.body);
    assert!(get(&srv, "/records/2").body.contains("Two"));
    assert!(!r.body.contains("Hers"));
    sql_check(
        &db,
        "(SELECT owner_id FROM records WHERE id = 8) = (SELECT id FROM users WHERE username = 'alice')",
    );
    let r = post_form(&srv, "title=Nine");
    assert_eq!(r.header("Location"), Some("/records/9"));
    sql_check(
        &db,
        "(SELECT count(*) FROM audit WHERE event = 'records_claimed' AND username = 'tester') = 1",
    );
    // Nothing left to claim is still success, and changes nothing.
    assert_eq!(claim(&db, &[CLIENT_USER]).0, Some(0));
    drop(srv);
    // Restarting does not migrate again.
    let srv = start(&db, &s.dir);
    assert!(get(&srv, "/records")
        .body
        .contains("<p>Total records: 3</p>"));
    sql_check(&db, "(SELECT count(*) FROM records) = 4");
}

// ADR 0105: package.sh stages a release that can be moved, checks itself with
// smoke.sh, and operates from its new place: serve, restart with sessions and
// records intact, back up while serving, and restore.
#[test]
fn records_package_stages_relocates_and_operates() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    for tool in ["bash", "ldd", "sha256sum"] {
        if Command::new("sh")
            .arg("-c")
            .arg(format!("command -v {tool}"))
            .output()
            .map(|o| !o.status.success())
            .unwrap_or(true)
        {
            eprintln!("skipping: no {tool}");
            return;
        }
    }
    let s = Scratch::new("package");
    let script = pkg("records/package.sh");
    let package = |args: &[&Path]| {
        Command::new("bash")
            .arg(&script)
            .args(args)
            .env("CAVE", cave_bin())
            .output()
            .expect("run package.sh")
    };
    assert_eq!(package(&[]).status.code(), Some(2));
    let built = s.dir.join("built");
    let o = package(&[&built]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stdout).starts_with("Staged Records in "));
    // An existing destination is refused and left alone.
    let o = package(&[&built]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("destination already exists"));
    for f in [
        "bin/records",
        "smoke.sh",
        "records.service",
        "DEPLOY.md",
        "README.md",
        "runtime-dependencies.txt",
        "BUILD-INFO",
        "MANIFEST.sha256",
    ] {
        assert!(built.join(f).is_file(), "{f}");
    }
    let deps = std::fs::read_to_string(built.join("runtime-dependencies.txt")).unwrap();
    assert!(
        deps.contains("libsqlite3") && deps.contains("libcrypto"),
        "{deps}"
    );
    let manifest = std::fs::read_to_string(built.join("MANIFEST.sha256")).unwrap();
    assert_eq!(manifest.lines().count(), 7, "{manifest}");
    // Two builds from the same tree and toolchain are byte-identical.
    let again = s.dir.join("again");
    assert!(package(&[&again]).status.success());
    assert_eq!(
        std::fs::read_to_string(again.join("MANIFEST.sha256")).unwrap(),
        manifest
    );

    // Move the stage; it refers to nothing in the build tree.
    std::fs::create_dir(s.dir.join("elsewhere")).unwrap();
    let moved = s.dir.join("elsewhere/records");
    std::fs::rename(&built, &moved).unwrap();
    let o = Command::new(moved.join("smoke.sh")).output().unwrap();
    assert!(
        o.status.success(),
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(String::from_utf8_lossy(&o.stdout).starts_with("OK: "));
    // A changed file fails the smoke check before anything runs.
    let mut readme = std::fs::OpenOptions::new()
        .append(true)
        .open(again.join("README.md"))
        .unwrap();
    readme.write_all(b"tampered\n").unwrap();
    let o = Command::new(again.join("smoke.sh")).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("MANIFEST.sha256 does not match"));

    // Operate the moved release.
    let exe = moved.join("bin/records");
    let data = s.dir.join("data");
    std::fs::create_dir(&data).unwrap();
    let db = data.join("records.db");
    let staged = |args: &[&std::ffi::OsStr]| {
        Command::new(&exe)
            .args(args)
            .output()
            .expect("run staged records")
    };
    let mut child = Command::new(&exe)
        .arg("adduser")
        .arg(&db)
        .arg(CLIENT_USER)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(format!("{CLIENT_PASSWORD}\n").as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success());
    let srv = start_with(&exe, &db, &data);
    assert_eq!(
        post_form(&srv, "title=Before").header("Location"),
        Some("/records/1")
    );
    // A backup while the server runs.
    let backup = data.join("backup.db");
    let o = staged(&["backup".as_ref(), db.as_os_str(), backup.as_os_str()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(
        post_form(&srv, "title=After").header("Location"),
        Some("/records/2")
    );
    let cookie = cookie_header(&srv);
    drop(srv);
    // A restart keeps records and sessions.
    let srv = start_with(&exe, &db, &data);
    let r = raw_get(&srv, "/records", &cookie);
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.contains("Before") && r.body.contains("After"));
    drop(srv);
    // Restore: the backup replaces the database while the server is stopped.
    std::fs::copy(&backup, &db).unwrap();
    let srv = start_with(&exe, &db, &data);
    let r = raw_get(&srv, "/records", &cookie);
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.contains("Before") && !r.body.contains("After"));
    drop(srv);

    // Backup refusals: an existing destination (left unchanged), a missing
    // source (not created), and a database that is not a current Records one.
    let before = std::fs::read(&backup).unwrap();
    let o = staged(&["backup".as_ref(), db.as_os_str(), backup.as_os_str()]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(std::fs::read(&backup).unwrap(), before);
    let link = data.join("link.db");
    std::os::unix::fs::symlink(data.join("target.db"), &link).unwrap();
    let o = staged(&["backup".as_ref(), db.as_os_str(), link.as_os_str()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(!data.join("target.db").exists());
    let missing = data.join("missing.db");
    let o = staged(&[
        "backup".as_ref(),
        missing.as_os_str(),
        data.join("m.db").as_os_str(),
    ]);
    assert_eq!(o.status.code(), Some(1));
    assert!(!missing.exists() && !data.join("m.db").exists());
    let other = data.join("other.db");
    sql(&other, "CREATE TABLE records (x)");
    let o = staged(&[
        "backup".as_ref(),
        other.as_os_str(),
        data.join("o.db").as_os_str(),
    ]);
    assert_eq!(o.status.code(), Some(1));
    assert!(!data.join("o.db").exists());
    assert_eq!(staged(&["backup".as_ref()]).status.code(), Some(2));
}

// ADR 0105: each startup failure names its cause on stderr (the journal under
// systemd), with exit status 1.
#[test]
fn records_startup_failures_say_why() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("startup-errors");
    let foreign = s.dir.join("foreign.db");
    sql(&foreign, "CREATE TABLE records (x)");
    let fresh = s.dir.join("new.db");
    let taken = s.dir.join("taken-port");
    std::fs::write(&taken, "").unwrap();
    let serve = |db: &std::ffi::OsStr, port: &Path| {
        let out = Command::new(app())
            .arg("serve")
            .arg(db)
            .arg(port)
            .output()
            .unwrap();
        (out.status.code(), String::from_utf8(out.stderr).unwrap())
    };
    for (db, port, message) in [
        (
            foreign.as_os_str(),
            s.dir.join("p1"),
            "records: the database's tables are not this app's, or creating or migrating them failed\n",
        ),
        (
            "".as_ref(),
            s.dir.join("p2"),
            "records: the database must be a named file (not empty or :memory:)\n",
        ),
        (
            fresh.as_os_str(),
            taken.clone(),
            "records: cannot write the port file (it must not already exist)\n",
        ),
    ] {
        assert_eq!(serve(db, &port), (Some(1), message.to_string()), "{db:?}");
    }
}

// ADR 0105 amendment: backup and the server wait (up to 2 s) for another
// connection's write lock instead of failing at once, and a path beginning
// `file:` is a literal file name, not an SQLite URI.
#[test]
fn records_backup_waits_for_locks_and_keeps_names_literal() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("backup-locks");
    let db = s.dir.join("records.db");
    let (code, err) = adduser(&db, CLIENT_USER, format!("{CLIENT_PASSWORD}\n").as_bytes());
    assert_eq!(code, Some(0), "{err}");
    let backup = |dest: &std::ffi::OsStr| {
        Command::new(app())
            .current_dir(&s.dir)
            .arg("backup")
            .arg("records.db")
            .arg(dest)
            .output()
            .unwrap()
    };

    // A writer holds the lock for 500 ms; the backup waits and succeeds.
    let holder = hold_lock(&db, 500);
    let o = backup("waited.db".as_ref());
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(wait_exit(holder), Some(0));

    // A held lock outlasting the timeout fails the backup and says so.
    let holder = hold_lock(&db, 4000);
    let o = backup("late.db".as_ref());
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("backup failed"));
    assert_eq!(wait_exit(holder), Some(0));

    // `file:copy.db` is that literal name; nothing is written to `copy.db`.
    let o = backup("file:copy.db".as_ref());
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(!s.dir.join("copy.db").exists());
    let literal = s.dir.join("file:copy.db");
    assert!(std::fs::metadata(&literal).unwrap().len() > 0);
    let (code, _) = adduser(&literal, "second", b"another password\n");
    assert_eq!(code, Some(0), "the literal file is a Records database");

    // The server waits out a short write lock instead of answering 500.
    let srv = start_with(app(), &db, &s.dir);
    let holder = hold_lock(&db, 500);
    assert_eq!(
        post_form(&srv, "title=Waited").header("Location"),
        Some("/records/1")
    );
    assert_eq!(wait_exit(holder), Some(0));
}

// ADR 0156: the records app serves at most `max_reqs()` (100) requests on one
// kept-alive connection. Its last answer now says `Connection: close` (via
// granite::set_close) before the server closes; it used to say
// `Connection: keep-alive` and then close anyway.
#[test]
fn records_last_request_on_a_connection_says_connection_close() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    use std::io::{BufRead, BufReader};
    let s = Scratch::new("keepalive-limit");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    let stream = std::net::TcpStream::connect(("127.0.0.1", srv.port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut w = stream.try_clone().unwrap();
    let mut r = BufReader::new(stream);
    for n in 1..=100 {
        w.write_all(b"GET /login HTTP/1.1\r\nHost: x\r\n\r\n")
            .unwrap();
        let mut head = String::new();
        loop {
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            if line == "\r\n" || line.is_empty() {
                break;
            }
            head.push_str(&line);
        }
        assert!(head.starts_with("HTTP/1.1 200 "), "request {n}: {head}");
        let cl: usize = head
            .lines()
            .find_map(|l| l.strip_prefix("Content-Length: "))
            .and_then(|v| v.trim().parse().ok())
            .expect("Content-Length");
        let mut body = vec![0u8; cl];
        r.read_exact(&mut body).unwrap();
        if n < 100 {
            assert!(
                head.contains("Connection: keep-alive\r\n"),
                "request {n}: {head}"
            );
        } else {
            assert!(
                head.contains("Connection: close\r\n"),
                "request {n}: {head}"
            );
            assert!(!head.contains("keep-alive"), "request {n}: {head}");
        }
    }
    let mut rest = Vec::new();
    r.read_to_end(&mut rest).unwrap();
    assert!(rest.is_empty(), "the server closed after the 100th answer");
}

// A client that pipelines past the per-connection limit (101 requests in one
// write, the server answers 100) must still receive all 100 answers and a clean
// EOF. A plain close() with the 101st request unread makes the kernel send a
// reset, which can destroy answers the client has not read yet; the records app
// closes gracefully instead (shut down writing, drain briefly, close).
#[test]
fn records_pipelined_past_the_limit_gets_every_answer_and_a_clean_eof() {
    if !toolchain_ok() {
        eprintln!("skipping: no C compiler with libsqlite3");
        return;
    }
    let s = Scratch::new("pipeline-limit");
    let db = s.dir.join("app.db");
    let srv = start(&db, &s.dir);
    for round in 0..3 {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", srv.port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let one = b"GET /login HTTP/1.1\r\nHost: x\r\n\r\n";
        let mut all = Vec::new();
        for _ in 0..101 {
            all.extend_from_slice(one);
        }
        stream.write_all(&all).unwrap();
        // Keep sending after the limit: data still arriving when the server
        // closes. The graceful close keeps reading, so the write completes; a
        // reset could otherwise surface here rather than on the read.
        let junk = vec![b'x'; 1 << 20];
        let mut w2 = stream.try_clone().unwrap();
        w2.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
        let wr = w2.write_all(&junk);
        assert!(
            wr.is_ok(),
            "round {round}: sending past the limit failed: {wr:?}"
        );
        // Let the server answer and close before the client reads anything, so
        // the answers sit unread in the client's buffer when the close happens.
        std::thread::sleep(Duration::from_millis(300));
        let mut got = Vec::new();
        let r = stream.read_to_end(&mut got);
        assert!(
            r.is_ok(),
            "round {round}: reading the answers failed: {r:?} after {} bytes ({} answers)",
            got.len(),
            String::from_utf8_lossy(&got)
                .matches("HTTP/1.1 200 ")
                .count()
        );
        let text = String::from_utf8_lossy(&got);
        let answers = text.matches("HTTP/1.1 200 ").count();
        assert_eq!(
            answers, 100,
            "round {round}: every answer up to the limit arrives"
        );
        assert_eq!(
            text.matches("Connection: close\r\n").count(),
            1,
            "round {round}"
        );
    }
}
