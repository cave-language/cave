//! `quarry graph --manifest <path>`: read-only JSON export of the resolved
//! package graph (A2). Edge tuples are checked against the `--dep-edge`
//! arguments `quarry build` hands the compiler (captured via a fake compiler).

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn cave_bin() -> &'static str {
    env!("CARGO_BIN_EXE_cave")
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
            std::env::temp_dir().join(format!("cave-qgraph-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch { dir }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn build_quarry(dir: &Path) -> PathBuf {
    let bin = dir.join("quarry-tool");
    let o = Command::new(cave_bin())
        .arg("build")
        .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../quarry/quarry.cave"))
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("spawn cave build quarry");
    assert!(
        o.status.success(),
        "building quarry failed: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    bin
}

// ---- minimal strict JSON parser (the workspace has no JSON dependency) ----

#[derive(Debug, Clone, PartialEq)]
enum J {
    Str(String),
    Int(i64),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

struct P<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\n' | b'\t' | b'\r') {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) {
        assert_eq!(
            self.s.get(self.i),
            Some(&c),
            "expected {:?} at {}",
            c as char,
            self.i
        );
        self.i += 1;
    }
    fn value(&mut self) -> J {
        self.ws();
        match self.s[self.i] {
            b'{' => {
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.s[self.i] == b'}' {
                    self.i += 1;
                    return J::Obj(v);
                }
                loop {
                    self.ws();
                    let k = match self.value() {
                        J::Str(k) => k,
                        o => panic!("non-string key {o:?}"),
                    };
                    self.ws();
                    self.eat(b':');
                    let val = self.value();
                    v.push((k, val));
                    self.ws();
                    if self.s[self.i] == b',' {
                        self.i += 1;
                    } else {
                        self.eat(b'}');
                        return J::Obj(v);
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.s[self.i] == b']' {
                    self.i += 1;
                    return J::Arr(v);
                }
                loop {
                    v.push(self.value());
                    self.ws();
                    if self.s[self.i] == b',' {
                        self.i += 1;
                    } else {
                        self.eat(b']');
                        return J::Arr(v);
                    }
                }
            }
            b'"' => {
                self.i += 1;
                let mut out: Vec<u8> = Vec::new();
                loop {
                    let c = self.s[self.i];
                    self.i += 1;
                    match c {
                        b'"' => break,
                        b'\\' => {
                            let e = self.s[self.i];
                            self.i += 1;
                            match e {
                                b'"' => out.push(b'"'),
                                b'\\' => out.push(b'\\'),
                                b'/' => out.push(b'/'),
                                b'n' => out.push(b'\n'),
                                b't' => out.push(b'\t'),
                                b'r' => out.push(b'\r'),
                                b'b' => out.push(8),
                                b'f' => out.push(12),
                                b'u' => {
                                    let h =
                                        std::str::from_utf8(&self.s[self.i..self.i + 4]).unwrap();
                                    self.i += 4;
                                    let cp = u32::from_str_radix(h, 16).unwrap();
                                    let ch = char::from_u32(cp).expect("lone surrogate");
                                    let mut b = [0u8; 4];
                                    out.extend_from_slice(ch.encode_utf8(&mut b).as_bytes());
                                }
                                _ => panic!("bad escape"),
                            }
                        }
                        c if c < 0x20 => panic!("raw control byte in JSON string"),
                        c => out.push(c),
                    }
                }
                J::Str(String::from_utf8(out).expect("invalid UTF-8 in JSON string"))
            }
            b'0'..=b'9' | b'-' => {
                let st = self.i;
                self.i += 1;
                while self.i < self.s.len() && self.s[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                J::Int(
                    std::str::from_utf8(&self.s[st..self.i])
                        .unwrap()
                        .parse()
                        .unwrap(),
                )
            }
            c => panic!("unexpected byte {:?} at {}", c as char, self.i),
        }
    }
}

fn parse(bytes: &[u8]) -> J {
    let mut p = P { s: bytes, i: 0 };
    let v = p.value();
    p.ws();
    assert_eq!(p.i, bytes.len(), "trailing bytes after JSON document");
    v
}

fn field<'a>(o: &'a J, k: &str) -> &'a J {
    match o {
        J::Obj(v) => {
            &v.iter()
                .find(|(n, _)| n == k)
                .unwrap_or_else(|| panic!("no {k}"))
                .1
        }
        _ => panic!("not an object"),
    }
}

fn s(j: &J) -> String {
    match j {
        J::Str(x) => x.clone(),
        o => panic!("not a string: {o:?}"),
    }
}

type Edge = (String, String, String);

/// Parse a graph document: (entry, source_dir, edges).
fn doc(out: &[u8]) -> (String, String, Vec<Edge>) {
    let j = parse(out);
    assert_eq!(field(&j, "schema_version"), &J::Int(1));
    assert_eq!(s(field(&j, "kind")), "dependency-graph");
    let edges = match field(&j, "edges") {
        J::Arr(a) => a
            .iter()
            .map(|e| {
                if let J::Obj(m) = e {
                    assert_eq!(m.len(), 3, "edge has exactly from/alias/to");
                }
                (s(field(e, "from")), s(field(e, "alias")), s(field(e, "to")))
            })
            .collect(),
        o => panic!("edges not an array: {o:?}"),
    };
    (s(field(&j, "entry")), s(field(&j, "source_dir")), edges)
}

fn w(p: &Path, body: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, body).unwrap();
}

fn graph(quarry: &Path, cwd: &Path, manifest: &Path) -> Output {
    Command::new(quarry)
        .arg("graph")
        .arg("--manifest")
        .arg(manifest)
        .current_dir(cwd)
        .output()
        .expect("spawn quarry graph")
}

/// Run `quarry build` with a fake compiler that records its argv (NUL-separated)
/// and return the `--dep-edge` triples plus the entry argument.
fn build_edges(quarry: &Path, scratch: &Path, cwd: &Path, manifest: &Path) -> (String, Vec<Edge>) {
    let cap = scratch.join("argv.cap");
    let fake = scratch.join("fake-cave.sh");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\nprintf '%s\\0' \"$@\" > '{}'\nexit 0\n",
            cap.display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut cmd = Command::new(quarry);
    cmd.args(["build", "--compiler"])
        .arg(&fake)
        .arg("--manifest")
        .arg(manifest)
        .current_dir(cwd);
    let mut o = cmd.output().unwrap();
    // The ETXTBSY race on a just-written script (see e2e.rs,
    // `quarry_output_retrying_etxtbsy`): rerun once on `(errno 26)`.
    if String::from_utf8_lossy(&o.stderr).contains("(errno 26)") {
        std::thread::sleep(std::time::Duration::from_millis(50));
        o = cmd.output().unwrap();
    }
    assert!(
        o.status.success(),
        "build: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    let raw = std::fs::read(&cap).unwrap();
    let args: Vec<String> = raw
        .split(|b| *b == 0)
        .filter(|x| !x.is_empty())
        .map(|x| String::from_utf8(x.to_vec()).unwrap())
        .collect();
    let entry = args[1].clone();
    let mut edges = Vec::new();
    let mut i = 2;
    while i + 3 < args.len() && args[i] == "--dep-edge" {
        edges.push((
            args[i + 1].clone(),
            args[i + 2].clone(),
            args[i + 3].clone(),
        ));
        i += 4;
    }
    (entry, edges)
}

/// app -> {a, b}; a -> {shared, util=ua}; b -> {shared (via symlink), util=ub};
/// shared -> leaf. `util` is reused by two importers with distinct targets.
fn diamond(root: &Path) -> PathBuf {
    let p = root.join("proj");
    w(
        &p.join("app/src/main.cave"),
        "fn main() -> i32 { return 0 }\n",
    );
    w(
        &p.join("app/quarry.manifest"),
        "dep:a=../a/src\ndep:b=../b/src\n",
    );
    w(&p.join("a/src/a.cave"), "pub fn f() -> i32 { return 1 }\n");
    w(
        &p.join("a/quarry.manifest"),
        "dep:shared=../shared/src\ndep:util=../ua/src\n",
    );
    w(&p.join("b/src/b.cave"), "pub fn f() -> i32 { return 1 }\n");
    w(
        &p.join("b/quarry.manifest"),
        "dep:util=../ub/src\ndep:shared=../sharedlink/src\n",
    );
    w(
        &p.join("ua/src/util.cave"),
        "pub fn f() -> i32 { return 1 }\n",
    );
    w(
        &p.join("ub/src/util.cave"),
        "pub fn f() -> i32 { return 2 }\n",
    );
    w(
        &p.join("shared/src/shared.cave"),
        "pub fn f() -> i32 { return 1 }\n",
    );
    w(&p.join("shared/quarry.manifest"), "dep:leaf=../leaf/src\n");
    w(
        &p.join("leaf/src/leaf.cave"),
        "pub fn f() -> i32 { return 1 }\n",
    );
    std::os::unix::fs::symlink(p.join("shared"), p.join("sharedlink")).unwrap();
    p.join("app/quarry.manifest")
}

#[test]
fn graph_matches_build_edges_and_is_deterministic() {
    let sc = Scratch::new("parity");
    let quarry = build_quarry(&sc.dir);

    // No dependencies: empty edge array.
    let none = sc.dir.join("none");
    w(
        &none.join("src/main.cave"),
        "fn main() -> i32 { return 0 }\n",
    );
    w(&none.join("quarry.manifest"), "");
    let o = graph(&quarry, &sc.dir, &none.join("quarry.manifest"));
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let (entry, sdir, edges) = doc(&o.stdout);
    assert!(edges.is_empty());
    assert_eq!(sdir, format!("{}/src", none.display()));
    assert_eq!(entry, format!("{}/src/main.cave", none.display()));
    let (b_entry, b_edges) = build_edges(&quarry, &sc.dir, &sc.dir, &none.join("quarry.manifest"));
    assert_eq!((b_entry, b_edges), (entry, edges));

    // Diamond + symlinked shared package + alias reuse.
    let manifest = diamond(&sc.dir);
    let o = graph(&quarry, &sc.dir, &manifest);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(o.stderr.is_empty());
    let (entry, sdir, edges) = doc(&o.stdout);
    let (b_entry, b_edges) = build_edges(&quarry, &sc.dir, &sc.dir, &manifest);
    assert_eq!(entry, b_entry);
    assert!(entry.starts_with(&sdir));
    assert_eq!(edges, b_edges, "graph edges == build's --dep-edge tuples");
    // 2 app edges + a(shared, util) + b(util, shared) + shared->leaf once.
    assert_eq!(edges.len(), 7);
    let count = |alias: &str| edges.iter().filter(|e| e.1 == alias).count();
    assert_eq!(count("shared"), 2, "diamond keeps both incoming bindings");
    assert_eq!(count("leaf"), 1, "shared's outgoing edge emitted once");
    let utils: Vec<_> = edges.iter().filter(|e| e.1 == "util").collect();
    assert_eq!(utils.len(), 2);
    assert_ne!(utils[0].0, utils[1].0, "same alias, distinct importers");
    assert_ne!(utils[0].2, utils[1].2);
    assert!(edges.iter().any(|e| e.2.contains("/sharedlink/src")));

    let again = graph(&quarry, &sc.dir, &manifest);
    assert_eq!(o.stdout, again.stdout, "byte-identical repeated output");
}

#[test]
fn graph_bare_and_absolute_manifest_without_compiler_preserves_out() {
    let sc = Scratch::new("cwd");
    let quarry = build_quarry(&sc.dir);
    let proj = sc.dir.join("p");
    w(
        &proj.join("src/main.cave"),
        "fn main() -> i32 { return 0 }\n",
    );
    w(
        &proj.join("libs/lib.cave"),
        "pub fn f() -> i32 { return 1 }\n",
    );
    w(&proj.join("quarry.manifest"), "dep:lib=libs\n");
    std::fs::write(proj.join("quarry-out"), b"previous").unwrap();

    let bare = graph(&quarry, &proj, Path::new("quarry.manifest"));
    assert!(
        bare.status.success(),
        "{}",
        String::from_utf8_lossy(&bare.stderr)
    );
    let (entry, _, edges) = doc(&bare.stdout);
    assert_eq!(entry, "./src/main.cave");
    assert_eq!(edges, vec![("./src".into(), "lib".into(), "./libs".into())]);

    let other = sc.dir.join("elsewhere");
    std::fs::create_dir_all(&other).unwrap();
    let abs = graph(&quarry, &other, &proj.join("quarry.manifest"));
    assert!(
        abs.status.success(),
        "{}",
        String::from_utf8_lossy(&abs.stderr)
    );
    let (_, _, edges) = doc(&abs.stdout);
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].2, format!("{}/libs", proj.display()));
    assert_eq!(std::fs::read(proj.join("quarry-out")).unwrap(), b"previous");
    assert!(std::fs::read_dir(&other).unwrap().next().is_none());
}

