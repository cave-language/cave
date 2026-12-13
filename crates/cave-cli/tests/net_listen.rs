//! Native integration tests for the opt-in IPv4 listener `net::listen_ipv4`
//! (`std/net.cave` + `std/net_shim.c`, ADR 0049).
//!
//! A dedicated test target (not `e2e.rs`) so this slice does not overlap other
//! work on the shared driver tests. Every program is built by the shipped `cave`
//! driver through the normal native path (generated C + the header-checked net
//! shim, libc only). A small test-only C fixture, passed with `--link`, reports
//! the exact bound address via `getsockname` and counts open descriptors; two
//! further fixtures interpose libc `socket`/`listen` to force those failures.
//! All listeners are short-lived, on ephemeral ports, and only reached by a
//! local client in the same process. Gated on a C compiler; each test skips
//! cleanly when none is available.

use std::path::{Path, PathBuf};
use std::process::Command;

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
            std::env::temp_dir().join(format!("cave-netlisten-{tag}-{}-{n}", std::process::id()));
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

/// Test-only fixture: the exact IPv4 address a descriptor is bound to (host
/// order, from `getsockname`; `-1` if not an AF_INET socket) and the number of
/// open descriptors in the process (probed with `fcntl(F_GETFD)`).
const PROBE_C: &str = r#"
#include <sys/socket.h>
#include <netinet/in.h>
#include <arpa/inet.h>
#include <fcntl.h>
#include <stdint.h>
#include <string.h>
int64_t test_bound_addr(int32_t fd) {
    struct sockaddr_in a;
    socklen_t l = sizeof(a);
    memset(&a, 0, sizeof(a));
    if (getsockname(fd, (struct sockaddr *)&a, &l) < 0 || a.sin_family != AF_INET) {
        return -1;
    }
    return (int64_t)ntohl(a.sin_addr.s_addr);
}
int32_t test_open_fds(void) {
    int32_t n = 0;
    for (int fd = 0; fd < 4096; fd++) {
        if (fcntl(fd, F_GETFD) != -1) {
            n++;
        }
    }
    return n;
}
"#;

/// Test double that makes every `listen` fail with EOPNOTSUPP, after `socket`
/// and `bind` succeeded — exercising the shim's listen-failure cleanup.
const FAIL_LISTEN_C: &str = r#"
#include <errno.h>
int listen(int fd, int backlog) {
    (void)fd;
    (void)backlog;
    errno = EOPNOTSUPP;
    return -1;
}
"#;

/// Test double that makes every `socket` fail with EMFILE.
const FAIL_SOCKET_C: &str = r#"
#include <errno.h>
int socket(int domain, int type, int protocol) {
    (void)domain;
    (void)type;
    (void)protocol;
    errno = EMFILE;
    return -1;
}
"#;

const EINVAL: i32 = 22;
const EMFILE: i32 = 24;
const EOPNOTSUPP: i32 = 95;
const EADDRINUSE: i32 = 98;
const EADDRNOTAVAIL: i32 = 99;
const LOOPBACK: i64 = 0x7f00_0001;

