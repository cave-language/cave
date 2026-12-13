//! Native loopback tests for Granite's typed request/response layer and exact
//! method-and-target route selection (`packages/granite/src/granite.cave`):
//! `add_route`, `read_typed_request` (which selects the route), `request_route`,
//! `new_response`/`add_header`/`add_set_cookie`, and
//! `send_response`/`send_failure_response`.
//!
//! A dedicated test target (not `e2e.rs`) so this slice does not overlap other work
//! on the shared driver tests. One Cave fixture server is built once per test binary
//! with the shipped `cave` driver (`cave build --dep granite=...`, generated C, libc
//! sockets only); each test starts its own server process on an ephemeral loopback
//! port and talks to it with `std::net::TcpStream`. Gated on a C compiler: each test
//! skips cleanly when none is available.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

fn cave_bin() -> &'static str {
    env!("CARGO_BIN_EXE_cave")
}

fn have_cc() -> bool {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".to_string());
    Command::new(&cc)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn granite_src() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/granite/src")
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
        let dir = std::env::temp_dir().join(format!(
            "cave-granite-routing-{tag}-{}-{n}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch { dir }
    }

    fn write(&self, name: &str, contents: &str) -> PathBuf {
        let p = self.dir.join(name);
        std::fs::write(&p, contents).unwrap();
        p
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The fixture server. Routes (in table order):
///   1 `GET /`, 2 `GET /a?x=1`, 3 `GET /a`, 4 `POST /echo`, 5 `GET /dup`,
///   6 `GET /dup` (a later duplicate, never selected), 7 `GET /cookie`,
///   8 `GET /big`, 9 `GET /legacy`, 10 `GET /count`, 11 `HEAD /a`,
///   12 `CONNECT example.com:443` (a 200: rejected), 13 `CONNECT example.com:80`
///   (a 403), 14 `GET /reset` (a 205 with a body: rejected), 15 `GET /reset0`
///   (an empty 205), 16 `GET /tamper` (the fixture overwrites the request's
///   caller-visible `method` with `CONNECT` and `target` with `/a` before answering
///   a 200: neither may change the route, the framing or the disposition),
///   100+k `GET /reject/k` for k in 1..=30 (an invalid typed response, case k).
/// Every accepted request increments a process-wide dispatch counter and is
/// dispatched on the route `read_typed_request` selected; a failed read never is
/// (it has no `Request`). A failed read is first offered a `200`
/// via `send_failure_response` (which must refuse it with nothing written; otherwise
/// the body is prefixed `BUG`), then answered by `send_failure_response` (status =
/// the code, body `failed=<code>`; code 0 is refused and nothing is written). A
/// typed response that Granite rejects is reported with the LEGACY `respond`
/// (status 500, body `rejected=<code>`, close), so the client sees exactly one
/// response and can verify nothing of the rejected one was written.
const FIXTURE: &str = r#"use args::count
use args::get
use fs::create_file
use fs::write_file
use granite::listen
use granite::port_of
use granite::accept_conn
use granite::close_conn
use granite::respond
use granite::append_str
use granite::append_bytes
use granite::append_decimal
use granite::Conn
use granite::conn_plain
use granite::Route
use granite::Request
use granite::ReadResult
use granite::RouteMatch
use granite::Response
use granite::add_route
use granite::request_route
use granite::read_typed_request
use granite::new_response
use granite::add_header
use granite::add_set_cookie
use granite::send_response
use granite::send_failure_response
use granite::ReadFailure
use granite::failure_code
use granite::request_method
use granite::request_target
use granite::request_body
use granite::request_keep
use granite::Cookie
use granite::request_cookies
use granite::cookie_name
use granite::cookie_value
use granite::find_cookie

fn write_port_file(path: &str, port: i32) {
    var b: bytes = seq_new()
    append_decimal(&mut b, port as i64)
    let opened = create_file(path)
    match opened {
        Ok(f) => {
            let _w = write_file(&f, &b)
        }
        Err(e) => {}
    }
}

fn parse_int(b: &bytes) -> i32 {
    var v = 0
    var i = 0
    while i < len(b) {
        v = v * 10 + ((b[i] - 48) as i32)
        i = i + 1
    }
    return v
}

fn append_signed(out: &mut bytes, v: i32) {
    if v < 0 {
        push(*out, 45)
        append_decimal(&mut *out, (0 - v) as i64)
    } else {
        append_decimal(&mut *out, v as i64)
    }
}

fn build_table(t: &mut [Route]) {
    let get = "GET"
    let post = "POST"
    let head = "HEAD"
    let p1 = "/"
    let p2 = "/a?x=1"
    let p3 = "/a"
    let p4 = "/echo"
    let p5 = "/dup"
    let p7 = "/cookie"
    let p8 = "/big"
    let p9 = "/legacy"
    let p10 = "/count"
    add_route(&mut *t, &get, &p1, 1)
    add_route(&mut *t, &get, &p2, 2)
    add_route(&mut *t, &get, &p3, 3)
    add_route(&mut *t, &post, &p4, 4)
    add_route(&mut *t, &get, &p5, 5)
    add_route(&mut *t, &get, &p5, 6)
    add_route(&mut *t, &get, &p7, 7)
    add_route(&mut *t, &get, &p8, 8)
    add_route(&mut *t, &get, &p9, 9)
    add_route(&mut *t, &get, &p10, 10)
    add_route(&mut *t, &head, &p3, 11)
    let connect = "CONNECT"
    let p12 = "example.com:443"
    let p13 = "example.com:80"
    let p14 = "/reset"
    let p15 = "/reset0"
    add_route(&mut *t, &connect, &p12, 12)
    add_route(&mut *t, &connect, &p13, 13)
    add_route(&mut *t, &get, &p14, 14)
    add_route(&mut *t, &get, &p15, 15)
    let p16 = "/tamper"
    add_route(&mut *t, &get, &p16, 16)
    let p17 = "/cookies"
    add_route(&mut *t, &get, &p17, 17)
    let pre = "/reject/"
    var k = 1
    while k <= 30 {
        var tb: bytes = seq_new()
        append_str(&mut tb, &pre)
        append_decimal(&mut tb, k as i64)
        let ts = to_str(tb)
        add_route(&mut *t, &get, &ts, 100 + k)
        k = k + 1
    }
}

// Send a typed response; if Granite rejects it, report the code with the legacy
// writer. Returns whether the connection may continue.
fn send_or_report(c: &Conn, req: &Request, resp: &Response) -> bool {
    let r = send_response(c, 2000, req, resp)
    if r == 0 {
        return request_keep(req)
    }
    if r == 0 - 1 {
        return false
    }
    var body: bytes = seq_new()
    let s = "rejected="
    append_str(&mut body, &s)
    append_signed(&mut body, r)
    let rs = "Internal Server Error"
    let ct = "text/plain"
    let _w = respond(c, 2000, 500, &rs, &ct, &body, false)
    return false
}

fn reject_case(k: i32) -> Response {
    let ct = "text/plain"
    var b: bytes = seq_new()
    var r = new_response(200, &ct, b)
    let v = "v"
    let empty = ""
    if k == 1 {
        let n = "Bad Name"
        add_header(&mut r, &n, &v)
    }
    if k == 2 {
        let n = "X:Y"
        add_header(&mut r, &n, &v)
    }
    if k == 3 {
        add_header(&mut r, &empty, &v)
    }
    if k == 4 {
        let n = "X-A\r\nX-Injected"
        add_header(&mut r, &n, &v)
    }
    let n_ok = "X-Value"
    if k == 5 {
        let bad = "ok\r\nX-Injected: 1"
        add_header(&mut r, &n_ok, &bad)
    }
    if k == 6 {
        let bad = "a\0b"
        add_header(&mut r, &n_ok, &bad)
    }
    if k == 7 {
        let bad = "a\x7fb"
        add_header(&mut r, &n_ok, &bad)
    }
    if k == 8 {
        let bad = " lead"
        add_header(&mut r, &n_ok, &bad)
    }
    if k == 9 {
        let bad = "a\x01b"
        add_header(&mut r, &n_ok, &bad)
    }
    if k == 10 {
        let n = "content-length"
        let n5 = "5"
        add_header(&mut r, &n, &n5)
    }
    if k == 11 {
        let n = "Content-Type"
        let t = "text/html"
        add_header(&mut r, &n, &t)
    }
    if k == 12 {
        let n = "CONNECTION"
        let t = "keep-alive"
        add_header(&mut r, &n, &t)
    }
    if k == 13 {
        let n = "Transfer-Encoding"
        let t = "chunked"
        add_header(&mut r, &n, &t)
    }
    if k == 14 {
        let n = "Keep-Alive"
        let t = "timeout=5"
        add_header(&mut r, &n, &t)
    }
    if k == 15 {
        let n = "upgrade"
        let t = "websocket"
        add_header(&mut r, &n, &t)
    }
    if k == 16 {
        let n = "TRAILER"
        let t = "X"
        add_header(&mut r, &n, &t)
    }
    if k == 17 {
        let n = "a b"
        add_set_cookie(&mut r, &n, &v, &empty)
    }
    let cn = "sid"
    if k == 18 {
        let bad = "x;y"
        add_set_cookie(&mut r, &cn, &bad, &empty)
    }
    if k == 19 {
        let bad = "x y"
        add_set_cookie(&mut r, &cn, &bad, &empty)
    }
    if k == 20 {
        let bad = "Path=/\r\nX-Injected: 1"
        add_set_cookie(&mut r, &cn, &v, &bad)
    }
    if k == 21 {
        r.status = 99
    }
    if k == 22 {
        r.status = 600
    }
    if k == 23 {
        r.status = 204
    }
    if k == 24 {
        var b2: bytes = seq_new()
        let bad = "text/plain\r\nX-Injected: 1"
        return new_response(200, &bad, b2)
    }
    if k == 25 {
        var b3: bytes = seq_new()
        return new_response(200, &empty, b3)
    }
    if k == 26 {
        let one = "1"
        add_header(&mut r, &n_ok, &one)
        let n = "Content-Length"
        let n5 = "5"
        add_header(&mut r, &n, &n5)
    }
    if k == 27 {
        let bad = "caf\xc3\xa9"
        add_set_cookie(&mut r, &cn, &bad, &empty)
    }
    if k == 28 {
        let bad = "caf\xc3\xa9"
        add_header(&mut r, &n_ok, &bad)
    }
    if k == 29 {
        // name "sid" (3) + 4094 value bytes = 4097 > the 4096-byte limit.
        var big: bytes = seq_new()
        var j = 0
        while j < 4094 {
            push(big, 120)
            j = j + 1
        }
        let bs = to_str(big)
        add_set_cookie(&mut r, &cn, &bs, &empty)
    }
    if k == 30 {
        // The bound covers all three inputs summed (in i64): "sid" (3) + 2000 value
        // bytes + 2094 attribute bytes = 4097 > 4096, though each part alone fits.
        var bv: bytes = seq_new()
        var j = 0
        while j < 2000 {
            push(bv, 120)
            j = j + 1
        }
        var ba: bytes = seq_new()
        j = 0
        while j < 2094 {
            push(ba, 97)
            j = j + 1
        }
        let vs = to_str(bv)
        let as2 = to_str(ba)
        add_set_cookie(&mut r, &cn, &vs, &as2)
    }
    return r
}

fn handle(c: &Conn, req: &Request, id: i32, dispatched: i32) -> bool {
    let ct = "text/plain"
    if id > 100 {
        let bad = reject_case(id - 100)
        return send_or_report(c, req, &bad)
    }
    var body: bytes = seq_new()
    if id == 0 {
        let s = "nomatch m="
        append_str(&mut body, &s)
        let m0 = request_method(req)
        append_bytes(&mut body, &m0)
        let s2 = " t="
        append_str(&mut body, &s2)
        let t0 = request_target(req)
        append_bytes(&mut body, &t0)
        var r404 = new_response(404, &ct, body)
        return send_or_report(c, req, &r404)
    }
    if id == 7 {
        let s = "cookie ok"
        append_str(&mut body, &s)
        let cth = "text/plain; charset=utf-8"
        var rc = new_response(200, &cth, body)
        let xn = "X-Frame-Options"
        let xv = "DENY"
        add_header(&mut rc, &xn, &xv)
        let c1 = "sid"
        let v1 = "abc123"
        let a1 = "Path=/; HttpOnly"
        add_set_cookie(&mut rc, &c1, &v1, &a1)
        let c2 = "theme"
        let v2 = "\"dark\""
        let a2 = ""
        add_set_cookie(&mut rc, &c2, &v2, &a2)
        return send_or_report(c, req, &rc)
    }
    if id == 17 {
        // Echo the parsed request cookies: `n=<count>` then ` <name>=<value>` each,
        // then ` sid@<index of the first sid cookie>`.
        let cs = request_cookies(req)
        let sn = "n="
        append_str(&mut body, &sn)
        append_decimal(&mut body, len(cs) as i64)
        var ci = 0
        while ci < len(cs) {
            push(body, 32)
            let cn = cookie_name(&cs[ci])
            append_bytes(&mut body, &cn)
            push(body, 61)
            let cv = cookie_value(&cs[ci])
            append_bytes(&mut body, &cv)
            ci = ci + 1
        }
        let sk = " sid@"
        append_str(&mut body, &sk)
        let want = "sid"
        append_signed(&mut body, find_cookie(&cs, &want))
        var rk = new_response(200, &ct, body)
        return send_or_report(c, req, &rk)
    }
    if id == 8 {
        var i = 0
        while i < 3000 {
            push(body, 120)
            i = i + 1
        }
        var rb = new_response(200, &ct, body)
        return send_or_report(c, req, &rb)
    }
    if id == 10 {
        let s = "dispatched="
        append_str(&mut body, &s)
        append_decimal(&mut body, dispatched as i64)
        var rn = new_response(200, &ct, body)
        return send_or_report(c, req, &rn)
    }
    let s = "route="
    append_str(&mut body, &s)
    append_decimal(&mut body, id as i64)
    let s1 = " m="
    append_str(&mut body, &s1)
    let m1 = request_method(req)
    append_bytes(&mut body, &m1)
    let s2 = " t="
    append_str(&mut body, &s2)
    let t1 = request_target(req)
    append_bytes(&mut body, &t1)
    let s3 = " b="
    append_str(&mut body, &s3)
    let b1 = request_body(req)
    append_bytes(&mut body, &b1)
    if id == 9 {
        let rs = "OK"
        let k = request_keep(req)
        let w = respond(c, 2000, 200, &rs, &ct, &body, k)
        return w == 0 && k
    }
    if id == 12 || id == 14 {
        // A 2xx answer to CONNECT, or a 205 with content: rejected (-8), nothing sent.
        var rx = new_response(200, &ct, body)
        if id == 14 {
            rx.status = 205
        }
        return send_or_report(c, req, &rx)
    }
    if id == 13 {
        // A non-2xx answer to CONNECT is an ordinary framed response.
        var r403 = new_response(403, &ct, body)
        return send_or_report(c, req, &r403)
    }
    if id == 15 {
        // 205 with no content: Content-Length: 0.
        var e: bytes = seq_new()
        var r205 = new_response(205, &ct, e)
        return send_or_report(c, req, &r205)
    }
    var rr = new_response(200, &ct, body)
    return send_or_report(c, req, &rr)
}

fn serve_conn(c: &Conn, table: &[Route], tmo: i32, maxb: i32, dispatched: &mut i32) {
    var carry: bytes = seq_new()
    var first = true
    var open = true
    while open {
        match read_typed_request(c, tmo, tmo, first, maxb, &mut carry, table) {
            Ready(req) => {
                first = false
                *dispatched = *dispatched + 1
                var id = 0
                match request_route(&req) {
                    NoMatch => {
                        id = 0
                    }
                    Matched(r) => {
                        id = r
                    }
                }
                var rq = req
                if id == 16 {
                    // Caller-visible fields are the caller's copies: overwriting them
                    // changes neither the selected route nor Granite's framing facts.
                    let fm = "CONNECT"
                    rq.method = to_bytes(fm)
                    let ft = "/a"
                    rq.target = to_bytes(ft)
                    match request_route(&rq) {
                        NoMatch => {
                            id = 0
                        }
                        Matched(r2) => {
                            id = r2
                        }
                    }
                }
                let keep = handle(c, &rq, id, *dispatched)
                if !keep {
                    open = false
                }
            }
            Failed(f) => {
                let code = failure_code(&f)
                let ct = "text/plain"
                // A non-error status for a failed read is refused with nothing
                // written; any byte it wrote would show up in the client's bytes.
                var e: bytes = seq_new()
                var r200 = new_response(200, &ct, e)
                let w0 = send_failure_response(c, 2000, &f, &r200)
                var body: bytes = seq_new()
                if w0 != 0 - 8 && w0 != 0 - 9 {
                    let bug = "BUG"
                    append_str(&mut body, &bug)
                }
                let s = "failed="
                append_str(&mut body, &s)
                append_decimal(&mut body, code as i64)
                var status = code
                if code == 0 {
                    status = 400
                }
                var rf = new_response(status, &ct, body)
                // Code 0 (idle, peer close, truncated body) is refused (-9): nothing
                // is written.
                let _w = send_failure_response(c, 2000, &f, &rf)
                open = false
            }
        }
    }
}

fn main() -> i32 {
    if count() < 5 {
        return 2
    }
    var pfb: bytes = seq_new()
    let g2 = get(2, &mut pfb)
    var tb: bytes = seq_new()
    let g3 = get(3, &mut tb)
    var mb: bytes = seq_new()
    let g4 = get(4, &mut mb)
    if !g2 || !g3 || !g4 || !is_utf8(pfb) {
        return 2
    }
    let pf = to_str(pfb)
    let tmo = parse_int(&tb)
    let maxb = parse_int(&mb)
    var table: [Route] = seq_new()
    build_table(&mut table)
    let lfd = listen(0)
    if lfd < 0 {
        return 1
    }
    write_port_file(&pf, port_of(lfd))
    var dispatched = 0
    var running = true
    while running {
        let fd = accept_conn(lfd)
        if fd < 0 {
            running = false
        } else {
            let conn = conn_plain(fd)
            serve_conn(&conn, &table, tmo, maxb, &mut dispatched)
            let _c = close_conn(fd)
        }
    }
    let _cl = close_conn(lfd)
    return 0
}
"#;

/// Build the fixture once per test binary, into Cargo's per-target temp dir.
fn fixture() -> &'static Path {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    EXE.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("granite-routing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("main.cave");
        std::fs::write(&main, FIXTURE).unwrap();
        let exe = dir.join("routing-fixture");
        let out = Command::new(cave_bin())
            .arg("build")
            .arg("--dep")
            .arg(format!("granite={}", granite_src().display()))
            .arg(&main)
            .arg("-o")
            .arg(&exe)
            .output()
            .expect("spawn cave");
        assert!(
            out.status.success(),
            "fixture build failed:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        exe
    })
}

struct Server {
    child: std::process::Child,
    port: u16,
    _scratch: Scratch,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const MAX_BODY: usize = 64;

fn start(tag: &str, timeout_ms: u32) -> Server {
    let scratch = Scratch::new(tag);
    let portfile = scratch.dir.join("port");
    let child = Command::new(fixture())
        .arg("serve")
        .arg(&portfile)
        .arg(timeout_ms.to_string())
        .arg(MAX_BODY.to_string())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn fixture");
    // Own the child immediately so it is killed and reaped on every path.
    let mut srv = Server {
        child,
        port: 0,
        _scratch: scratch,
    };
    for _ in 0..500 {
        if let Ok(s) = std::fs::read_to_string(&portfile) {
            if let Ok(port) = s.trim().parse::<u16>() {
                srv.port = port;
                return srv;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("fixture server did not report its port");
}

/// Send `chunks` (pausing `gap_ms` between them), optionally half-close the write
/// side, then read everything the server sends until it closes.
fn exchange(srv: &Server, chunks: &[&[u8]], gap_ms: u64, half_close: bool) -> Vec<u8> {
    let mut s = std::net::TcpStream::connect(("127.0.0.1", srv.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    for (i, c) in chunks.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(gap_ms));
        }
        // The server may legitimately stop reading early (e.g. an oversized header);
        // the response assertions decide the outcome.
        let _ = s.write_all(c);
    }
    if half_close {
        let _ = s.shutdown(std::net::Shutdown::Write);
    }
    // A server that closes with unread input may reset the connection after its
    // response; keep whatever was received (a read timeout still fails the
    // assertions, since the response would be incomplete).
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    buf
}

/// The exact bytes Granite's typed writer emits for a `text/plain` response.
fn typed(status: &str, body: &[u8], keep: bool, extra: &str) -> Vec<u8> {
    let conn = if keep { "keep-alive" } else { "close" };
    let mut v = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: {conn}\r\n{extra}\r\n",
        body.len()
    )
    .into_bytes();
    v.extend_from_slice(body);
    v
}

fn ok(body: &str, keep: bool) -> Vec<u8> {
    typed("200 OK", body.as_bytes(), keep, "")
}

fn show(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn assert_wire(got: &[u8], want: &[u8]) {
    assert!(
        got == want,
        "wire bytes differ\n got: {:?}\nwant: {:?}",
        show(got),
        show(want)
    );
}

fn get_close(target: &str) -> Vec<u8> {
    format!("GET {target} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").into_bytes()
}

fn dispatch_count(srv: &Server) -> u32 {
    let got = exchange(srv, &[&get_close("/count")], 0, false);
    let text = show(&got);
    let body = text.split("\r\n\r\n").nth(1).expect("a response body");
    body.strip_prefix("dispatched=")
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("unexpected /count response {text:?}"))
}

// Exact method-and-target selection over the ordered table: the query string is
// part of the target, methods and paths are case-sensitive, a duplicate entry never
// shadows the earlier one, and a missing pair is an explicit no-match (404).
#[test]
fn routes_select_exact_method_and_target() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let srv = start("select", 1000);
    let cases: &[(&str, &str, &str)] = &[
        ("GET", "/", "route=1 m=GET t=/ b="),
        ("GET", "/a?x=1", "route=2 m=GET t=/a?x=1 b="),
        ("GET", "/a", "route=3 m=GET t=/a b="),
        ("GET", "/dup", "route=5 m=GET t=/dup b="),
    ];
    for (m, t, body) in cases {
        let req = format!("{m} {t} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
        let got = exchange(&srv, &[req.as_bytes()], 0, false);
        assert_wire(&got, &ok(body, false));
    }
    // Deterministic duplicate handling: repeated requests always pick the first entry.
    for _ in 0..3 {
        let got = exchange(&srv, &[&get_close("/dup")], 0, false);
        assert_wire(&got, &ok("route=5 m=GET t=/dup b=", false));
    }
    // Explicit no-match: query variants, other methods, case differences, other forms.
    let misses: &[(&str, &str)] = &[
        ("GET", "/a?x=2"),
        ("GET", "/a?x=1&y=2"),
        ("GET", "/a?"),
        ("GET", "/a/"),
        ("GET", "/A"),
        ("GET", "/%61"),
        ("POST", "/a"),
        ("get", "/a"),
        ("GET", "/echo"),
        ("GET", "http://x/a"),
        ("GET", "/missing"),
    ];
    for (m, t) in misses {
        let req = format!("{m} {t} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
        let got = exchange(&srv, &[req.as_bytes()], 0, false);
        let body = format!("nomatch m={m} t={t}");
        assert_wire(&got, &typed("404 Not Found", body.as_bytes(), false, ""));
    }
}

// A fixed-length body split across two writes reaches the handler exactly; a
// keep-alive connection retains pipelined requests in `carry` and serves each one
// with the parser's disposition.
#[test]
fn body_delivery_and_keep_alive_carry() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let srv = start("body", 1000);
    let got = exchange(
        &srv,
        &[
            b"POST /echo HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: 11\r\n\r\nhello",
            b" world",
        ],
        100,
        false,
    );
    assert_wire(&got, &ok("route=4 m=POST t=/echo b=hello world", false));

    // Three pipelined requests in ONE write: the first two keep the connection, the
    // third asks to close. Each later request was retained in carry.
    let three: &[u8] = b"GET /a?x=1 HTTP/1.1\r\nHost: x\r\n\r\n\
POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 3\r\n\r\nabc\
GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n";
    let got = exchange(&srv, &[three], 0, false);
    let mut want = ok("route=2 m=GET t=/a?x=1 b=", true);
    want.extend(ok("route=4 m=POST t=/echo b=abc", true));
    want.extend(ok("route=1 m=GET t=/ b=", false));
    assert_wire(&got, &want);

    // HTTP/1.0 is a close disposition even without `Connection: close`.
    let got = exchange(&srv, &[b"GET /a HTTP/1.0\r\n\r\n"], 0, false);
    assert_wire(&got, &ok("route=3 m=GET t=/a b=", false));

    // HEAD: the header block declares the body's length, no body bytes follow, and
    // the next pipelined response starts immediately after it.
    let got = exchange(
        &srv,
        &[b"HEAD /a HTTP/1.1\r\nHost: x\r\n\r\nGET / HTTP/1.1\r\nConnection: close\r\n\r\n"],
        0,
        false,
    );
    let head_body = "route=11 m=HEAD t=/a b=";
    let mut want = typed("200 OK", head_body.as_bytes(), true, "");
    want.truncate(want.len() - head_body.len());
    want.extend(ok("route=1 m=GET t=/ b=", false));
    assert_wire(&got, &want);
}

// Failed reads keep their legacy outcomes and are never routed or dispatched: the
// dispatch counter is unchanged across malformed, ambiguous, oversized, truncated,
// stalled and idle connections.
#[test]
fn failed_reads_never_dispatch() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let srv = start("fail", 400);
    let before = dispatch_count(&srv);
    let failed = |code: &str, n: &str| typed(code, format!("failed={n}").as_bytes(), false, "");
    // A malformed request line validates no method, so the answer cannot know whether
    // the client sent HEAD: `Content-Length: 0` and no body bytes.
    let bad_line: &[&[u8]] = &[
        b"GET /a#frag HTTP/1.1\r\nHost: x\r\n\r\n",
        b"GET / HTTP/2.0\r\nHost: x\r\n\r\n",
    ];
    for raw in bad_line {
        let got = exchange(&srv, &[raw], 0, false);
        assert_wire(&got, &typed("400 Bad Request", b"", false, ""));
    }
    let malformed: &[&[u8]] = &[
        b"GET / HTTP/1.1\r\nBad Header: x\r\n\r\n",
        b"GET / HTTP/1.1\r\nContent-Length : 0\r\n\r\n",
        b"POST /echo HTTP/1.1\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\nabc",
        b"POST /echo HTTP/1.1\r\nContent-Length: 3\r\nContent-Length: 3\r\n\r\nabc",
        b"POST /echo HTTP/1.1\r\nContent-Length: x\r\n\r\n",
        b"POST /echo HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\n\r\n",
    ];
    for raw in malformed {
        let got = exchange(&srv, &[raw], 0, false);
        assert_wire(&got, &failed("400 Bad Request", "400"));
    }
    // Oversized declared body: 413, nothing read.
    let big = format!(
        "POST /echo HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
        MAX_BODY + 1
    );
    let got = exchange(&srv, &[big.as_bytes()], 0, false);
    assert_wire(&got, &failed("413 Content Too Large", "413"));
    // Oversized header block: 431.
    let mut huge = b"GET / HTTP/1.1\r\nX: ".to_vec();
    huge.extend(vec![b'a'; 20000]);
    huge.extend_from_slice(b"\r\n\r\n");
    let got = exchange(&srv, &[&huge], 0, false);
    assert_wire(&got, &failed("431 Request Header Fields Too Large", "431"));
    // Truncated body (peer half-closes mid-body): no response at all.
    let got = exchange(
        &srv,
        &[b"POST /echo HTTP/1.1\r\nContent-Length: 10\r\n\r\nabc"],
        0,
        true,
    );
    assert_wire(&got, b"");
    // Stalled body and stalled header: 408 after the deadline.
    let got = exchange(
        &srv,
        &[b"POST /echo HTTP/1.1\r\nContent-Length: 10\r\n\r\nabc"],
        0,
        false,
    );
    assert_wire(&got, &failed("408 Request Timeout", "408"));
    let got = exchange(&srv, &[b"GET / HTTP/1.1\r\nHost: x\r\n"], 0, false);
    assert_wire(&got, &failed("408 Request Timeout", "408"));
    // Peer closes without sending anything: no response.
    let got = exchange(&srv, &[], 0, true);
    assert_wire(&got, b"");

    // Only the second /count request itself was dispatched.
    assert_eq!(dispatch_count(&srv), before + 1);

    // A rejected request after an accepted one on a keep-alive connection: the first
    // is served, the malformed second ends the connection with a 400.
    let got = exchange(
        &srv,
        &[b"GET /a HTTP/1.1\r\nHost: x\r\n\r\nGET /a#f HTTP/1.1\r\nHost: x\r\n\r\n"],
        0,
        false,
    );
    let mut want = ok("route=3 m=GET t=/a b=", true);
    want.extend(typed("400 Bad Request", b"", false, ""));
    assert_wire(&got, &want);
    assert_eq!(dispatch_count(&srv), before + 3);
}

// Wire output: extra headers in insertion order after Granite's own fields,
// separate `Set-Cookie` lines, a computed `Content-Length`, and the legacy writer
// unchanged.
#[test]
fn typed_response_wire_output() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let srv = start("wire", 1000);
    let got = exchange(&srv, &[&get_close("/cookie")], 0, false);
    let want = b"HTTP/1.1 200 OK\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
Content-Length: 9\r\n\
Connection: close\r\n\
X-Frame-Options: DENY\r\n\
Set-Cookie: sid=abc123; Path=/; HttpOnly\r\n\
Set-Cookie: theme=\"dark\"\r\n\
\r\n\
cookie ok";
    assert_wire(&got, want);

    let got = exchange(&srv, &[&get_close("/big")], 0, false);
    assert_wire(&got, &typed("200 OK", &[b'x'; 3000], false, ""));

    // The legacy `respond` path is byte-for-byte what it was.
    let got = exchange(&srv, &[&get_close("/legacy")], 0, false);
    assert_wire(&got, &ok("route=9 m=GET t=/legacy b=", false));
}

// The request `Cookie` reader: pairs in order, repeated Cookie fields joined, a
// case-insensitive field name, invalid pairs skipped (not poisoning the rest), a
// quoted value kept as sent, no cookies -> empty, and header limits still apply.
#[test]
fn request_cookies_are_parsed() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let srv = start("cookies", 1000);
    let req = |hdrs: &str| -> Vec<u8> {
        format!("GET /cookies HTTP/1.1\r\nHost: x\r\n{hdrs}Connection: close\r\n\r\n").into_bytes()
    };
    let body_of = |hdrs: &str| -> String {
        let got = exchange(&srv, &[&req(hdrs)], 0, false);
        let t = show(&got);
        assert!(t.starts_with("HTTP/1.1 200 OK\r\n"), "unexpected {t:?}");
        t.split("\r\n\r\n").nth(1).unwrap().to_string()
    };
    assert_eq!(body_of(""), "n=0 sid@-1");
    assert_eq!(
        body_of("Cookie: a=1; sid=abc; b=\"q\"\r\n"),
        "n=3 a=1 sid=abc b=\"q\" sid@1"
    );
    // Repeated fields and a lowercase name; first `sid` wins the lookup.
    assert_eq!(
        body_of("cookie: sid=one\r\nCOOKIE:  x=2 ; sid=two \r\n"),
        "n=3 sid=one x=2 sid=two sid@0"
    );
    // Invalid pairs (no `=`, empty name, bad name, space/comma/backslash/non-ASCII
    // in value, unbalanced quote) are skipped; valid ones around them survive.
    assert_eq!(
        body_of("Cookie: junk; =v; b d=1; c=a b; d=a,b; e=a\\b; f=\"x; g=ok; h=\r\n"),
        "n=2 g=ok h= sid@-1"
    );
    // Value may contain `=`.
    assert_eq!(body_of("Cookie: t=a=b\r\n"), "n=1 t=a=b sid@-1");
    // The scan ends cleanly at the input end, including right after a final `;`
    // (the cursor never steps past the end) and on runs of empty segments.
    assert_eq!(body_of("Cookie: a=1;\r\n"), "n=1 a=1 sid@-1");
    assert_eq!(body_of("Cookie: ;;;a=1;;;\r\n"), "n=1 a=1 sid@-1");
    assert_eq!(body_of("Cookie: ;;;\r\n"), "n=0 sid@-1");
    // At most 64 pairs are returned.
    let many: String = (0..70).map(|i| format!("k{i}=v; ")).collect();
    let b = body_of(&format!("Cookie: {many}\r\n"));
    assert!(b.starts_with("n=64 k0=v k1=v"), "{b}");
    // An oversized header block is still a 431 (limits preserved).
    let big = format!("Cookie: {}\r\n", "a=b; ".repeat(2000));
    let got = exchange(&srv, &[&req(&big)], 0, false);
    assert!(show(&got).starts_with("HTTP/1.1 431 "), "{}", show(&got));
    // A Cookie header with a control byte is malformed (400), not parsed.
    let got = exchange(&srv, &[&req("Cookie: a=1\u{1}\r\n")], 0, false);
    assert!(show(&got).starts_with("HTTP/1.1 400 "), "{}", show(&got));
}