#[test]
fn graph_escapes_quotes_backslashes_and_controls() {
    let sc = Scratch::new("esc");
    let quarry = build_quarry(&sc.dir);
    let proj = sc.dir.join("q\"b\\s");
    w(
        &proj.join("src/main.cave"),
        "fn main() -> i32 { return 0 }\n",
    );
    let alias = "we\"i\\rd\tx";
    w(
        &proj.join(format!("libs/{alias}.cave")),
        "pub fn f() -> i32 { return 1 }\n",
    );
    w(
        &proj.join("quarry.manifest"),
        &format!("dep:{alias}=libs\n"),
    );
    let o = graph(&quarry, &sc.dir, &proj.join("quarry.manifest"));
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let text = String::from_utf8(o.stdout.clone()).unwrap();
    assert!(text.contains("\\u0009"), "tab escaped: {text}");
    assert!(text.contains("\\\""), "quote escaped");
    let (entry, _, edges) = doc(&o.stdout);
    assert_eq!(entry, format!("{}/src/main.cave", proj.display()));
    assert_eq!(edges[0].1, alias);
    assert_eq!(edges[0].2, format!("{}/libs", proj.display()));
}

#[test]
fn graph_failures_keep_diagnostics_and_empty_stdout() {
    let sc = Scratch::new("fail");
    let quarry = build_quarry(&sc.dir);
    let mk = |name: &str, manifest: &str| {
        let p = sc.dir.join(name);
        w(&p.join("src/main.cave"), "fn main() -> i32 { return 0 }\n");
        w(&p.join("quarry.manifest"), manifest);
        p
    };

    let p = mk("missing", "dep:nope=../nope/src\n");
    let o = graph(&quarry, &sc.dir, &p.join("quarry.manifest"));
    assert!(!o.status.success() && o.stdout.is_empty());
    assert!(String::from_utf8_lossy(&o.stderr).contains("not found"));

    let p = mk("malformed", "dep:=src\n");
    let o = graph(&quarry, &sc.dir, &p.join("quarry.manifest"));
    assert!(!o.status.success() && o.stdout.is_empty());
    assert!(String::from_utf8_lossy(&o.stderr).contains("needs `alias=root`"));

    // Cycle: app -> a -> app.
    let p = mk("cycle", "dep:a=../a/src\n");
    w(
        &sc.dir.join("a/src/a.cave"),
        "pub fn f() -> i32 { return 1 }\n",
    );
    w(
        &sc.dir.join("a/quarry.manifest"),
        "dep:cycle=../cycle/src\n",
    );
    w(
        &p.join("src/cycle.cave"),
        "pub fn f() -> i32 { return 1 }\n",
    );
    let o = graph(&quarry, &sc.dir, &p.join("quarry.manifest"));
    assert!(!o.status.success() && o.stdout.is_empty());
    assert!(String::from_utf8_lossy(&o.stderr).contains("dependency cycle"));

    // --manifest is required.
    let o = Command::new(&quarry).arg("graph").output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
}

