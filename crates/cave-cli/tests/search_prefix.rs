//! `cave search --index <index.json> --symbol-prefix <prefix>`: ranked, paginated,
//! offline prefix search over a saved `api-search-index` (A2).

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "../src/json.rs"]
#[allow(dead_code)]
mod json;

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
            std::env::temp_dir().join(format!("cave-prefix-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch { dir }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn run(cwd: &Path, args: &[&str]) -> (String, String, i32) {
    let o = Command::new(cave_bin())
        .arg("search")
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("run cave search");
    (
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
        o.status.code().unwrap_or(-1),
    )
}

/// Real exports (no C compiler needed): `alpha` and `beta` both export `get`;
/// `gamma` exports 205 `bulk_NNN` functions for cap/paging tests.
fn fixture(dir: &Path) {
    let mut gamma = String::new();
    for i in 0..205 {
        gamma.push_str(&format!("pub fn bulk_{i:03}() -> i32 {{ return {i} }}\n"));
    }
    let pkgs: [(&str, String); 3] = [
        (
            "alpha",
            "pub fn get_all(n: i32) -> i32 { return n }\n\
             pub fn get(n: i32) -> i32 { return n }\n\
             pub struct Getter { x: i32 }\n\
             pub fn unrelated() -> i32 { return 1 }\n\
             fn get_private() -> i32 { return 1 }\n"
                .to_string(),
        ),
        (
            "beta",
            "pub fn get_or(a: i32) -> i32 { return a }\n\
             pub fn get(a: i32, b: i32) -> i32 { return a + b }\n\
             pub enum Other { A }\n"
                .to_string(),
        ),
        ("gamma", gamma),
    ];
    std::fs::create_dir_all(dir.join("app")).unwrap();
    std::fs::write(dir.join("app/main.cave"), "fn main() -> i32 { return 0 }\n").unwrap();
    for (p, src) in pkgs {
        std::fs::create_dir_all(dir.join(format!("src-{p}"))).unwrap();
        std::fs::write(dir.join(format!("src-{p}/{p}.cave")), src).unwrap();
        let o = Command::new(cave_bin())
            .arg("analyze")
            .arg(dir.join("app/main.cave"))
            .arg("--dep")
            .arg(format!("{p}={}", dir.join(format!("src-{p}")).display()))
            .arg("--export")
            .arg(p)
            .output()
            .expect("export");
        let out = String::from_utf8_lossy(&o.stdout).into_owned();
        assert!(
            o.status.success() && out.contains("\"resolved\":true"),
            "export {p}: {out} {}",
            String::from_utf8_lossy(&o.stderr)
        );
        std::fs::write(dir.join(format!("{p}.api.json")), out).unwrap();
    }
    let (idx, e, c) = run(
        dir,
        &[
            "--build-index",
            "alpha.api.json",
            "beta.api.json",
            "gamma.api.json",
        ],
    );
    assert_eq!(c, 0, "{e}");
    std::fs::write(dir.join("api.index.json"), idx).unwrap();
}

fn parse(s: &str) -> json::Json {
    json::parse_strict(s.trim_end()).expect("strict JSON")
}

fn names(v: &json::Json) -> Vec<(String, String)> {
    v.get("results")
        .and_then(|r| r.as_arr())
        .unwrap()
        .iter()
        .map(|h| {
            (
                h.get("package").unwrap().as_str().unwrap().to_string(),
                h.get("name").unwrap().as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn num(v: &json::Json, k: &str) -> u64 {
    v.get(k).and_then(|x| x.as_exact_u64()).unwrap()
}

#[test]
fn ranking_filter_and_provenance() {
    let s = Scratch::new("rank");
    let d = &s.dir;
    fixture(d);
    let (o, e, c) = run(d, &["--index", "api.index.json", "--symbol-prefix", "get"]);
    assert_eq!(c, 0, "{e}");
    let v = parse(&o);
    assert_eq!(
        v.get("kind").and_then(|k| k.as_str()),
        Some("api-symbol-prefix-search")
    );
    assert_eq!(num(&v, "schema_version"), 1);
    // Exact `get` in both packages first, then longer matches; case-sensitive so
    // `Getter` and private `get_private` are absent.
    let got = names(&v);
    let want: Vec<(String, String)> = [
        ("alpha", "get"),
        ("beta", "get"),
        ("alpha", "get_all"),
        ("beta", "get_or"),
    ]
    .iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect();
    assert_eq!(got, want, "{o}");
    assert_eq!(num(&v, "total"), 4);
    assert_eq!(num(&v, "offset"), 0);
    assert_eq!(num(&v, "count"), 4);
    assert!(
        matches!(v.get("next_offset"), Some(json::Json::Null)),
        "{o}"
    );
    // Provenance and distinct same-name signatures.
    let r = v.get("results").unwrap().as_arr().unwrap();
    assert_ne!(
        r[0].get("signature").unwrap().as_str(),
        r[1].get("signature").unwrap().as_str()
    );
    for h in r {
        assert!(h.get("signature").and_then(|x| x.as_str()).is_some());
        assert!(h.get("defined_at").and_then(|x| x.get("line")).is_some());
        assert!(h
            .get("source_fingerprint")
            .and_then(|x| x.as_str())
            .unwrap()
            .starts_with("fnv1a64:"));
        assert!(h
            .get("manifest")
            .and_then(|x| x.as_str())
            .unwrap()
            .ends_with(".api.json"));
    }
    // Package filter.
    let (o, _, c) = run(
        d,
        &[
            "--index",
            "api.index.json",
            "--symbol-prefix=get",
            "--package",
            "beta",
        ],
    );
    assert_eq!(c, 0);
    let v = parse(&o);
    assert_eq!(
        names(&v),
        vec![
            ("beta".to_string(), "get".to_string()),
            ("beta".to_string(), "get_or".to_string())
        ]
    );
    assert_eq!(
        v.get("query").unwrap().get("package").unwrap().as_str(),
        Some("beta")
    );
    // Case-sensitive: `Get` matches only the struct.
    let (o, _, _) = run(d, &["--index", "api.index.json", "--symbol-prefix", "Get"]);
    assert_eq!(
        names(&parse(&o)),
        vec![("alpha".to_string(), "Getter".to_string())]
    );
    // Existing exact search is unchanged in shape.
    let (o, _, c) = run(d, &["--index", "api.index.json", "--symbol", "get"]);
    assert_eq!(c, 0);
    assert!(
        o.contains("\"count\":2") && !o.contains("api-symbol-prefix-search"),
        "{o}"
    );
}

/// Exact indexed search keeps accepting prefix-mode tokens as literal selector
/// values and as the index operand (regression: they were once reserved options).
#[test]
fn exact_search_accepts_prefix_option_tokens_as_values() {
    let s = Scratch::new("compat");
    let d = &s.dir;
    fixture(d);
    for sel in ["--package", "--symbol"] {
        for tok in ["--offset", "--limit", "--symbol-prefix"] {
            let (o, e, c) = run(d, &["--index", "api.index.json", sel, tok]);
            assert_eq!(c, 0, "{sel} {tok}: {e}");
            assert!(o.contains("\"count\":0"), "{sel} {tok}: {o}");
        }
    }
    std::fs::copy(d.join("api.index.json"), d.join("--limit")).unwrap();
    let (o, e, c) = run(d, &["--index", "--limit", "--symbol", "get"]);
    assert_eq!(c, 0, "{e}");
    assert!(o.contains("\"count\":2"), "{o}");
    // Prefix mode still rejects an option-like spaced value.
    let (o, _, c) = run(
        d,
        &["--index", "api.index.json", "--symbol-prefix", "--limit"],
    );
    assert_eq!((c, o.as_str()), (2, ""));
}

#[test]
fn input_order_independent_and_pagination() {
    let s = Scratch::new("page");
    let d = &s.dir;
    fixture(d);
    let (fwd, _, _) = run(d, &["--index", "api.index.json", "--symbol-prefix", "get"]);
    let (rev_idx, e, c) = run(
        d,
        &[
            "--build-index",
            "gamma.api.json",
            "beta.api.json",
            "alpha.api.json",
        ],
    );
    assert_eq!(c, 0, "{e}");
    std::fs::write(d.join("rev.index.json"), rev_idx).unwrap();
    let (rev, _, _) = run(d, &["--index", "rev.index.json", "--symbol-prefix", "get"]);
    assert_eq!(fwd, rev, "reversed manifest order gives identical bytes");

    // Walk pages of 3 over `bulk_` + all: 205 total, each entry once, in order.
    let mut seen = Vec::new();
    let mut offset = 0u64;
    loop {
        let off = offset.to_string();
        let (o, e, c) = run(
            d,
            &[
                "--index",
                "api.index.json",
                "--symbol-prefix",
                "bulk_",
                "--limit",
                "3",
                "--offset",
                &off,
            ],
        );
        assert_eq!(c, 0, "{e}");
        let v = parse(&o);
        assert_eq!(num(&v, "total"), 205);
        assert_eq!(num(&v, "offset"), offset);
        assert!(num(&v, "count") <= 3);
        assert_eq!(num(&v, "count") as usize, names(&v).len());
        seen.extend(names(&v).into_iter().map(|(_, n)| n));
        match v.get("next_offset") {
            Some(json::Json::Null) => break,
            Some(n) => {
                let n = n.as_exact_u64().unwrap();
                assert_eq!(n, offset + 3);
                offset = n;
            }
            None => panic!("missing next_offset"),
        }
    }
    let expect: Vec<String> = (0..205).map(|i| format!("bulk_{i:03}")).collect();
    assert_eq!(seen, expect);

    // Default page cap and hard maximum.
    let (o, _, _) = run(
        d,
        &["--index", "api.index.json", "--symbol-prefix", "bulk_"],
    );
    let v = parse(&o);
    assert_eq!((num(&v, "limit"), num(&v, "count")), (50, 50));
    assert_eq!(
        v.get("next_offset").and_then(|x| x.as_exact_u64()),
        Some(50)
    );
    let (o, _, c) = run(
        d,
        &[
            "--index",
            "api.index.json",
            "--symbol-prefix",
            "bulk_",
            "--limit",
            "200",
        ],
    );
    assert_eq!(c, 0);
    let v = parse(&o);
    assert_eq!(num(&v, "count"), 200);
    assert_eq!(
        v.get("next_offset").and_then(|x| x.as_exact_u64()),
        Some(200)
    );
    // Last partial page, and offset beyond the end.
    let (o, _, _) = run(
        d,
        &[
            "--index",
            "api.index.json",
            "--symbol-prefix",
            "bulk_",
            "--limit",
            "200",
            "--offset",
            "200",
        ],
    );
    let v = parse(&o);
    assert_eq!(num(&v, "count"), 5);
    assert!(matches!(v.get("next_offset"), Some(json::Json::Null)));
    let (o, _, c) = run(
        d,
        &[
            "--index",
            "api.index.json",
            "--symbol-prefix",
            "bulk_",
            "--offset",
            "18446744073709551615",
        ],
    );
    assert_eq!(c, 0);
    let v = parse(&o);
    assert_eq!(num(&v, "count"), 0);
    assert!(matches!(v.get("next_offset"), Some(json::Json::Null)));
    // No match: empty page, null cursor.
    let (o, _, c) = run(d, &["--index", "api.index.json", "--symbol-prefix", "zzz"]);
    assert_eq!(c, 0);
    let v = parse(&o);
    assert_eq!((num(&v, "total"), num(&v, "count")), (0, 0));
    assert!(matches!(v.get("next_offset"), Some(json::Json::Null)));
    assert!(v.get("results").unwrap().as_arr().unwrap().is_empty());
}

#[test]
fn usage_errors_are_exit2_with_empty_stdout() {
    let s = Scratch::new("usage");
    let d = &s.dir;
    fixture(d);
    std::fs::write(d.join("bad.json"), "{\"kind\":\"api-search-index\"}").unwrap();
    let base = ["--index", "api.index.json"];
    let cases: Vec<(Vec<&str>, &str)> = vec![
        (vec!["--symbol-prefix", ""], "nonempty prefix"),
        (vec!["--symbol-prefix="], "nonempty prefix"),
        (vec!["--symbol-prefix"], "needs a name"),
        (vec!["--symbol-prefix", "--limit", "3"], "missing its value"),
        (
            vec!["--symbol-prefix", "g", "--symbol", "get"],
            "cannot be combined",
        ),
        (
            vec!["--symbol", "get", "--symbol-prefix", "g"],
            "cannot be combined",
        ),
        (
            vec!["--symbol-prefix", "g", "--symbol-prefix", "h"],
            "more than once",
        ),
        (
            vec!["--symbol-prefix", "g", "--limit", "0"],
            "between 1 and 200",
        ),
        (
            vec!["--symbol-prefix", "g", "--limit", "201"],
            "between 1 and 200",
        ),
        (
            vec!["--symbol-prefix", "g", "--limit", "-1"],
            "nonnegative integer",
        ),
        (
            vec!["--symbol-prefix", "g", "--limit", "x"],
            "nonnegative integer",
        ),
        (
            vec!["--symbol-prefix", "g", "--limit", ""],
            "nonnegative integer",
        ),
        (
            vec!["--symbol-prefix", "g", "--limit", "99999999999999999999"],
            "too large",
        ),
        (
            vec!["--symbol-prefix", "g", "--offset", "-1"],
            "nonnegative integer",
        ),
        (
            vec!["--symbol-prefix", "g", "--offset", "1.5"],
            "nonnegative integer",
        ),
        (
            vec!["--symbol-prefix", "g", "--offset", "18446744073709551616"],
            "too large",
        ),
        (vec!["--symbol-prefix", "g", "--offset"], "needs a name"),
        (
            vec!["--limit", "3", "--symbol", "get"],
            "only to `--symbol-prefix`",
        ),
        (
            vec!["--offset", "3", "--package", "alpha"],
            "only to `--symbol-prefix`",
        ),
        // A spaced `--package` must not swallow a prefix-mode option and turn an
        // invalid invocation into a successful page.
        (
            vec!["--symbol-prefix", "get", "--package", "--limit=0"],
            "`--package` is missing its value",
        ),
        (
            vec!["--symbol-prefix", "get", "--package", "--offset=-1"],
            "`--package` is missing its value",
        ),
        (
            vec!["--symbol-prefix", "get", "--package", "--symbol-prefix=ge"],
            "`--package` is missing its value",
        ),
        (
            vec!["--symbol-prefix", "get", "--package", "--limit"],
            "`--package` is missing its value",
        ),
        (
            vec!["--symbol-prefix", "get", "--package", "--compiler"],
            "`--package` is missing its value",
        ),
        // `--compiler` is Quarry's own option; it is never a spaced prefix value.
        (vec!["--symbol-prefix", "--compiler"], "missing its value"),
        (
            vec!["--symbol-prefix", "g", "--limit", "--compiler"],
            "missing its value",
        ),
    ];
    for (extra, msg) in cases {
        let mut a = base.to_vec();
        a.extend(extra.iter());
        let (o, e, c) = run(d, &a);
        assert_eq!(c, 2, "{a:?}: {e}");
        assert!(o.is_empty(), "{a:?}: stdout {o}");
        assert!(e.contains(msg), "{a:?}: want `{msg}` in `{e}`");
    }
    // Invalid / missing index artifacts.
    for f in ["bad.json", "missing.json"] {
        let (o, e, c) = run(d, &["--index", f, "--symbol-prefix", "g"]);
        assert_eq!(c, 2, "{e}");
        assert!(o.is_empty() && !e.is_empty());
    }
    // A prefix-mode option is not taken as the index operand of a prefix query.
    let (o, e, c) = run(d, &["--index", "--limit=0", "--symbol-prefix", "g"]);
    assert_eq!(c, 2, "{e}");
    assert!(
        o.is_empty() && e.contains("`--index` is missing its index file"),
        "{e}"
    );
    // The equals forms still pass option-like literals.
    let (o, e, c) = run(
        d,
        &[
            "--index",
            "api.index.json",
            "--symbol-prefix=--compiler",
            "--package=--limit=0",
        ],
    );
    assert_eq!(c, 0, "{e}");
    let v = parse(&o);
    let q = v.get("query").unwrap();
    assert_eq!(q.get("prefix").and_then(|x| x.as_str()), Some("--compiler"));
    assert_eq!(q.get("package").and_then(|x| x.as_str()), Some("--limit=0"));
    assert_eq!(num(&v, "total"), 0);
}

#[test]
fn offline_after_inputs_removed_and_quarry_matches_cave() {
    let s = Scratch::new("quarry");
    let d = &s.dir;
    fixture(d);
    for p in ["alpha", "beta", "gamma"] {
        std::fs::remove_file(d.join(format!("{p}.api.json"))).unwrap();
        std::fs::remove_dir_all(d.join(format!("src-{p}"))).unwrap();
    }
    let q = [
        "--index",
        "api.index.json",
        "--symbol-prefix",
        "get",
        "--limit",
        "3",
    ];
    let (direct, e, c) = run(d, &q);
    assert_eq!(c, 0, "{e}");
    assert!(direct.contains("\"count\":3") && direct.contains("\"next_offset\":3"));

    // Capabilities advertise the kind and the page bounds.
    let caps = Command::new(cave_bin())
        .args(["capabilities", "--json"])
        .output()
        .unwrap();
    let cj = String::from_utf8_lossy(&caps.stdout).into_owned();
    let v = parse(&cj);
    let search = v
        .get("queries")
        .unwrap()
        .as_arr()
        .unwrap()
        .iter()
        .find(|x| x.get("name").and_then(|n| n.as_str()) == Some("search"))
        .unwrap();
    let ps = search.get("prefix_search").expect("prefix_search");
    assert_eq!(
        ps.get("kind").and_then(|k| k.as_str()),
        Some("api-symbol-prefix-search")
    );
    assert_eq!(num(ps, "default_limit"), 50);
    assert_eq!(num(ps, "max_limit"), 200);

    if !have_cc() {
        eprintln!("skipping Quarry comparison: no C compiler available");
        return;
    }
    let quarry = d.join("quarry");
    let o = Command::new(cave_bin())
        .arg("build")
        .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../quarry/quarry.cave"))
        .arg("-o")
        .arg(&quarry)
        .output()
        .expect("build quarry");
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let qrun = |args: &[&str]| {
        let o = Command::new(&quarry)
            .arg("search")
            .arg("--compiler")
            .arg(cave_bin())
            .args(args)
            .current_dir(d)
            .output()
            .expect("quarry search");
        (
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
            o.status.code().unwrap_or(-1),
        )
    };
    let (qo, qe, qc) = qrun(&q);
    assert_eq!(qc, 0, "{qe}");
    assert_eq!(qo, direct, "Quarry and Cave return the same JSON");
    let bad = [
        "--index",
        "api.index.json",
        "--symbol-prefix",
        "g",
        "--limit",
        "0",
    ];
    let (co, ce, cc) = run(d, &bad);
    let (qo, qe, qc) = qrun(&bad);
    assert_eq!((cc, qc), (2, 2));
    assert!(co.is_empty() && qo.is_empty());
    assert!(
        qe.contains("between 1 and 200") && ce.contains("between 1 and 200"),
        "{qe}"
    );
    // `--compiler` as a spaced prefix value: Quarry consumes it, so direct Cave must
    // reject it too rather than search for the literal; both are usage errors.
    let reserved = ["--index", "api.index.json", "--symbol-prefix", "--compiler"];
    let (co, ce, cc) = run(d, &reserved);
    let (qo, qe, qc) = qrun(&reserved);
    assert_eq!((cc, qc), (2, 2), "cave: {ce} / quarry: {qe}");
    assert!(co.is_empty() && qo.is_empty() && !ce.is_empty() && !qe.is_empty());
    // The equals form passes the literal through both front ends identically.
    let literal = ["--index", "api.index.json", "--symbol-prefix=--compiler"];
    let (co, ce, cc) = run(d, &literal);
    let (qo, qe, qc) = qrun(&literal);
    assert_eq!((cc, qc), (0, 0), "cave: {ce} / quarry: {qe}");
    assert_eq!(co, qo);
}

#[test]
fn installed_package_discovery_example() {
    if !Command::new("python3")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        eprintln!("skipping discovery example: python3 unavailable");
        return;
    }
    let s = Scratch::new("discovery-example");
    let d = &s.dir;
    fixture(d);
    let script = include_str!("../../../examples/package-discovery/discover.py");
    std::fs::write(d.join("discover.py"), script).unwrap();
    let run_example = |package: &str| {
        Command::new("python3")
            .current_dir(d)
            .args([
                "discover.py",
                cave_bin(),
                "api.index.json",
                "app/main.cave",
                "src-alpha",
                package,
            ])
            .output()
            .expect("run discovery example")
    };
    let found = run_example("alpha");
    assert!(
        found.status.success(),
        "{}",
        String::from_utf8_lossy(&found.stderr)
    );
    let result = parse(std::str::from_utf8(&found.stdout).unwrap());
    assert_eq!(result.get("module").and_then(|v| v.as_str()), Some("alpha"));
    assert!(result
        .get("functions")
        .unwrap()
        .as_arr()
        .unwrap()
        .iter()
        .any(|f| f.get("signature").and_then(|v| v.as_str()) == Some("fn get(n: i32) -> i32")));
    let missing = run_example("missing");
    assert_eq!(missing.status.code(), Some(1));
    assert!(missing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("package not found in index"));
    let empty = run_example("");
    assert_eq!(empty.status.code(), Some(2));
    assert!(empty.stdout.is_empty());
    std::fs::write(d.join("broken.json"), "not json").unwrap();
    let bad_index = Command::new("python3")
        .current_dir(d)
        .args([
            "discover.py",
            cave_bin(),
            "broken.json",
            "app/main.cave",
            "src-alpha",
            "alpha",
        ])
        .output()
        .unwrap();
    assert_eq!(bad_index.status.code(), Some(2));
    assert!(bad_index.stdout.is_empty());
    assert!(String::from_utf8_lossy(&bad_index.stderr).contains("discovery failed"));
    let unresolved = run_example("beta");
    assert_eq!(unresolved.status.code(), Some(1));
    assert!(unresolved.stdout.is_empty());
    // An indexed symbol is not proof that the current source still exports it.
    std::fs::write(d.join("src-alpha/alpha.cave"), "pub fn other() {}\n").unwrap();
    let stale = Command::new("python3")
        .current_dir(d)
        .args([
            "discover.py",
            cave_bin(),
            "api.index.json",
            "app/main.cave",
            "src-alpha",
            "alpha",
            "get",
        ])
        .output()
        .unwrap();
    assert_eq!(stale.status.code(), Some(1));
    assert!(stale.stdout.is_empty());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("inspection did not resolve"));
}

#[test]
fn application_api_discovery_from_real_sources() {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("skipping discovery example: python3 unavailable");
        return;
    }
    let s = Scratch::new("application-apis");
    let d = &s.dir;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::write(d.join("main.cave"), "fn main() -> i32 { return 0 }\n").unwrap();
    std::fs::write(
        d.join("discover.py"),
        include_str!("../../../examples/package-discovery/discover.py"),
    )
    .unwrap();
    let packages = [
        ("granite", root.join("packages/granite/src")),
        ("quartz", root.join("packages/quartz/src")),
        ("sqlite", root.join("std")),
    ];
    for (package, source) in &packages {
        let out = Command::new(cave_bin())
            .current_dir(d)
            .args(["analyze", "main.cave", "--dep"])
            .arg(format!("{}={}", package, source.display()))
            .args(["--export", package])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(matches!(
            parse(std::str::from_utf8(&out.stdout).unwrap()).get("resolved"),
            Some(json::Json::Bool(true))
        ));
        std::fs::write(d.join(format!("{package}.json")), out.stdout).unwrap();
    }
    let (index, err, code) = run(
        d,
        &[
            "--build-index",
            "granite.json",
            "quartz.json",
            "sqlite.json",
        ],
    );
    assert_eq!(code, 0, "{err}");
    std::fs::write(d.join("index.json"), index).unwrap();
    for (package, symbol, signature) in [
        ("granite", "listen", "fn listen(port: i32) -> i32"),
        (
            "quartz",
            "append_html_text",
            "fn append_html_text(out: &mut bytes, text: &str)",
        ),
        (
            "sqlite",
            "prepare",
            "fn prepare(db: &Db, sql: &str) -> Result<Stmt, SqlError>",
        ),
    ] {
        let source = &packages.iter().find(|(p, _)| *p == package).unwrap().1;
        let query = |name: &str| {
            Command::new("python3")
                .current_dir(d)
                .args(["discover.py", cave_bin(), "index.json", "main.cave"])
                .arg(source)
                .args([package, name])
                .output()
                .unwrap()
        };
        let first = query(symbol);
        assert!(
            first.status.success(),
            "{}",
            String::from_utf8_lossy(&first.stderr)
        );
        assert_eq!(first.stdout, query(symbol).stdout);
        let value = parse(std::str::from_utf8(&first.stdout).unwrap());
        assert_eq!(
            value.get("signature").and_then(|v| v.as_str()),
            Some(signature)
        );
        assert_eq!(
            value.get("query").and_then(|v| v.as_str()),
            Some(format!("{package}::{symbol}").as_str())
        );
        let missing = query("no_such_application_symbol");
        assert_eq!(missing.status.code(), Some(1));
        assert!(missing.stdout.is_empty());
        assert_eq!(
            missing.stderr,
            b"symbol not found in index: \"no_such_application_symbol\"\n"
        );
        let repeated = query("no_such_application_symbol");
        assert_eq!(repeated.status.code(), Some(1));
        assert!(repeated.stdout.is_empty());
        assert_eq!(missing.stderr, repeated.stderr);
    }
}

#[test]
fn starter_walkthrough_builds_index_in_isolated_fixture() {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("skipping discovery example: python3 unavailable");
        return;
    }
    let s = Scratch::new("starter-walkthrough");
    let d = &s.dir;
    std::fs::write(d.join("main.cave"), "fn main() -> i32 { return 0 }\n").unwrap();
    std::fs::write(
        d.join("discover.py"),
        include_str!("../../../examples/package-discovery/discover.py"),
    )
    .unwrap();
    std::fs::write(
        d.join("starter_walkthrough.py"),
        include_str!("../../../examples/package-discovery/starter_walkthrough.py"),
    )
    .unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    for package in ["granite", "quartz"] {
        std::fs::create_dir(d.join(package)).unwrap();
        std::fs::copy(
            root.join(format!("packages/{package}/src/{package}.cave")),
            d.join(format!("{package}/{package}.cave")),
        )
        .unwrap();
    }
    let run_walkthrough = || {
        Command::new("python3")
            .current_dir(d)
            .args([
                "starter_walkthrough.py",
                cave_bin(),
                "main.cave",
                "granite",
                "quartz",
            ])
            .output()
            .unwrap()
    };
    let first = run_walkthrough();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let output = std::str::from_utf8(&first.stdout).unwrap();
    let results: Vec<_> = output.lines().map(parse).collect();
    assert_eq!(results.len(), 5);
    for (result, expected) in results.iter().zip([
        "fn listen(port: i32) -> i32",
        "fn request_form(req: &Request, max_fields: i32, max_field_bytes: i32) -> FormResult",
        "fn form_required(f: &Form, name: &str) -> Result<str, i32>",
        "fn append_html_text(out: &mut bytes, text: &str)",
        "fn append_json_string(out: &mut bytes, text: &str)",
    ]) {
        assert_eq!(
            result.get("signature").and_then(|v| v.as_str()),
            Some(expected)
        );
    }
    assert_eq!(first.stdout, run_walkthrough().stdout);
    std::fs::write(
        d.join("quartz/quartz.cave"),
        "pub fn append_html_text(out: &mut bytes, text: &str) {}\n",
    )
    .unwrap();
    let missing = run_walkthrough();
    assert_eq!(missing.status.code(), Some(1));
    assert!(missing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("symbol not found in index"));
    std::fs::write(
        d.join("granite/granite.cave"),
        "pub fn listen(port: i64) -> i32 { return 0 }\n",
    )
    .unwrap();
    let changed = run_walkthrough();
    assert_eq!(changed.status.code(), Some(1));
    assert!(changed.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&changed.stderr).contains("unexpected signature: granite::listen")
    );
}