// Invalid metadata is rejected before ANY byte of the typed response is written:
// the only bytes on the wire are the fixture's legacy 500 report of the code.
#[test]
fn invalid_response_metadata_is_rejected_before_output() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let srv = start("reject", 1000);
    // (case, expected rejection code)
    let cases: &[(u32, i32)] = &[
        (1, -4),
        (2, -4),
        (3, -4),
        (4, -4),
        (5, -5),
        (6, -5),
        (7, -5),
        (8, -5),
        (9, -5),
        (10, -6),
        (11, -6),
        (12, -6),
        (13, -6),
        (14, -6),
        (15, -6),
        (16, -6),
        (17, -7),
        (18, -7),
        (19, -7),
        (20, -7),
        (21, -2),
        (22, -2),
        (23, -2),
        (24, -3),
        (25, -3),
        (26, -6),
        (27, -7),
        (28, -5),
        (29, -7),
        (30, -7),
    ];
    for (k, code) in cases {
        let got = exchange(&srv, &[&get_close(&format!("/reject/{k}"))], 0, false);
        let body = format!("rejected={code}");
        assert_wire(
            &got,
            &typed("500 Internal Server Error", body.as_bytes(), false, ""),
        );
        let text = show(&got);
        assert!(!text.contains("X-Injected"), "case {k}: {text:?}");
    }
}