#[test]
fn graph_stdout_write_failure_is_nonzero() {
    let sc = Scratch::new("full");
    let quarry = build_quarry(&sc.dir);
    let p = sc.dir.join("p");
    w(&p.join("src/main.cave"), "fn main() -> i32 { return 0 }\n");
    w(&p.join("quarry.manifest"), "");
    let full = match std::fs::OpenOptions::new().write(true).open("/dev/full") {
        Ok(f) => f,
        Err(_) => return, // environment without /dev/full
    };
    let o = Command::new(&quarry)
        .args(["graph", "--manifest"])
        .arg(p.join("quarry.manifest"))
        .stdout(Stdio::from(full))
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("could not write"));
}

/// A closed stdout pipe must yield the documented exit code 1 and diagnostic,
/// not death by SIGPIPE.
#[test]
fn graph_closed_stdout_pipe_returns_error_not_signal() {
    let sc = Scratch::new("pipe");
    let quarry = build_quarry(&sc.dir);
    let p = sc.dir.join("p");
    w(&p.join("src/main.cave"), "fn main() -> i32 { return 0 }\n");
    w(&p.join("quarry.manifest"), "");
    // `true` exits immediately, closing the read end; quarry starts writing only
    // after the sleep, so the pipe is deterministically closed.
    let script = "{ sleep 1; \"$0\" graph --manifest \"$1\"; echo \"rc=$?\" >&2; } | true";
    let o = Command::new("sh")
        .arg("-c")
        .arg(script)
        .arg(&quarry)
        .arg(p.join("quarry.manifest"))
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("rc=1"),
        "expected exit code 1, got stderr: {err}"
    );
    assert!(err.contains("could not write"), "stderr: {err}");
}