/// Build `src` with the shipped driver (`cave build`) and the given `--link`
/// inputs, run it, and return (stdout lines, exit code).
fn build_and_run(tag: &str, src: &str, links: &[(&str, &str)]) -> (Vec<String>, i32) {
    let s = Scratch::new(tag);
    let prog = s.write("prog.cave", src);
    let exe = s.dir.join("prog");
    let mut cmd = Command::new(cave_bin());
    cmd.arg("build").arg(&prog).arg("-o").arg(&exe);
    let link_paths: Vec<PathBuf> = links.iter().map(|(n, c)| s.write(n, c)).collect();
    for p in &link_paths {
        cmd.arg("--link").arg(p as &Path);
    }
    let out = cmd.output().expect("spawn cave");
    assert!(
        out.status.success(),
        "cave build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(&exe).output().expect("run program");
    let stdout = String::from_utf8_lossy(&run.stdout).into_owned();
    (
        stdout.lines().map(str::to_string).collect(),
        run.status.code().unwrap_or(-1),
    )
}

fn ints(lines: &[String]) -> Vec<i64> {
    lines
        .iter()
        .map(|l| {
            l.trim()
                .parse::<i64>()
                .unwrap_or_else(|_| panic!("not an int: {l:?}"))
        })
        .collect()
}

/// Explicit loopback, explicit wildcard, and the legacy loopback listener each
/// bind exactly the expected address on an ephemeral port; a local TCP client
/// reaches the new listener and bytes round-trip through `accept`/`recv`/`send`.
#[test]
fn listen_ipv4_binds_exact_address_and_accepts() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let src = r#"
use net::listen_ipv4
use net::listen_loopback
use net::local_port
use net::accept
use net::connect_loopback
use net::recv
use net::send
use net::close

extern "C" fn test_bound_addr(fd: i32) -> i64

fn flag(b: bool) {
    if b {
        print(1)
    } else {
        print(0)
    }
}

fn main() -> i32 {
    let lo = "127.0.0.1"
    let fd = listen_ipv4(&lo, 0, 4)
    if fd < 0 {
        print(fd)
        return 1
    }
    print(test_bound_addr(fd))
    let port = local_port(fd)
    print(port)

    let c = connect_loopback(port)
    if c < 0 {
        print(c)
        return 2
    }
    let a = accept(fd)
    if a < 0 {
        print(a)
        return 3
    }
    let text = "ping"
    let msg = to_bytes(text)
    print(send(c, &msg, 0, 4))
    var buf: bytes = seq_new()
    var i = 0
    while i < 16 {
        push(buf, 0)
        i = i + 1
    }
    let n = recv(a, &mut buf)
    print(n)
    flag(buf[0] == 112 && buf[3] == 103)
    close(a)
    close(c)
    close(fd)

    let any = "0.0.0.0"
    let w = listen_ipv4(&any, 0, 4)
    if w < 0 {
        print(w)
        return 4
    }
    print(test_bound_addr(w))
    let wport = local_port(w)
    flag(wport > 0)
    let wc = connect_loopback(wport)
    let wa = accept(w)
    flag(wc >= 0 && wa >= 0)
    close(wa)
    close(wc)
    close(w)

    let legacy = listen_loopback(0, 4)
    if legacy < 0 {
        print(legacy)
        return 5
    }
    print(test_bound_addr(legacy))
    flag(local_port(legacy) > 0)
    close(legacy)
    return 0
}
"#;
    let (lines, code) = build_and_run("ok", src, &[("probe.c", PROBE_C)]);
    assert_eq!(code, 0, "program failed: {lines:?}");
    assert_eq!(lines.len(), 10, "{lines:?}");
    assert_eq!(lines[0], LOOPBACK.to_string(), "explicit loopback address");
    let port: i64 = lines[1].parse().unwrap();
    assert!((1..=65535).contains(&port), "ephemeral port {port}");
    assert_eq!(lines[2], "4", "sent");
    assert_eq!(lines[3], "4", "received");
    assert_eq!(lines[4], "1", "payload");
    assert_eq!(lines[5], "0", "wildcard binds INADDR_ANY");
    assert_eq!(lines[6], "1", "wildcard ephemeral port");
    assert_eq!(lines[7], "1", "wildcard accepts a local client");
    assert_eq!(
        lines[8],
        LOOPBACK.to_string(),
        "legacy listener stays on loopback"
    );
    assert_eq!(lines[9], "1", "legacy ephemeral port");
}

/// Every invalid address or argument returns -EINVAL without opening (or
/// leaking) a descriptor, repeatedly; a later valid bind still succeeds.
#[test]
fn listen_ipv4_rejects_invalid_input_without_leaking() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let src = r#"
use net::listen_ipv4
use net::local_port
use net::close

extern "C" fn test_open_fds() -> i32
extern "C" fn test_bound_addr(fd: i32) -> i64

fn attempt(addr: &str, port: i32, backlog: i32) {
    print(listen_ipv4(addr, port, backlog))
}