// Overwriting a request's caller-visible `method`/`target` fields after the read
// changes nothing Granite decides: the route stays the one selected from the parser's
// target (16, not `/a`'s 3), a 200 is not refused as a CONNECT tunnel, and the
// disposition is still the parser's (close for `Connection: close`, keep-alive with
// the pipelined follow-up retained otherwise).
#[test]
fn overwritten_request_fields_do_not_change_routing_or_framing() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let srv = start("tamper", 1000);
    let got = exchange(&srv, &[&get_close("/tamper")], 0, false);
    assert_wire(&got, &ok("route=16 m=CONNECT t=/a b=", false));
    let got = exchange(
        &srv,
        &[b"GET /tamper HTTP/1.1\r\nHost: x\r\n\r\nGET / HTTP/1.1\r\nConnection: close\r\n\r\n"],
        0,
        false,
    );
    let mut want = ok("route=16 m=CONNECT t=/a b=", true);
    want.extend(ok("route=1 m=GET t=/ b=", false));
    assert_wire(&got, &want);
}

// The facts Granite acts on live in the Granite-private enums `Framing` (accepted
// read) and `Verdict` (failed read): an external module cannot name either, so it
// cannot construct a value (qualified or unqualified), cannot assign a forged one
// over a request's or failure's facts, and cannot build a `Request`/`ReadFailure`
// literal. The caller-visible copies (`target` etc.) remain assignable — the control
// case — which is why Granite never reads them after the read. The public API itself
// type-checks from an external module.
#[test]
fn request_cannot_be_fabricated_outside_granite() {
    let ws = Scratch::new("seal");
    let dep = format!("granite={}", granite_src().display());
    let check = |tag: &str, src: &str| -> (bool, String) {
        let main = ws.write(&format!("{tag}.cave"), src);
        let out = Command::new(cave_bin())
            .arg("check")
            .arg("--dep")
            .arg(&dep)
            .arg(&main)
            .output()
            .expect("spawn cave");
        (out.status.success(), show(&out.stderr) + &show(&out.stdout))
    };
    let (ok, msg) = check(
        "ctl",
        "use granite::Route\nuse granite::add_route\nfn main() -> i32 {\n    var t: [Route] = seq_new()\n    let m = \"GET\"\n    let p = \"/\"\n    add_route(&mut t, &m, &p, 1)\n    return len(t) - 1\n}\n",
    );
    assert!(ok, "control must type-check: {msg}");
    // Control: the caller-visible copies are assignable (and the accessors usable).
    let (ok, msg) = check(
        "copies",
        "use granite::Request\nuse granite::ReadFailure\nuse granite::request_keep\nuse granite::failure_code\nfn f(req: Request, x: ReadFailure) -> i32 {\n    var r = req\n    let t = \"/b\"\n    r.target = to_bytes(t)\n    if request_keep(&r) {\n        return failure_code(&x)\n    }\n    return 0\n}\nfn main() -> i32 { return 0 }\n",
    );
    assert!(ok, "caller-visible copies must stay assignable: {msg}");
    // Naming a private item: E0602.
    let private = [
        (
            "framing",
            "use granite::Framing\nfn main() -> i32 { return 0 }\n",
        ),
        (
            "verdict",
            "use granite::Verdict\nfn main() -> i32 { return 0 }\n",
        ),
        (
            "outcome",
            "use granite::read_outcome\nfn main() -> i32 { return 0 }\n",
        ),
        (
            "route_for",
            "use granite::route_for\nfn main() -> i32 { return 0 }\n",
        ),
    ];
    for (tag, src) in private {
        let (ok, msg) = check(tag, src);
        assert!(!ok, "{tag}: external fabrication must be rejected");
        assert!(msg.contains("E0602"), "{tag}: expected E0602, got {msg}");
    }
    // Forging or overwriting the private facts any other way does not type-check.
    let decls = "    var m: bytes = seq_new()\n    var t: bytes = seq_new()\n    var b: bytes = seq_new()\n";
    // (tag, source, the private name the diagnostic must cite)
    let forged = [
        (
            "qualified",
            "use granite::Request\nfn f(req: Request) -> i32 {\n    var r = req\n    r.framing = granite::Framing::Exchange(true, 2, false)\n    return 0\n}\nfn main() -> i32 { return 0 }\n".to_string(),
            "Framing",
        ),
        (
            "keep",
            "use granite::Request\nfn f(req: Request) -> i32 {\n    var r = req\n    r.framing = Exchange(true, 2, false)\n    return 0\n}\nfn main() -> i32 { return 0 }\n".to_string(),
            "Exchange",
        ),
        (
            "code",
            "use granite::ReadFailure\nfn f(x: ReadFailure) -> i32 {\n    var g = x\n    g.verdict = Answer(400, 2)\n    return 0\n}\nfn main() -> i32 { return 0 }\n".to_string(),
            "Answer",
        ),
        (
            "silent",
            "use granite::ReadFailure\nfn main() -> i32 {\n    let f = ReadFailure { verdict: Silent }\n    return 0\n}\n".to_string(),
            "Silent",
        ),
        (
            "lit",
            format!("use granite::Request\nuse granite::RouteMatch\nfn main() -> i32 {{\n{decls}    let r = Request {{ method: m, target: t, body: b, route: RouteMatch::Matched(1), framing: Exchange(true, 2, false) }}\n    return 0\n}}\n"),
            "Exchange",
        ),
    ];
    for (tag, src, name) in forged {
        let (ok, msg) = check(tag, &src);
        assert!(!ok, "{tag}: forging private facts must be rejected");
        assert!(
            msg.contains(name),
            "{tag}: expected a diagnostic citing {name}, got {msg}"
        );
    }
}