#[test]
fn substring_search_offline_paging_and_errors() {
    let s = Scratch::new("contains");
    let d = &s.dir;
    fixture(d);
    let (rev, e, c) = run(
        d,
        &[
            "--build-index",
            "gamma.api.json",
            "beta.api.json",
            "alpha.api.json",
        ],
    );
    assert_eq!(c, 0, "{e}");
    std::fs::write(d.join("rev.index.json"), rev).unwrap();
    let query = ["--index", "api.index.json", "--symbol-contains", "et"];
    let (out, e, c) = run(d, &query);
    assert_eq!(c, 0, "{e}");
    let v = parse(&out);
    assert_eq!(
        v.get("kind").unwrap().as_str(),
        Some("api-symbol-contains-search")
    );
    assert_eq!(
        v.get("query").unwrap().get("substring").unwrap().as_str(),
        Some("et")
    );
    assert_eq!(
        names(&v),
        [
            ("alpha", "Getter"),
            ("alpha", "get"),
            ("alpha", "get_all"),
            ("beta", "get"),
            ("beta", "get_or")
        ]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect::<Vec<_>>()
    );
    for h in v.get("results").unwrap().as_arr().unwrap() {
        for key in ["manifest", "source_fingerprint", "defined_at", "signature"] {
            assert!(h.get(key).is_some());
        }
    }
    assert_eq!(
        out,
        run(d, &["--index", "rev.index.json", "--symbol-contains", "et"]).0
    );
    assert_eq!(
        num(
            &parse(&run(d, &["--index", "api.index.json", "--symbol-prefix", "et"]).0),
            "total"
        ),
        0
    );
    assert_eq!(
        num(
            &parse(&run(d, &["--index", "api.index.json", "--symbol-contains", "ET"]).0),
            "total"
        ),
        0
    );
    let filtered = run(
        d,
        &[
            "--index",
            "api.index.json",
            "--symbol-contains",
            "et",
            "--package",
            "alpha",
            "--kind",
            "struct",
        ],
    );
    assert_eq!(
        names(&parse(&filtered.0)),
        vec![("alpha".into(), "Getter".into())]
    );
    let mut seen = Vec::new();
    let mut offset = 0;
    loop {
        let n = offset.to_string();
        let (o, e, c) = run(
            d,
            &[
                "--index",
                "api.index.json",
                "--symbol-contains",
                "ulk_",
                "--limit",
                "200",
                "--offset",
                &n,
            ],
        );
        assert_eq!(c, 0, "{e}");
        let v = parse(&o);
        assert_eq!(num(&v, "total"), 205);
        seen.extend(names(&v));
        match v.get("next_offset").unwrap() {
            json::Json::Null => break,
            x => offset = x.as_exact_u64().unwrap(),
        }
    }
    assert_eq!(seen.len(), 205);
    let past = run(
        d,
        &[
            "--index",
            "api.index.json",
            "--symbol-contains",
            "ulk_",
            "--offset",
            "18446744073709551615",
        ],
    );
    assert_eq!(num(&parse(&past.0), "count"), 0);
    for args in [
        vec!["--symbol-contains", ""],
        vec!["--symbol-contains"],
        vec!["--symbol-contains", "--limit"],
        vec!["--symbol-contains", "x", "--symbol-contains", "y"],
        vec!["--symbol-contains", "x", "--symbol-prefix", "y"],
        vec!["--symbol-contains", "x", "--symbol", "y"],
        vec!["--symbol-contains", "x", "--limit", "201"],
        vec!["--symbol-contains", "x", "--limit", "-1"],
        vec!["--symbol-contains", "x", "--offset", "18446744073709551616"],
        vec!["--symbol-contains", "x", "--kind", "bad"],
        vec!["--symbol-contains", "x", "--package", ""],
        vec!["--symbol-contains", "x", "--json", "--json"],
    ] {
        let mut a = vec!["--index", "api.index.json"];
        a.extend(args);
        let (o, e, c) = run(d, &a);
        assert_eq!(c, 2, "{a:?}: {e}");
        assert!(o.is_empty() && !e.is_empty());
    }
    std::fs::write(d.join("bad.json"), "{}").unwrap();
    let (o, e, c) = run(d, &["--index", "bad.json", "--symbol-contains", "et"]);
    assert_eq!(c, 2);
    assert!(o.is_empty() && !e.is_empty());
    assert_eq!(
        run(
            d,
            &["--index", "api.index.json", "--symbol-contains=--compiler"]
        )
        .2,
        0
    );
    for p in ["alpha", "beta", "gamma"] {
        std::fs::remove_file(d.join(format!("{p}.api.json"))).unwrap();
        std::fs::remove_dir_all(d.join(format!("src-{p}"))).unwrap();
    }
    assert_eq!(run(d, &query).0, out);
    if have_cc() {
        let quarry = d.join("quarry");
        let build = Command::new(cave_bin())
            .arg("build")
            .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../quarry/quarry.cave"))
            .arg("-o")
            .arg(&quarry)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let q = Command::new(quarry)
            .args(["search", "--compiler", cave_bin()])
            .args(query)
            .current_dir(d)
            .output()
            .unwrap();
        assert!(q.status.success(), "{}", String::from_utf8_lossy(&q.stderr));
        assert_eq!(q.stdout, out.as_bytes());
    }
}