fn round() {
    let empty = ""
    attempt(&empty, 0, 4)
    let short = "127.0.0"
    attempt(&short, 0, 4)
    let range = "256.0.0.1"
    attempt(&range, 0, 4)
    let five = "1.2.3.4.5"
    attempt(&five, 0, 4)
    let space = " 127.0.0.1"
    attempt(&space, 0, 4)
    let trail = "127.0.0.1 "
    attempt(&trail, 0, 4)
    let sign = "-1.0.0.1"
    attempt(&sign, 0, 4)
    let over = "127.000.000.0001"
    attempt(&over, 0, 4)
    let long = "1111111111111111111111111111111111111111111111111111111111111111.0.0.1"
    attempt(&long, 0, 4)
    let nul_end = "127.0.0.1\0"
    attempt(&nul_end, 0, 4)
    let nul_mid = "127.0\0.0.1"
    attempt(&nul_mid, 0, 4)
    let nul_only = "\0"
    attempt(&nul_only, 0, 4)
    let host = "localhost"
    attempt(&host, 0, 4)
    let v6 = "::1"
    attempt(&v6, 0, 4)
    let v6b = "fe80::1"
    attempt(&v6b, 0, 4)
    let lo = "127.0.0.1"
    attempt(&lo, 0 - 1, 4)
    attempt(&lo, 65536, 4)
    attempt(&lo, 2147483647, 4)
    attempt(&lo, 0 - 2147483647, 4)
    attempt(&lo, 0, 0 - 1)
    let any = "0.0.0.0"
    attempt(&any, 70000, 4)
    attempt(&any, 0, 0 - 1)
}

fn flag(b: bool) {
    if b {
        print(1)
    } else {
        print(0)
    }
}

fn main() -> i32 {
    let before = test_open_fds()
    var r = 0
    while r < 25 {
        round()
        r = r + 1
    }
    let after = test_open_fds()
    print(after - before)

    let lo = "127.0.0.1"
    let fd = listen_ipv4(&lo, 0, 0)
    flag(fd >= 0)
    print(test_bound_addr(fd))
    flag(local_port(fd) > 0)
    close(fd)
    print(test_open_fds() - before)
    return 0
}
"#;
    let (lines, code) = build_and_run("invalid", src, &[("probe.c", PROBE_C)]);
    assert_eq!(code, 0, "program failed: {lines:?}");
    let per_round = 22;
    assert_eq!(lines.len(), per_round * 25 + 5, "{lines:?}");
    let results = ints(&lines[..per_round * 25]);
    for (i, r) in results.iter().enumerate() {
        assert_eq!(
            *r,
            -(EINVAL as i64),
            "case {} of round {}",
            i % per_round,
            i / per_round
        );
    }
    let tail = &lines[per_round * 25..];
    assert_eq!(tail[0], "0", "descriptor leak across invalid attempts");
    assert_eq!(tail[1], "1", "later valid bind succeeds");
    assert_eq!(tail[2], LOOPBACK.to_string());
    assert_eq!(tail[3], "1");
    assert_eq!(tail[4], "0", "descriptor leak after close");
}

/// Binding an occupied port and a non-local address return the bind errno and
/// release the new descriptor every time; once the port is freed, a bind to that
/// exact port succeeds.
#[test]
fn listen_ipv4_bind_failures_return_errno_and_close() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let src = r#"
use net::listen_ipv4
use net::local_port
use net::close

extern "C" fn test_open_fds() -> i32
extern "C" fn test_bound_addr(fd: i32) -> i64

fn flag(b: bool) {
    if b {
        print(1)
    } else {
        print(0)
    }
}