// A failed read whose request line the parser validated as HEAD is answered with a
// header block only (the declared Content-Length, no body bytes), so the client's
// HEAD framing holds — including a header read that timed out (408) or overflowed
// (431) after a complete HEAD request line. A failed read with a validated non-HEAD
// line still gets its body; one with no validated line gets `Content-Length: 0` and
// no body. A non-4xx/5xx answer to a failed read is refused with nothing written
// (the fixture tries one first).
#[test]
fn failed_head_read_answer_has_no_body() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let srv = start("failhead", 1000);
    let before = dispatch_count(&srv);
    let head_only = |code: &str, n: &str| {
        let body = format!("failed={n}");
        let mut v = typed(code, body.as_bytes(), false, "");
        v.truncate(v.len() - body.len());
        v
    };
    let got = exchange(
        &srv,
        &[b"HEAD / HTTP/1.1\r\nBad Header: x\r\n\r\n"],
        0,
        false,
    );
    assert_wire(&got, &head_only("400 Bad Request", "400"));
    let got = exchange(
        &srv,
        &[b"HEAD /a HTTP/1.1\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\nabc"],
        0,
        false,
    );
    assert_wire(&got, &head_only("400 Bad Request", "400"));
    let big = format!(
        "HEAD /a HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
        MAX_BODY + 1
    );
    let got = exchange(&srv, &[big.as_bytes()], 0, false);
    assert_wire(&got, &head_only("413 Content Too Large", "413"));
    // The same failures on a GET carry the body.
    let got = exchange(
        &srv,
        &[b"GET / HTTP/1.1\r\nBad Header: x\r\n\r\n"],
        0,
        false,
    );
    assert_wire(&got, &typed("400 Bad Request", b"failed=400", false, ""));
    // A malformed request line has no validated method: no body, Content-Length 0.
    let got = exchange(&srv, &[b"HEAD /a#f HTTP/1.1\r\nHost: x\r\n\r\n"], 0, false);
    assert_wire(&got, &typed("400 Bad Request", b"", false, ""));
    // HEAD request line complete, header block stalled: 408, header block only.
    let got = exchange(&srv, &[b"HEAD / HTTP/1.1\r\nHost: x\r\n"], 0, false);
    assert_wire(&got, &head_only("408 Request Timeout", "408"));
    // HEAD request line complete, header block oversized: 431, header block only.
    let mut huge = b"HEAD / HTTP/1.1\r\nX: ".to_vec();
    huge.extend(vec![b'a'; 20000]);
    huge.extend_from_slice(b"\r\n\r\n");
    let got = exchange(&srv, &[&huge], 0, false);
    assert_wire(
        &got,
        &head_only("431 Request Header Fields Too Large", "431"),
    );
    // The request line itself never completed (method unknown): 408 with
    // Content-Length 0 and no body, whatever the first bytes were.
    for partial in [&b"HEAD / HTTP/1.1"[..], b"HEAD /", b"GET / HTTP/1.1"] {
        let got = exchange(&srv, &[partial], 0, false);
        assert_wire(&got, &typed("408 Request Timeout", b"", false, ""));
    }
    // The same stalled header after a complete GET line still carries the body.
    let got = exchange(&srv, &[b"GET / HTTP/1.1\r\nHost: x\r\n"], 0, false);
    assert_wire(
        &got,
        &typed("408 Request Timeout", b"failed=408", false, ""),
    );
    assert_eq!(dispatch_count(&srv), before + 1);
}

// Status/method combinations the typed writer cannot frame are rejected before any
// byte: a 2xx answer to CONNECT and a 205 with content. A non-2xx answer to CONNECT
// and an empty 205 are ordinary framed responses.
#[test]
fn unframeable_status_method_combinations_are_rejected() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let srv = start("framing", 1000);
    let rejected = typed("500 Internal Server Error", b"rejected=-8", false, "");
    let got = exchange(
        &srv,
        &[b"CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n"],
        0,
        false,
    );
    assert_wire(&got, &rejected);
    let got = exchange(&srv, &[&get_close("/reset")], 0, false);
    assert_wire(&got, &rejected);
    let got = exchange(
        &srv,
        &[b"CONNECT example.com:80 HTTP/1.1\r\nHost: example.com:80\r\nConnection: close\r\n\r\n"],
        0,
        false,
    );
    assert_wire(
        &got,
        &typed(
            "403 Forbidden",
            b"route=13 m=CONNECT t=example.com:80 b=",
            false,
            "",
        ),
    );
    let got = exchange(&srv, &[&get_close("/reset0")], 0, false);
    assert_wire(&got, &typed("205 Reset Content", b"", false, ""));
}

#[test]
fn dynamic_route_validation_and_limits() {
    if !have_cc() {
        return;
    }
    let scratch = Scratch::new("dynamic-validation");
    let mut body = String::from("use granite::DynamicRoute\nuse granite::add_dynamic_route\nuse granite::ok\nuse granite::route_err_pattern\nuse granite::route_err_limit\nuse granite::route_err_overlap\nfn main() -> i32 {\n var t: [DynamicRoute] = seq_new()\n let m = \"GET\"\n");
    let invalid = [
        "", "x", "//", "/a/", "/a//b", "/a?x", "/a#x", "/{", "/{}", "/{1x}", "/{a-b}", "/x{a}",
        "/a}", "/{x}/{x}",
    ];
    for (i, p) in invalid.iter().enumerate() {
        body.push_str(&format!(" let p{i} = \"{p}\"\n if add_dynamic_route(&mut t, &m, &p{i}, 1) != route_err_pattern() || len(t) != 0 {{ return 1 }}\n"));
    }
    body.push_str(" let a = \"/items/{id}\"\n let b = \"/items/42\"\n if add_dynamic_route(&mut t, &m, &a, 1) != ok() { return 2 }\n if add_dynamic_route(&mut t, &m, &b, 2) != route_err_overlap() || len(t) != 1 { return 3 }\n");
    body.push_str(" let overlap = \"/{kind}/42\"\n let distinct = \"/items/42/extra\"\n let post = \"POST\"\n if add_dynamic_route(&mut t, &m, &overlap, 3) != route_err_overlap() || len(t) != 1 { return 10 }\n if add_dynamic_route(&mut t, &m, &distinct, 4) != ok() { return 11 }\n if add_dynamic_route(&mut t, &post, &b, 5) != ok() { return 12 }\n");
    let eight = "/{a}/{b}/{c}/{d}/{e}/{f}/{g}/{h}";
    let nine = format!("{eight}/{{i}}");
    body.push_str(&format!(" var c: [DynamicRoute] = seq_new()\n let p8 = \"{eight}\"\n let p9 = \"{nine}\"\n if add_dynamic_route(&mut c, &m, &p8, 1) != ok() {{ return 4 }}\n if add_dynamic_route(&mut c, &m, &p9, 1) != route_err_limit() || len(c) != 1 {{ return 5 }}\n"));
    let fit = format!("/{}", "x".repeat(1023));
    let over = format!("/{}", "x".repeat(1024));
    body.push_str(&format!(" var d: [DynamicRoute] = seq_new()\n let fit = \"{fit}\"\n let over = \"{over}\"\n if add_dynamic_route(&mut d, &m, &fit, 1) != ok() {{ return 6 }}\n if add_dynamic_route(&mut d, &m, &over, 1) != route_err_limit() || len(d) != 1 {{ return 7 }}\n"));
    body.push_str(" var e: [DynamicRoute] = seq_new()\n");
    for i in 0..65 {
        let expected = if i < 64 { "ok()" } else { "route_err_limit()" };
        body.push_str(&format!(" let r{i} = \"/r{i}\"\n if add_dynamic_route(&mut e, &m, &r{i}, {i}) != {expected} {{ return 8 }}\n"));
    }
    body.push_str(" if len(e) != 64 { return 9 }\n return 0\n}\n");
    let main = scratch.write("main.cave", &body);
    let exe = scratch.dir.join("test");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg("--dep")
        .arg(format!("granite={}", granite_src().display()))
        .arg(&main)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(Command::new(exe).status().unwrap().success());
}