fn main() -> i32 {
    let lo = "127.0.0.1"
    let any = "0.0.0.0"
    let foreign = "192.0.2.1"
    let held = listen_ipv4(&lo, 0, 4)
    if held < 0 {
        print(held)
        return 1
    }
    let port = local_port(held)
    let before = test_open_fds()
    var i = 0
    while i < 20 {
        print(listen_ipv4(&lo, port, 4))
        print(listen_ipv4(&any, port, 4))
        print(listen_ipv4(&foreign, 0, 4))
        i = i + 1
    }
    print(test_open_fds() - before)
    close(held)

    let again = listen_ipv4(&lo, port, 4)
    flag(again >= 0)
    flag(local_port(again) == port)
    print(test_bound_addr(again))
    close(again)
    return 0
}
"#;
    let (lines, code) = build_and_run("bindfail", src, &[("probe.c", PROBE_C)]);
    assert_eq!(code, 0, "program failed: {lines:?}");
    assert_eq!(lines.len(), 60 + 4, "{lines:?}");
    let results = ints(&lines[..60]);
    for chunk in results.chunks(3) {
        assert_eq!(chunk[0], -(EADDRINUSE as i64), "occupied loopback port");
        assert_eq!(chunk[1], -(EADDRINUSE as i64), "occupied port via wildcard");
        assert_eq!(chunk[2], -(EADDRNOTAVAIL as i64), "non-local address");
    }
    assert_eq!(lines[60], "0", "descriptor leak across bind failures");
    assert_eq!(lines[61], "1", "freed port binds again");
    assert_eq!(lines[62], "1");
    assert_eq!(lines[63], LOOPBACK.to_string());
}

/// A `listen` failure returns its -errno and closes the bound descriptor; a
/// `socket` failure returns its -errno. Both via interposed libc test doubles.
#[test]
fn listen_ipv4_socket_and_listen_failures_return_errno() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let src = r#"
use net::listen_ipv4

extern "C" fn test_open_fds() -> i32

fn flag(b: bool) {
    if b {
        print(1)
    } else {
        print(0)
    }
}

fn main() -> i32 {
    let lo = "127.0.0.1"
    let before = test_open_fds()
    var i = 0
    while i < 20 {
        print(listen_ipv4(&lo, 0, 4))
        i = i + 1
    }
    print(test_open_fds() - before)
    return 0
}
"#;
    let (lines, code) = build_and_run(
        "listenfail",
        src,
        &[("probe.c", PROBE_C), ("fail_listen.c", FAIL_LISTEN_C)],
    );
    assert_eq!(code, 0, "program failed: {lines:?}");
    assert_eq!(lines.len(), 21, "{lines:?}");
    for r in ints(&lines[..20]) {
        assert_eq!(r, -(EOPNOTSUPP as i64), "listen failure errno");
    }
    assert_eq!(lines[20], "0", "listen failure leaked the descriptor");

    let (lines, code) = build_and_run(
        "socketfail",
        src,
        &[("probe.c", PROBE_C), ("fail_socket.c", FAIL_SOCKET_C)],
    );
    assert_eq!(code, 0, "program failed: {lines:?}");
    assert_eq!(lines.len(), 21, "{lines:?}");
    for r in ints(&lines[..20]) {
        assert_eq!(r, -(EMFILE as i64), "socket failure errno");
    }
    assert_eq!(lines[20], "0");
}

/// The generated C for a program using `listen_ipv4` carries the conditionally
/// injected, header-checked net shim (real libc socket headers, `inet_pton`
/// parsing, and the unchanged loopback path). The native tests above build with
/// no `--link` library flags beyond the test fixtures, i.e. libc only.
#[test]
fn listen_ipv4_uses_header_checked_libc_only_shim() {
    let s = Scratch::new("emit");
    let prog = s.write(
        "prog.cave",
        "use net::listen_ipv4\nfn flag(b: bool) {
    if b {
        print(1)
    } else {
        print(0)
    }
}

fn main() -> i32 {\n    let a = \"127.0.0.1\"\n    let fd = listen_ipv4(&a, 0, 1)\n    return 0\n}\n",
    );
    let c = s.dir.join("prog.c");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg(&prog)
        .arg("--emit-c")
        .arg("-o")
        .arg(&c)
        .output()
        .expect("spawn cave");
    assert!(
        out.status.success(),
        "cave build --emit-c failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = std::fs::read_to_string(&c).unwrap();
    assert!(text.contains("#include <sys/socket.h>"));
    assert!(text.contains("#include <arpa/inet.h>"));
    assert!(
        text.contains("int32_t cave_net_listen_ipv4(const uint8_t *address, size_t address_len")
    );
    assert!(text.contains("inet_pton(AF_INET, text, &parsed)"));
    assert!(text.contains("htonl(INADDR_LOOPBACK)"));
}