const DYNAMIC_FIXTURE: &str = r#"
use args::get
use fs::create_file
use fs::write_file
use granite::listen
use granite::port_of
use granite::accept_conn
use granite::close_conn
use granite::conn_plain
use granite::respond
use granite::append_decimal
use granite::append_bytes
use granite::DynamicRoute
use granite::Route
use granite::add_route
use granite::add_dynamic_route
use granite::ok
use granite::read_dynamic_request
use granite::request_route
use granite::request_captures
use granite::capture_name
use granite::capture_value
fn main() -> i32 {
    var path: bytes = seq_new()
    if !get(1, &mut path) || !is_utf8(path) { return 1 }
    let pf = to_str(path)
    var routes: [DynamicRoute] = seq_new()
    var exact: [Route] = seq_new()
    let method = "GET"
    let pattern = "/items/{id}"
    let new_item = "/items/new"
    let query = "/items?x=1"
    add_route(&mut exact, &method, &new_item, 1)
    add_route(&mut exact, &method, &new_item, 99)
    add_route(&mut exact, &method, &query, 3)
    let result = add_dynamic_route(&mut routes, &method, &pattern, 2)
    if result != ok() { return 2 }
    let lfd = listen(0)
    if lfd < 0 { return 3 }
    var port: bytes = seq_new()
    append_decimal(&mut port, port_of(lfd) as i64)
    match create_file(&pf) {
        Ok(f) => { let ignored = write_file(&f, &port) }
        Err(e) => { return 4 }
    }
    while true {
        let fd = accept_conn(lfd)
        if fd < 0 { return 5 }
        let conn = conn_plain(fd)
        var carry: bytes = seq_new()
        let read = read_dynamic_request(&conn, 2000, 2000, true, 64, &mut carry, &exact, &routes)
        var out: bytes = seq_new()
        match read {
            Failed(f) => { let s = "failed" out = to_bytes(s) }
            Ready(req) => {
                var r = req
                let changed = "changed"
                let changed2 = "/changed"
                r.method = to_bytes(changed)
                r.target = to_bytes(changed2)
                match request_route(&r) {
                    Matched(id) => {
                        let caps = request_captures(&r)
                        if id == 2 && len(caps) == 1 {
                            let name = capture_name(&caps[0])
                            let value = capture_value(&caps[0])
                            append_bytes(&mut out, &name)
                            let eq = "="
                            let eqb = to_bytes(eq)
                            append_bytes(&mut out, &eqb)
                            append_bytes(&mut out, &value)
                        }
                        if id == 1 && len(caps) == 0 { let s = "exact-new" out = to_bytes(s) }
                        if id == 3 && len(caps) == 0 { let s = "exact-query" out = to_bytes(s) }
                    }
                    NoMatch => { let s = "none" out = to_bytes(s) }
                }
            }
        }
        let reason = "OK"
        let ct = "text/plain"
        let ignored = respond(&conn, 2000, 200, &reason, &ct, &out, false)
        let ignored_close = close_conn(fd)
    }
    return 0
}
"#;

#[test]
fn dynamic_routes_select_raw_captures_at_read_time() {
    if !have_cc() {
        return;
    }
    let scratch = Scratch::new("dynamic-loopback");
    let main = scratch.write("main.cave", DYNAMIC_FIXTURE);
    let exe = scratch.dir.join("server");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg("--dep")
        .arg(format!("granite={}", granite_src().display()))
        .arg(&main)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let portfile = scratch.dir.join("port");
    let child = Command::new(exe).arg(&portfile).spawn().unwrap();
    let mut srv = Server {
        child,
        port: 0,
        _scratch: scratch,
    };
    for _ in 0..500 {
        if let Ok(s) = std::fs::read_to_string(&portfile) {
            if let Ok(port) = s.parse::<u16>() {
                srv.port = port;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_ne!(srv.port, 0, "fixture server did not report its port");
    let fit = "a".repeat(256);
    let over = "a".repeat(257);
    for (method, target, expected) in [
        ("GET", "/items/new", "exact-new"),
        ("GET", "/items?x=1", "exact-query"),
        ("GET", "/items/42", "id=42"),
        ("get", "/items/42", "none"),
        ("GET", "/items/a%2Fb", "id=a%2Fb"),
        ("GET", "/items/42?x=1", "none"),
        ("GET", "/items/42/extra", "none"),
        ("GET", "/items", "none"),
        ("GET", &format!("/items/{fit}"), &format!("id={fit}")),
        ("GET", &format!("/items/{over}"), "none"),
    ] {
        let req = format!("{method} {target} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
        assert_eq!(
            exchange(&srv, &[req.as_bytes()], 0, false),
            ok(expected, false)
        );
    }
    assert_eq!(
        exchange(&srv, &[b"bad request\r\n\r\n"], 0, false),
        ok("failed", false)
    );
}

const ALLOW_FIXTURE: &str = r#"
use args::get
use fs::create_file
use fs::write_file
use granite::listen
use granite::port_of
use granite::accept_conn
use granite::close_conn
use granite::conn_plain
use granite::respond
use granite::append_decimal
use granite::append_bytes
use granite::DynamicRoute
use granite::Route
use granite::add_route
use granite::add_dynamic_route
use granite::ok
use granite::read_dynamic_request
use granite::request_route
use granite::request_allowed_methods
fn main() -> i32 {
    var path: bytes = seq_new()
    if !get(1, &mut path) || !is_utf8(path) { return 1 }
    let pf = to_str(path)
    var exact: [Route] = seq_new()
    var routes: [DynamicRoute] = seq_new()
    let g = "GET"
    let p = "POST"
    let d = "DELETE"
    let u = "PUT"
    let a = "/a"
    let new_item = "/items/new"
    let query = "/q?x=1"
    let item = "/items/{id}"
    let sub = "/items/{id}/x"
    let b = "/b/c"
    let other = "/b/{name}"
    let empty = ""
    let comma = "A,B"
    let space = "X Y"
    var tab: bytes = seq_new()
    push(tab, 84)
    push(tab, 9)
    push(tab, 85)
    let tab_s = to_str(tab)
    add_route(&mut exact, &empty, &a, 9)
    add_route(&mut exact, &comma, &a, 10)
    add_route(&mut exact, &space, &a, 13)
    add_route(&mut exact, &tab_s, &a, 14)
    add_route(&mut exact, &g, &b, 11)
    add_route(&mut exact, &g, &a, 1)
    add_route(&mut exact, &p, &a, 2)
    add_route(&mut exact, &g, &a, 3)
    add_route(&mut exact, &g, &new_item, 4)
    add_route(&mut exact, &p, &query, 5)
    if add_dynamic_route(&mut routes, &g, &item, 6) != ok() { return 2 }
    if add_dynamic_route(&mut routes, &d, &item, 7) != ok() { return 2 }
    if add_dynamic_route(&mut routes, &u, &sub, 8) != ok() { return 2 }
    if add_dynamic_route(&mut routes, &p, &other, 12) != ok() { return 2 }
    let lfd = listen(0)
    if lfd < 0 { return 3 }
    var port: bytes = seq_new()
    append_decimal(&mut port, port_of(lfd) as i64)
    match create_file(&pf) {
        Ok(f) => { let ignored = write_file(&f, &port) }
        Err(e) => { return 4 }
    }
    while true {
        let fd = accept_conn(lfd)
        if fd < 0 { return 5 }
        let conn = conn_plain(fd)
        var carry: bytes = seq_new()
        let read = read_dynamic_request(&conn, 2000, 2000, true, 64, &mut carry, &exact, &routes)
        var out: bytes = seq_new()
        match read {
            Failed(f) => { let s = "failed" out = to_bytes(s) }
            Ready(req) => {
                var r = req
                // Changing the fields after the read changes nothing.
                let changed = "/a"
                r.target = to_bytes(changed)
                match request_route(&r) {
                    Matched(id) => {
                        let s = "matched "
                        out = to_bytes(s)
                        append_decimal(&mut out, id as i64)
                    }
                    NoMatch => {
                        let s = "none allow="
                        out = to_bytes(s)
                    }
                }
                let allow = request_allowed_methods(&r)
                if len(allow) > 0 {
                    let s = " ["
                    let sb = to_bytes(s)
                    append_bytes(&mut out, &sb)
                    append_bytes(&mut out, &allow)
                    push(out, 93)
                }
            }
        }
        let reason = "OK"
        let ct = "text/plain"
        let ignored = respond(&conn, 2000, 200, &reason, &ct, &out, false)
        let ignored_close = close_conn(fd)
    }
    return 0
}
"#;

#[test]
fn unmatched_requests_report_the_methods_their_target_allows() {
    if !have_cc() {
        return;
    }
    let scratch = Scratch::new("allow-loopback");
    let main = scratch.write("main.cave", ALLOW_FIXTURE);
    let exe = scratch.dir.join("server");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg("--dep")
        .arg(format!("granite={}", granite_src().display()))
        .arg(&main)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let portfile = scratch.dir.join("port");
    let child = Command::new(exe).arg(&portfile).spawn().unwrap();
    let mut srv = Server {
        child,
        port: 0,
        _scratch: scratch,
    };
    for _ in 0..500 {
        if let Ok(s) = std::fs::read_to_string(&portfile) {
            if let Ok(port) = s.parse::<u16>() {
                srv.port = port;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_ne!(srv.port, 0, "fixture server did not report its port");
    for (method, target, expected) in [
        // A match carries no allow list.
        ("GET", "/a", "matched 1"),
        ("POST", "/a", "matched 2"),
        ("GET", "/items/42", "matched 6"),
        // A dynamic match carries no list, though an exact route lists GET.
        ("POST", "/b/c", "matched 12"),
        // Exact routes, in table order, each method once (GET /a is listed twice).
        // Route methods that are not tokens (empty, "A,B", "X Y", a tab) are
        // never listed.
        ("PUT", "/a", "none allow= [GET, POST]"),
        ("get", "/a", "none allow= [GET, POST]"),
        ("PUT", "/b/c", "none allow= [GET, POST]"),
        // Exact first, then dynamic; GET appears once.
        ("PUT", "/items/new", "none allow= [GET, DELETE]"),
        ("POST", "/items/42", "none allow= [GET, DELETE]"),
        ("GET", "/items/42/x", "none allow= [PUT]"),
        // The query string takes part, as in routing.
        ("GET", "/q?x=1", "none allow= [POST]"),
        ("GET", "/q", "none allow="),
        ("POST", "/items/42?x=1", "none allow="),
        // No route has this target: 404, not 405.
        ("GET", "/nowhere", "none allow="),
    ] {
        let req = format!("{method} {target} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
        assert_eq!(
            exchange(&srv, &[req.as_bytes()], 0, false),
            ok(expected, false),
            "{method} {target}"
        );
    }
}
