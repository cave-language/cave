//! Native integration tests for the owned SQLite TEXT/BLOB column readers
//! (`std/sqlite.cave` + `std/sqlite_shim.c`, ADR 0048).
//!
//! A dedicated test target (not `e2e.rs`) so this slice does not overlap other
//! work on the shared driver tests. Every program is built by the shipped `cave`
//! driver through the normal native path (generated C + shim, `-lsqlite3` only
//! because the program uses `sqlite`). Gated on a C compiler and a linkable
//! libsqlite3; each test skips cleanly when they are absent. The fault-injection
//! test additionally probes that SQLite enforces `sqlite3_hard_heap_limit64` and
//! skips (only itself) when it does not.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn cave_bin() -> &'static str {
    env!("CARGO_BIN_EXE_cave")
}

fn cc() -> String {
    std::env::var("CC").unwrap_or_else(|_| "cc".to_string())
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
            std::env::temp_dir().join(format!("cave-sqlcol-{tag}-{}-{n}", std::process::id()));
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

/// Compile and run a small C program against libsqlite3; `Some(exit code)` if it
/// built, `None` if it did not.
fn run_c_probe(tag: &str, src: &str) -> Option<i32> {
    let s = Scratch::new(tag);
    let c = s.write("p.c", src);
    let exe = s.dir.join("p");
    let built = Command::new(cc())
        .arg(&c)
        .arg("-lsqlite3")
        .arg("-o")
        .arg(&exe)
        .output()
        .ok()?;
    if !built.status.success() {
        return None;
    }
    Command::new(&exe).output().ok()?.status.code()
}

fn have_sqlite() -> bool {
    run_c_probe(
        "probe",
        "#include <sqlite3.h>\nint main(void){sqlite3*db=0;int rc=sqlite3_open(\":memory:\",&db);sqlite3_close(db);return rc;}\n",
    ) == Some(0)
}

/// Whether this libsqlite3 enforces a hard heap limit (needs memory statistics,
/// SQLITE_DEFAULT_MEMSTATUS). Probed on its own so builds without enforcement
/// still run every ordinary test.
fn have_heap_limit() -> bool {
    run_c_probe(
        "heapprobe",
        "#include <sqlite3.h>\n\
         int main(void){\n\
           sqlite3*db=0; if(sqlite3_open(\":memory:\",&db)!=SQLITE_OK) return 2;\n\
           sqlite3_hard_heap_limit64(sqlite3_memory_used()+4096);\n\
           void*p=sqlite3_malloc(1<<20);\n\
           int enforced = (p==0);\n\
           sqlite3_free(p); sqlite3_hard_heap_limit64(0); sqlite3_close(db);\n\
           return enforced ? 0 : 1;\n\
         }\n",
    ) == Some(0)
}

/// Build `src` with the shipped driver (`cave build`), with extra `--link` inputs.
fn cave_build(s: &Scratch, src: &str, links: &[&Path]) -> PathBuf {
    let prog = s.write("prog.cave", src);
    let exe = s.dir.join("prog");
    let mut cmd = Command::new(cave_bin());
    cmd.arg("build").arg(&prog).arg("-o").arg(&exe);
    for l in links {
        cmd.arg("--link").arg(l);
    }
    let out = cmd.output().expect("spawn cave");
    assert!(
        out.status.success(),
        "cave build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}

/// Emit the C for `src` (program + appended shims).
fn cave_emit_c(s: &Scratch, src: &str) -> PathBuf {
    let prog = s.write("prog.cave", src);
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
        "cave --emit-c failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    c
}

fn run(exe: &Path) -> Output {
    Command::new(exe).output().expect("run program")
}

fn assert_output(out: &Output, expected: &str, what: &str) {
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        expected,
        "{what}: stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0), "{what}: exit status");
}

#[test]
fn transaction_helpers_commit_rollback_and_report_invalid_transitions() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("transactions");
    let src = format!(
        r#"
{HELPERS}
fn main() -> i32 {{
    match open_mem() {{
        Err(e) => {{ print(ecode(e)) }}
        Ok(db) => {{
            print(run_sql(&db, "CREATE TABLE items (value INTEGER)"))
            print(sqlite::commit(&db))
            print(sqlite::rollback(&db))
            print(sqlite::begin_immediate(&db))
            print(sqlite::begin_immediate(&db))
            match prep(&db, "INSERT INTO items VALUES (?)") {{
                Err(e) => {{ print(ecode(e)) }}
                Ok(st) => {{
                    print(sqlite::bind_int(&st, 1, 42))
                    print(sqlite::step(&st))
                    print(sqlite::finalize(st))
                }}
            }}
            print(sqlite::commit(&db))
            print(sqlite::begin_immediate(&db))
            match prep(&db, "INSERT INTO items VALUES (?)") {{
                Err(e) => {{ print(ecode(e)) }}
                Ok(st) => {{
                    print(sqlite::bind_int(&st, 1, 99))
                    print(sqlite::step(&st))
                    print(sqlite::finalize(st))
                }}
            }}
            print(sqlite::rollback(&db))
            match prep(&db, "SELECT value FROM items ORDER BY value") {{
                Err(e) => {{ print(ecode(e)) }}
                Ok(st) => {{
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::step(&st))
                    print(sqlite::finalize(st))
                }}
            }}
            print(sqlite::close(db))
        }}
    }}
    return 0
}}
"#
    );
    let exe = cave_build(&s, &src, &[]);
    assert_output(
        &run(&exe),
        "0\n1\n1\n0\n1\n0\n101\n0\n0\n0\n0\n101\n0\n0\n100\n42\n101\n0\n0\n",
        "transaction helpers",
    );
}

// Shared Cave helpers: every result is printed as integers so the expected
// output is exact. Error codes print as their negation (`-21` = Sql(MISUSE));
// SQL NULL prints `-5555`; a value prints its length, then each byte.
const HELPERS: &str = r#"
use std::Option
use std::Result
use sqlite::SqlError
use sqlite::ColumnType
use sqlite::Db
use sqlite::Stmt

// SQL text must be a named `str` to be borrowed, so these take it by value.
fn open_mem() -> Result<Db, SqlError> {
    let path = ":memory:"
    return sqlite::open(&path)
}

fn prep(db: &Db, sql: str) -> Result<Stmt, SqlError> {
    return sqlite::prepare(db, &sql)
}

fn run_sql(db: &Db, sql: str) -> i32 {
    return sqlite::exec(db, &sql)
}

fn bind_s(st: &Stmt, idx: i32, v: str) -> i32 {
    return sqlite::bind_text(st, idx, &v)
}

fn ecode(e: SqlError) -> i32 {
    match e {
        InteriorNul => { return 0 - 999 }
        Open(c) => { return 0 - 1000 - c }
        Sql(c) => { return 0 - c }
    }
}

fn tcode(r: Result<ColumnType, SqlError>) -> i32 {
    match r {
        Err(e) => { return ecode(e) }
        Ok(t) => {
            match t {
                Integer => { return 1 }
                Real => { return 2 }
                Text => { return 3 }
                Blob => { return 4 }
                Null => { return 5 }
            }
        }
    }
}

fn null_code(r: Result<bool, SqlError>) -> i32 {
    match r {
        Err(e) => { return ecode(e) }
        Ok(v) => { if v { return 1 } else { return 0 } }
    }
}

fn print_bytes(b: &bytes) {
    let n = len(b)
    print(n)
    var i = 0
    while i < n {
        print(b[i] as i32)
        i = i + 1
    }
}

fn print_str(s: &str) {
    let n = len(s)
    print(n)
    var i = 0
    while i < n {
        print(s[i] as i32)
        i = i + 1
    }
}

// Print a text read; returns the owned copy (empty str when not Some).
fn show_text(r: Result<Option<str>, SqlError>) {
    match r {
        Err(e) => { print(ecode(e)) }
        Ok(o) => {
            match o {
                None => { print(0 - 5555) }
                Some(s) => { print_str(&s) }
            }
        }
    }
}

fn show_bytes(r: Result<Option<bytes>, SqlError>) {
    match r {
        Err(e) => { print(ecode(e)) }
        Ok(o) => {
            match o {
                None => { print(0 - 5555) }
                Some(b) => { print_bytes(&b) }
            }
        }
    }
}

// An error code from a text read, or 1 for Ok(Some), 0 for Ok(None).
fn text_code(r: Result<Option<str>, SqlError>) -> i32 {
    match r {
        Err(e) => { return ecode(e) }
        Ok(o) => {
            match o {
                None => { return 0 }
                Some(s) => { return 1 }
            }
        }
    }
}

fn bytes_code(r: Result<Option<bytes>, SqlError>) -> i32 {
    match r {
        Err(e) => { return ecode(e) }
        Ok(o) => {
            match o {
                None => { return 0 }
                Some(b) => { return 1 }
            }
        }
    }
}

// Unwrap a text read that must be Some (else an empty str and a marker line).
fn take_text(r: Result<Option<str>, SqlError>) -> str {
    match r {
        Err(e) => { print(0 - 7777) return "" }
        Ok(o) => {
            match o {
                None => { print(0 - 7777) return "" }
                Some(s) => { return s }
            }
        }
    }
}

fn take_bytes(r: Result<Option<bytes>, SqlError>) -> bytes {
    var empty: bytes = seq_new()
    match r {
        Err(e) => { print(0 - 7777) return empty }
        Ok(o) => {
            match o {
                None => { print(0 - 7777) return empty }
                Some(b) => { return b }
            }
        }
    }
}
"#;

// The ordinary (non-fault) program: storage classes, NULL, empties, UTF-8 with
// an embedded NUL, a BLOB with 0x00/0xff, negative cases, and copies kept
// across step/reset/finalize/close.
const ORDINARY: &str = r#"
// "h", NUL, "é" (c3 a9), "€" (e2 82 ac), "😀" (f0 9f 98 80) — 11 bytes.
fn mixed_text() -> str {
    var b: bytes = seq_new()
    push(b, 104)
    push(b, 0)
    push(b, 195)
    push(b, 169)
    push(b, 226)
    push(b, 130)
    push(b, 172)
    push(b, 240)
    push(b, 159)
    push(b, 152)
    push(b, 128)
    return to_str(b)
}

fn classes(db: &sqlite::Db) -> i32 {
    match prep(db, "SELECT 42, 1.5, 'hi', x'00ff', NULL") {
        Err(e) => { return 10 }
        Ok(st) => {
            // Width before stepping; no current row yet.
            print(sqlite::column_count(&st))          // 5
            print(tcode(sqlite::column_type(&st, 0))) // -21
            show_text(sqlite::column_text(&st, 2))    // -21
            show_bytes(sqlite::column_bytes(&st, 3))  // -21
            print(sqlite::step(&st))                  // 100
            // All five storage classes.
            print(tcode(sqlite::column_type(&st, 0))) // 1
            print(tcode(sqlite::column_type(&st, 1))) // 2
            print(tcode(sqlite::column_type(&st, 2))) // 3
            print(tcode(sqlite::column_type(&st, 3))) // 4
            print(tcode(sqlite::column_type(&st, 4))) // 5
            // Bounds: negative and past the end.
            print(tcode(sqlite::column_type(&st, 0 - 1))) // -25
            print(tcode(sqlite::column_type(&st, 5)))     // -25
            show_text(sqlite::column_text(&st, 0 - 1))    // -25
            show_text(sqlite::column_text(&st, 5))        // -25
            show_bytes(sqlite::column_bytes(&st, 0 - 1))  // -25
            show_bytes(sqlite::column_bytes(&st, 99))     // -25
            // Wrong storage classes (no coercion).
            show_text(sqlite::column_text(&st, 0))   // -20 (INTEGER)
            show_text(sqlite::column_text(&st, 1))   // -20 (REAL)
            show_text(sqlite::column_text(&st, 3))   // -20 (BLOB)
            show_bytes(sqlite::column_bytes(&st, 0)) // -20
            show_bytes(sqlite::column_bytes(&st, 1)) // -20
            show_bytes(sqlite::column_bytes(&st, 2)) // -20 (TEXT)
            // The classes are unchanged by those rejected reads.
            print(tcode(sqlite::column_type(&st, 2))) // 3
            print(tcode(sqlite::column_type(&st, 3))) // 4
            // Values and NULL.
            show_text(sqlite::column_text(&st, 2))   // 2 104 105
            show_bytes(sqlite::column_bytes(&st, 3)) // 2 0 255
            show_text(sqlite::column_text(&st, 4))   // -5555
            show_bytes(sqlite::column_bytes(&st, 4)) // -5555
            // The existing integer reader is unchanged.
            print(sqlite::column_int(&st, 0) as i32) // 42
            // After SQLITE_DONE: no current row; width unchanged.
            print(sqlite::step(&st))                  // 101
            print(tcode(sqlite::column_type(&st, 0))) // -21
            show_text(sqlite::column_text(&st, 2))    // -21
            show_bytes(sqlite::column_bytes(&st, 3))  // -21
            print(sqlite::column_count(&st))          // 5
            // After reset: no current row until stepped again.
            print(sqlite::reset(&st))                 // 0
            print(tcode(sqlite::column_type(&st, 2))) // -21
            show_text(sqlite::column_text(&st, 2))    // -21
            print(sqlite::step(&st))                  // 100
            show_text(sqlite::column_text(&st, 2))    // 2 104 105
            print(sqlite::finalize(st))               // 0
        }
    }
    // A statement with no result columns.
    match prep(db, "CREATE TABLE w(x)") {
        Err(e) => { return 11 }
        Ok(st) => {
            print(sqlite::column_count(&st))          // 0
            print(tcode(sqlite::column_type(&st, 0))) // -25
            print(sqlite::finalize(st))               // 0
        }
    }
    // Invalid UTF-8 stored as TEXT is rejected by column_text (Sql(20)) though its
    // class is TEXT; empty values from SQL literals are Some with length 0.
    match prep(db, "SELECT CAST(x'ff41' AS TEXT), '', x'', zeroblob(0)") {
        Err(e) => { return 12 }
        Ok(st) => {
            print(sqlite::step(&st))                  // 100
            print(tcode(sqlite::column_type(&st, 0))) // 3
            show_text(sqlite::column_text(&st, 0))    // -20
            show_text(sqlite::column_text(&st, 1))    // 0
            show_bytes(sqlite::column_bytes(&st, 2))  // 0
            show_bytes(sqlite::column_bytes(&st, 3))  // 0
            print(sqlite::finalize(st))               // 0
        }
    }
    return 0
}

fn main() -> i32 {
    var kept_text: str = ""
    var kept_mixed: str = ""
    var kept_empty_text: str = "x"
    var kept_blob: bytes = seq_new()
    var kept_empty_blob: bytes = seq_new()
    var kept_after_reset: str = ""
    match open_mem() {
        Err(e) => { return 1 }
        Ok(db) => {
            let c = classes(&db)
            if c != 0 {
                return c
            }
            print(run_sql(&db, "CREATE TABLE t(id INTEGER, s TEXT, b BLOB)")) // 0
            match prep(&db, "INSERT INTO t VALUES(?, ?, CASE ? WHEN 1 THEN x'00ff7f8000' WHEN 2 THEN x'' ELSE NULL END)") {
                Err(e) => { return 20 }
                Ok(ins) => {
                    // Row 1: ordinary text + a BLOB with 0x00 and 0xff.
                    sqlite::bind_int(&ins, 1, 1)
                    bind_s(&ins, 2, "hello, world")
                    sqlite::bind_int(&ins, 3, 1)
                    print(sqlite::step(&ins)) // 101
                    sqlite::reset(&ins)
                    // Row 2: multibyte UTF-8 with an embedded NUL + an empty BLOB.
                    let m = mixed_text()
                    sqlite::bind_int(&ins, 1, 2)
                    sqlite::bind_text(&ins, 2, &m)
                    sqlite::bind_int(&ins, 3, 2)
                    print(sqlite::step(&ins)) // 101
                    sqlite::reset(&ins)
                    print(sqlite::finalize(ins)) // 0
                }
            }
            // Row 3: empty TEXT + NULL BLOB. The empty TEXT comes from an SQL
            // literal: the existing `bind_text` passes an empty buffer as
            // (NULL, 0), which SQLite binds as NULL (pre-existing, out of scope).
            print(run_sql(&db, "INSERT INTO t VALUES(3, '', NULL)")) // 0
            match prep(&db, "SELECT id, s, b FROM t ORDER BY id") {
                Err(e) => { return 21 }
                Ok(q) => {
                    print(sqlite::column_count(&q)) // 3
                    print(sqlite::step(&q))         // 100
                    print(sqlite::column_int(&q, 0) as i32) // 1
                    kept_text = take_text(sqlite::column_text(&q, 1))
                    kept_blob = take_bytes(sqlite::column_bytes(&q, 2))
                    print(sqlite::step(&q))         // 100 (row 1's copies must survive)
                    print(sqlite::column_int(&q, 0) as i32) // 2
                    kept_mixed = take_text(sqlite::column_text(&q, 1))
                    kept_empty_blob = take_bytes(sqlite::column_bytes(&q, 2))
                    print(sqlite::step(&q))         // 100
                    print(sqlite::column_int(&q, 0) as i32) // 3
                    kept_empty_text = take_text(sqlite::column_text(&q, 1))
                    print(tcode(sqlite::column_type(&q, 2))) // 5
                    show_bytes(sqlite::column_bytes(&q, 2))  // -5555
                    print(sqlite::step(&q))         // 101
                    print(sqlite::reset(&q))        // 0
                    print(sqlite::step(&q))         // 100
                    kept_after_reset = take_text(sqlite::column_text(&q, 1))
                    print(sqlite::reset(&q))        // 0 (copy survives reset)
                    print(sqlite::finalize(q))      // 0 (copies survive finalize)
                }
            }
            print(sqlite::close(db)) // 0 (copies survive close)
        }
    }
    // Every copy, compared byte for byte after the database is gone.
    print_str(&kept_text)
    print_bytes(&kept_blob)
    print_str(&kept_mixed)
    print_bytes(&kept_empty_blob)
    print_str(&kept_empty_text)
    print_str(&kept_after_reset)
    return 0
}
"#;

fn ordinary_expected() -> String {
    let mut v: Vec<String> = Vec::new();
    let mut p = |s: &str| {
        for t in s.split_whitespace() {
            v.push(t.to_string());
        }
    };
    // classes(): before the first step.
    p("5 -21 -21 -21 100");
    // five storage classes, bounds, wrong classes, classes unchanged.
    p("1 2 3 4 5  -25 -25 -25 -25 -25 -25  -20 -20 -20 -20 -20 -20  3 4");
    // values + NULL + existing integer reader.
    p("2 104 105  2 0 255  -5555 -5555  42");
    // after DONE, after reset, re-step, finalize.
    p("101 -21 -21 -21 5  0 -21 -21 100 2 104 105 0");
    // no-result statement.
    p("0 -25 0");
    // invalid UTF-8 + empties.
    p("100 3 -20 0 0 0 0");
    // table round trip.
    p("0 101 101 0 0  3 100 1 100 2 100 3 5 -5555 101 0 100 0 0 0");
    // kept copies.
    let hello: Vec<String> = "hello, world".bytes().map(|b| b.to_string()).collect();
    p(&format!("12 {}", hello.join(" ")));
    p("5 0 255 127 128 0");
    p("11 104 0 195 169 226 130 172 240 159 152 128");
    p("0 0 12");
    p(&hello.join(" "));
    let mut s = v.join("\n");
    s.push('\n');
    s
}

fn full_ordinary() -> String {
    format!("{HELPERS}\n{ORDINARY}")
}

#[test]
fn text_and_blob_columns_round_trip_and_reject_invalid_reads() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("ordinary");
    let exe = cave_build(&s, &full_ordinary(), &[]);
    assert_output(&run(&exe), &ordinary_expected(), "ordinary program");
}

// The emitted program (generated C + the SQLite shim) under ASan + UBSan with
// leak detection: every owned copy and every shim statement record is freed.
#[test]
fn text_and_blob_columns_sanitizer_clean() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("san");
    let c = cave_emit_c(&s, &full_ordinary());
    let exe = s.dir.join("prog_san");
    let compiled = Command::new(cc())
        .args(["-std=c11", "-fsanitize=address,undefined", "-g"])
        .arg(&c)
        .arg("-lsqlite3")
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("spawn cc");
    if !compiled.status.success() {
        eprintln!(
            "skipping: sanitizer runtime unavailable:\n{}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        return;
    }
    let out = Command::new(&exe)
        .env(
            "ASAN_OPTIONS",
            "detect_leaks=1:abort_on_error=0:exitcode=86",
        )
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .output()
        .expect("run sanitized");
    assert_output(&out, &ordinary_expected(), "sanitized ordinary program");
}

// ADR 0201: `bind_f64` stores REAL and keeps every value but NaN, which
// SQLite stores as NULL; `column_f64` reads REAL exactly and converts other
// storage classes by SQLite's rules (INTEGER widens, numeric TEXT parses,
// NULL and non-numeric TEXT are 0.0). Also clean under ASan/UBSan.
const F64_ROUND_TRIP: &str = r#"fn main() -> i32 {
    let mem = ":memory:"
    let ddl = "CREATE TABLE t (k INTEGER, v)"
    let ins = "INSERT INTO t (k, v) VALUES (?, ?)"
    let other = "INSERT INTO t (k, v) VALUES (10, 7), (11, '2.25'), (12, NULL), (13, 'abc'), (14, '1.5abc')"
    let sel = "SELECT v, typeof(v) FROM t ORDER BY k"
    match sqlite::open(&mem) {
        Ok(db) => {
            if sqlite::exec(&db, &ddl) != sqlite::ok() { return 100 }
            match sqlite::prepare(&db, &ins) {
                Ok(st) => {
                    var vals: [f64] = seq_new()
                    let z = 0.0
                    push(vals, 1.5)
                    push(vals, -0.0)
                    push(vals, 1.0e300)
                    push(vals, 4.9e-324)
                    push(vals, z / z)
                    push(vals, 1.0 / z)
                    push(vals, 0.1 + 0.2)
                    var i = 0
                    while i < len(vals) {
                        if sqlite::bind_int(&st, 1, i as i64) != sqlite::ok() { return 101 }
                        if sqlite::bind_f64(&st, 2, vals[i]) != sqlite::ok() { return 102 }
                        if sqlite::step(&st) != sqlite::done() { return 103 }
                        if sqlite::reset(&st) != sqlite::ok() { return 104 }
                        i += 1
                    }
                    let f = sqlite::finalize(st)
                }
                Err(e) => { return 105 }
            }
            if sqlite::exec(&db, &other) != sqlite::ok() { return 106 }
            match sqlite::prepare(&db, &sel) {
                Ok(st) => {
                    while sqlite::step(&st) == sqlite::row() {
                        print(sqlite::column_f64(&st, 0))
                        match sqlite::column_text(&st, 1) {
                            Ok(t) => {
                                match t {
                                    Some(s) => { print(&s) }
                                    None => { print(-1) }
                                }
                            }
                            Err(e) => { return 107 }
                        }
                    }
                    let f = sqlite::finalize(st)
                }
                Err(e) => { return 108 }
            }
            let c = sqlite::close(db)
        }
        Err(e) => { return 109 }
    }
    return 0
}
"#;

const F64_EXPECTED: &str = "1.5\nreal\n-0.0\nreal\n1e+300\nreal\n5e-324\nreal\n0.0\nnull\n\
inf\nreal\n0.30000000000000004\nreal\n7.0\ninteger\n2.25\ntext\n0.0\nnull\n0.0\ntext\n1.5\ntext\n";

// Review W: a declared `REAL` column stores an integral value as an integer,
// so `-0.0` reads back as `0.0`; `NUMERIC` stores INTEGER 0; an untyped
// column keeps the sign. As ADR 0201 and `bind_f64`'s doc comment say.
const F64_TYPED: &str = r#"fn main() -> i32 {
    let mem = ":memory:"
    let ddl = "CREATE TABLE t (r REAL, n NUMERIC, a)"
    let ins = "INSERT INTO t (r, n, a) VALUES (?, ?, ?)"
    let sel = "SELECT r, typeof(r), n, typeof(n), a, typeof(a) FROM t"
    match sqlite::open(&mem) {
        Ok(db) => {
            if sqlite::exec(&db, &ddl) != sqlite::ok() { return 100 }
            match sqlite::prepare(&db, &ins) {
                Ok(st) => {
                    var i = 1
                    while i <= 3 {
                        if sqlite::bind_f64(&st, i, -0.0) != sqlite::ok() { return 101 }
                        i += 1
                    }
                    if sqlite::step(&st) != sqlite::done() { return 102 }
                    let f = sqlite::finalize(st)
                }
                Err(e) => { return 103 }
            }
            match sqlite::prepare(&db, &sel) {
                Ok(st) => {
                    if sqlite::step(&st) != sqlite::row() { return 104 }
                    var c = 0
                    while c < 6 {
                        print(sqlite::column_f64(&st, c))
                        match sqlite::column_text(&st, c + 1) {
                            Ok(t) => {
                                match t {
                                    Some(s) => { print(&s) }
                                    None => { return 105 }
                                }
                            }
                            Err(e) => { return 106 }
                        }
                        c += 2
                    }
                    let f = sqlite::finalize(st)
                }
                Err(e) => { return 107 }
            }
            let c = sqlite::close(db)
        }
        Err(e) => { return 108 }
    }
    return 0
}
"#;

#[test]
fn f64_negative_zero_in_typed_columns() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("f64-typed");
    let exe = cave_build(&s, F64_TYPED, &[]);
    assert_output(
        &run(&exe),
        "0.0\nreal\n0.0\ninteger\n-0.0\nreal\n",
        "-0.0 in typed columns",
    );
}

#[test]
fn f64_columns_round_trip() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("f64-cols");
    let exe = cave_build(&s, F64_ROUND_TRIP, &[]);
    assert_output(&run(&exe), F64_EXPECTED, "f64 columns");
    let c = cave_emit_c(&s, F64_ROUND_TRIP);
    let san = s.dir.join("prog_san");
    let compiled = Command::new(cc())
        .args(["-std=c11", "-fsanitize=address,undefined", "-g"])
        .arg(&c)
        .arg("-lsqlite3")
        .arg("-o")
        .arg(&san)
        .output()
        .expect("spawn cc");
    if !compiled.status.success() {
        eprintln!("skipping sanitizer run: sanitizer runtime unavailable");
        return;
    }
    let out = Command::new(&san)
        .env(
            "ASAN_OPTIONS",
            "detect_leaks=1:abort_on_error=0:exitcode=86",
        )
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .output()
        .expect("run sanitized");
    assert_output(&out, F64_EXPECTED, "sanitized f64 columns");
}

// A Cave program that does not use `sqlite` links no libsqlite3 and carries no
// SQLite shim (opt-in linking, ADR 0048).
#[test]
fn plain_program_does_not_link_sqlite() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("plain");
    let src = "fn main() -> i32 {\n    print(7)\n    return 0\n}\n";
    let c = cave_emit_c(&s, src);
    let text = std::fs::read_to_string(&c).unwrap();
    assert!(!text.contains("sqlite3"), "plain program carries SQLite C");
    let exe = cave_build(&s, src, &[]);
    assert_output(&run(&exe), "7\n", "plain program");
    if let Ok(o) = Command::new("readelf").arg("-d").arg(&exe).output() {
        if o.status.success() {
            let d = String::from_utf8_lossy(&o.stdout);
            assert!(
                !d.contains("libsqlite3"),
                "plain program NEEDs libsqlite3:\n{d}"
            );
        }
    }
    // Contrast: the SQLite program does carry the shim.
    let s2 = Scratch::new("plain-contrast");
    let c2 = cave_emit_c(&s2, &full_ordinary());
    assert!(std::fs::read_to_string(&c2)
        .unwrap()
        .contains("cave_sqlite_column_text"));
}

// --- fault injection ---------------------------------------------------------

// Test-only C helpers linked into the fault process (never part of std):
// * `cave_test_heap_headroom` caps SQLite's heap at current usage plus `extra`
//   bytes, or lifts the cap when `extra < 0`.
// * A nonempty zeroblob must reach the column reader UNEXPANDED for its
//   materialization to fail there. On the probed SQLite, `zeroblob(N)` in SQL is
//   expanded during `step`, but a bound zeroblob is not — and BLOB binding is
//   not part of the Cave API (out of scope). So the fixture captures each new
//   connection via `sqlite3_auto_extension` and binds the zeroblob onto the
//   statement whose SQL text is exactly `FAULT_SQL`, using only public SQLite
//   APIs and without touching the binding's opaque handles.
const FAULT_FIXTURE_C: &str = r#"
#include <sqlite3.h>
#include <stdint.h>
#include <string.h>
static sqlite3 *cave_test_db;
static int cave_test_capture(sqlite3 *db, char **err, const sqlite3_api_routines *api) {
    (void)err;
    (void)api;
    cave_test_db = db;
    return SQLITE_OK;
}
int64_t cave_test_heap_headroom(int64_t extra) {
    if (extra < 0) {
        return (int64_t)sqlite3_hard_heap_limit64(0);
    }
    return (int64_t)sqlite3_hard_heap_limit64(sqlite3_memory_used() + extra);
}
int32_t cave_test_capture_connections(void) {
    return (int32_t)sqlite3_auto_extension((void (*)(void))cave_test_capture);
}
void cave_test_release(void) {
    sqlite3_reset_auto_extension();
}
int32_t cave_test_bind_zeroblob(int32_t idx, int64_t n) {
    for (sqlite3_stmt *st = sqlite3_next_stmt(cave_test_db, 0); st; st = sqlite3_next_stmt(cave_test_db, st)) {
        const char *sql = sqlite3_sql(st);
        if (sql && strcmp(sql, "SELECT ?, 7") == 0) {
            return (int32_t)sqlite3_bind_zeroblob64(st, (int)idx, (sqlite3_uint64)n);
        }
    }
    return -1;
}
"#;

const FAULT: &str = r#"
extern "C" fn cave_test_heap_headroom(extra: i64) -> i64
extern "C" fn cave_test_capture_connections() -> i32
extern "C" fn cave_test_release()
extern "C" fn cave_test_bind_zeroblob(idx: i32, n: i64) -> i32

fn all_zero(b: &bytes) -> bool {
    let n = len(b)
    var i = 0
    while i < n {
        if b[i] != 0 {
            return false
        }
        i = i + 1
    }
    return true
}

fn all_a(s: &str) -> bool {
    let n = len(s)
    var i = 0
    while i < n {
        if s[i] != 97 {
            return false
        }
        i = i + 1
    }
    return true
}

// BLOB: a nonempty zeroblob fails to materialize; SQLite drops the value to NULL.
fn blob_case() -> i32 {
    match open_mem() {
        Err(e) => { return 1 }
        Ok(db) => {
            match prep(&db, "SELECT x''") {
                Err(e) => { return 2 }
                Ok(a) => {
                    // A bound (deferred) zeroblob: see FAULT_FIXTURE_C.
                    match prep(&db, "SELECT ?, 7") {
                        Err(e) => { return 3 }
                        Ok(b) => {
                            print(cave_test_bind_zeroblob(1, 1000000)) // 0
                            match prep(&db, "SELECT 1") {
                                Err(e) => { return 4 }
                                Ok(c) => {
                                    print(sqlite::step(&a)) // 100
                                    print(sqlite::step(&b)) // 100
                                    cave_test_heap_headroom(4096)
                                    // A fresh allocation failure.
                                    print(bytes_code(sqlite::column_bytes(&b, 0))) // -7
                                    cave_test_heap_headroom(0 - 1)
                                    // The connection error is now a stale NOMEM; a valid
                                    // empty BLOB on another statement is still Some(len 0).
                                    show_bytes(sqlite::column_bytes(&a, 0)) // 0
                                    // The failed row stays rejected — never SQL NULL.
                                    print(bytes_code(sqlite::column_bytes(&b, 0))) // -7
                                    print(tcode(sqlite::column_type(&b, 0)))       // -7
                                    print(null_code(sqlite::column_is_null(&b, 0))) // -7
                                    print(text_code(sqlite::column_text(&b, 0)))   // -7
                                    // Activity on another statement overwrites the
                                    // connection error; the failure still holds.
                                    print(sqlite::step(&c))                        // 100
                                    print(sqlite::column_int(&c, 0) as i32)        // 1
                                    print(bytes_code(sqlite::column_bytes(&b, 0))) // -7
                                    print(tcode(sqlite::column_type(&b, 0)))       // -7
                                    // step is refused until explicit recovery.
                                    print(sqlite::step(&b))                        // 7
                                    let rr = sqlite::reset(&b)
                                    if rr == 0 || rr == 7 {
                                        print(1)
                                    } else {
                                        print(rr)
                                    }
                                    // Recovered: the row re-materializes in full.
                                    print(sqlite::step(&b))                  // 100
                                    print(tcode(sqlite::column_type(&b, 0))) // 4
                                    let z = take_bytes(sqlite::column_bytes(&b, 0))
                                    print(len(z))                            // 1000000
                                    if all_zero(&z) { print(1) } else { print(0) }
                                    print(sqlite::column_int(&b, 1) as i32)  // 7
                                    sqlite::finalize(c)
                                }
                            }
                            sqlite::finalize(b)
                        }
                    }
                    sqlite::finalize(a)
                }
            }
            print(sqlite::close(db)) // 0
        }
    }
    return 0
}

// TEXT: in a UTF-16 database, reading TEXT as UTF-8 must convert (allocate).
fn text_case() -> i32 {
    var big: bytes = seq_new()
    var i = 0
    while i < 200000 {
        push(big, 97)
        i = i + 1
    }
    let bigs = to_str(big)
    match open_mem() {
        Err(e) => { return 11 }
        Ok(db) => {
            print(run_sql(&db, "PRAGMA encoding = 'UTF-16le'"))   // 0
            print(run_sql(&db, "CREATE TABLE t(s TEXT)"))         // 0
            match prep(&db, "INSERT INTO t VALUES(?)") {
                Err(e) => { return 12 }
                Ok(ins) => {
                    sqlite::bind_text(&ins, 1, &bigs)
                    print(sqlite::step(&ins)) // 101
                    sqlite::finalize(ins)
                }
            }
            match prep(&db, "SELECT s FROM t") {
                Err(e) => { return 13 }
                Ok(q) => {
                    match prep(&db, "SELECT 2") {
                        Err(e) => { return 14 }
                        Ok(other) => {
                            print(sqlite::step(&q)) // 100
                            cave_test_heap_headroom(4096)
                            print(text_code(sqlite::column_text(&q, 0))) // -7
                            cave_test_heap_headroom(0 - 1)
                            print(text_code(sqlite::column_text(&q, 0))) // -7
                            print(tcode(sqlite::column_type(&q, 0)))     // -7
                            print(sqlite::step(&other))                  // 100
                            print(text_code(sqlite::column_text(&q, 0))) // -7
                            let rr = sqlite::reset(&q)
                            if rr == 0 || rr == 7 {
                                print(1)
                            } else {
                                print(rr)
                            }
                            print(sqlite::step(&q))                      // 100
                            let t = take_text(sqlite::column_text(&q, 0))
                            print(len(t))                                // 200000
                            if all_a(&t) { print(1) } else { print(0) }
                            sqlite::finalize(other)
                        }
                    }
                    sqlite::finalize(q)
                }
            }
            print(sqlite::close(db)) // 0
        }
    }
    return 0
}

fn main() -> i32 {
    print(cave_test_capture_connections()) // 0
    let b = blob_case()
    if b != 0 {
        return b
    }
    let t = text_case()
    cave_test_release()
    return t
}
"#;

const FAULT_EXPECTED: &str =
    "0\n0\n100\n100\n-7\n0\n-7\n-7\n-7\n-7\n100\n1\n-7\n-7\n7\n1\n100\n4\n1000000\n1\n7\n0\n\
0\n0\n101\n100\n-7\n-7\n-7\n100\n-7\n1\n100\n200000\n1\n0\n";

fn fault_source() -> String {
    format!("{HELPERS}\n{FAULT}")
}

// Isolated fault-injection process: forced TEXT-conversion and nonempty-zeroblob
// materialization failures, a valid empty BLOB under a stale connection error,
// another statement's activity in between, and recovery by `reset`.
#[test]
fn allocation_failures_are_reported_and_never_read_as_null() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    if !have_heap_limit() {
        eprintln!(
            "skipping fault injection: this libsqlite3 does not enforce sqlite3_hard_heap_limit64"
        );
        return;
    }
    let s = Scratch::new("fault");
    let fixture = s.write("fault_fixture.c", FAULT_FIXTURE_C);
    let exe = cave_build(&s, &fault_source(), &[&fixture]);
    assert_output(&run(&exe), FAULT_EXPECTED, "fault-injection program");
}

// The legacy `column_int` has no error channel, so on a lost row it must be a
// runtime error — never a value SQLite may have discarded. This program loses
// the BLOB column of `SELECT ?, 7`, steps ANOTHER statement on the same
// connection (overwriting the connection error with SQLITE_ROW), then reads
// column `{COL}` of the lost row with `column_int` (or `column_f64`, ADR
// 0201: `{READ}`). Without the guard SQLite returns 0 (lost column) / 7
// (neighbor); with it the process traps.
const FAULT_INT: &str = r#"
extern "C" fn cave_test_heap_headroom(extra: i64) -> i64
extern "C" fn cave_test_capture_connections() -> i32
extern "C" fn cave_test_bind_zeroblob(idx: i32, n: i64) -> i32

fn main() -> i32 {
    print(cave_test_capture_connections()) // 0
    match open_mem() {
        Err(e) => { return 1 }
        Ok(db) => {
            match prep(&db, "SELECT ?, 7") {
                Err(e) => { return 2 }
                Ok(b) => {
                    print(cave_test_bind_zeroblob(1, 1000000)) // 0
                    match prep(&db, "SELECT 1") {
                        Err(e) => { return 3 }
                        Ok(c) => {
                            print(sqlite::step(&b)) // 100
                            cave_test_heap_headroom(4096)
                            print(bytes_code(sqlite::column_bytes(&b, 0))) // -7
                            cave_test_heap_headroom(0 - 1)
                            print(sqlite::step(&c))                 // 100
                            print(sqlite::column_int(&c, 0) as i32) // 1 (other stmt fine)
                            print(tcode(sqlite::column_type(&b, {COL}))) // -7
                            print({READ}) // must trap
                            print(999)
                            sqlite::finalize(c)
                        }
                    }
                    sqlite::finalize(b)
                }
            }
            sqlite::close(db)
        }
    }
    return 0
}
"#;

#[test]
fn column_int_rejects_a_lost_row() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    if !have_heap_limit() {
        eprintln!(
            "skipping fault injection: this libsqlite3 does not enforce sqlite3_hard_heap_limit64"
        );
        return;
    }
    // Column 0 is the lost BLOB itself; column 1 is its intact-looking neighbor.
    let readers = [
        ("column_int", "sqlite::column_int(&b, {COL}) as i32"),
        ("column_f64", "sqlite::column_f64(&b, {COL})"),
    ];
    for (name, read) in readers {
        for col in ["0", "1"] {
            let s = Scratch::new(&format!("fault-{name}{col}"));
            let fixture = s.write("fault_fixture.c", FAULT_FIXTURE_C);
            let prog = FAULT_INT.replace("{READ}", read).replace("{COL}", col);
            let src = format!("{HELPERS}\n{prog}");
            let exe = cave_build(&s, &src, &[&fixture]);
            let out = run(&exe);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(
                String::from_utf8_lossy(&out.stdout),
                "0\n0\n100\n-7\n100\n1\n-7\n",
                "{name} column {col}: no value may be read from the lost row; stderr:\n{stderr}"
            );
            assert_eq!(out.status.code(), Some(134), "{name} column {col}: exit");
            assert!(
                stderr.contains(&format!("cave: runtime error: sqlite {name} on a row lost")),
                "{name} column {col}: stderr:\n{stderr}"
            );
        }
    }
}

// The fault-injection program under ASan + UBSan with leak detection.
#[test]
fn nullable_column_predicate_checks_values_and_states() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("is-null");
    let src = format!(
        r#"{HELPERS}
fn main() -> i32 {{
    match open_mem() {{
        Err(e) => {{ return 1 }}
        Ok(db) => {{
            match prep(&db, "SELECT NULL, '', x'', 42, 1.5, 'x', x'01'") {{
                Err(e) => {{ return 2 }}
                Ok(st) => {{
                    print(null_code(sqlite::column_is_null(&st, 0)))
                    print(null_code(sqlite::column_is_null(&st, 0 - 1)))
                    print(sqlite::step(&st))
                    var i = 0
                    while i < 7 {{
                        print(null_code(sqlite::column_is_null(&st, i)))
                        i = i + 1
                    }}
                    print(null_code(sqlite::column_is_null(&st, 0 - 1)))
                    print(null_code(sqlite::column_is_null(&st, 7)))
                    print(sqlite::step(&st))
                    print(null_code(sqlite::column_is_null(&st, 0)))
                    print(sqlite::reset(&st))
                    print(null_code(sqlite::column_is_null(&st, 0)))
                    print(sqlite::finalize(st))
                }}
            }}
            print(sqlite::close(db))
        }}
    }}
    return 0
}}
"#
    );
    let exe = cave_build(&s, &src, &[]);
    assert_output(
        &run(&exe),
        "-21\n-25\n100\n1\n0\n0\n0\n0\n0\n0\n-25\n-25\n101\n-21\n0\n-21\n0\n0\n",
        "nullable predicate",
    );
}

#[test]
fn allocation_failures_sanitizer_clean() {
    if !have_sqlite() || !have_heap_limit() {
        eprintln!("skipping: need libsqlite3 with hard heap-limit enforcement");
        return;
    }
    let s = Scratch::new("fault-san");
    let c = cave_emit_c(&s, &fault_source());
    let fixture = s.write("fault_fixture.c", FAULT_FIXTURE_C);
    let exe = s.dir.join("prog_san");
    let compiled = Command::new(cc())
        .args(["-std=c11", "-fsanitize=address,undefined", "-g"])
        .arg(&c)
        .arg(&fixture)
        .arg("-lsqlite3")
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("spawn cc");
    if !compiled.status.success() {
        eprintln!("skipping: sanitizer runtime unavailable");
        return;
    }
    let out = Command::new(&exe)
        .env(
            "ASAN_OPTIONS",
            "detect_leaks=1:abort_on_error=0:exitcode=86",
        )
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .output()
        .expect("run sanitized");
    assert_output(&out, FAULT_EXPECTED, "sanitized fault-injection program");
}

// `sqlite::errmsg` (ADR 0151): SQLite's message for the last failed call,
// "not an error" after success; and clean under ASan + UBSan with leak
// detection.
const ERRMSG_PROGRAM: &str = r#"fn say(b: &bytes) {
    var out = std::clone_bytes(b)
    push(out, 10)
    let ok = fs::write_all(1, &out)
}

fn main() -> i32 {
    let mem = ":memory:"
    let bad = "SELECT * FROM missing_table"
    let ddl = "CREATE TABLE t (k INTEGER PRIMARY KEY)"
    let ins = "INSERT INTO t (k) VALUES (1)"
    match sqlite::open(&mem) {
        Ok(db) => {
            let m0 = sqlite::errmsg(&db)
            say(&m0)
            match sqlite::prepare(&db, &bad) {
                Ok(st) => { let f = sqlite::finalize(st) }
                Err(e) => {
                    let m = sqlite::errmsg(&db)
                    say(&m)
                }
            }
            if sqlite::exec(&db, &ddl) != sqlite::ok() { return 100 }
            if sqlite::exec(&db, &ins) != sqlite::ok() { return 101 }
            if sqlite::exec(&db, &ins) != sqlite::ok() {
                let m2 = sqlite::errmsg(&db)
                say(&m2)
            }
            let c = sqlite::close(db)
        }
        Err(e) => { return 102 }
    }
    return 0
}
"#;
const ERRMSG_EXPECTED: &str =
    "not an error\nno such table: missing_table\nUNIQUE constraint failed: t.k\n";

#[test]
fn errmsg_reports_the_last_failure() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("errmsg");
    let exe = cave_build(&s, ERRMSG_PROGRAM, &[]);
    assert_output(&run(&exe), ERRMSG_EXPECTED, "errmsg program");
}

#[test]
fn errmsg_sanitizer_clean() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("errmsg-san");
    let c = cave_emit_c(&s, ERRMSG_PROGRAM);
    let exe = s.dir.join("prog_san");
    let compiled = Command::new(cc())
        .args(["-std=c11", "-fsanitize=address,undefined", "-g"])
        .arg(&c)
        .arg("-lsqlite3")
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("spawn cc");
    if !compiled.status.success() {
        eprintln!(
            "skipping: sanitizer runtime unavailable:\n{}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        return;
    }
    let out = Command::new(&exe)
        .env(
            "ASAN_OPTIONS",
            "detect_leaks=1:abort_on_error=0:exitcode=86",
        )
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .output()
        .expect("run sanitized");
    assert_output(&out, ERRMSG_EXPECTED, "sanitized errmsg program");
}

// Checked handles (ADR 0152): `Db`/`Stmt` are copyable values, so a token can
// be used after `close`/`finalize`, reused after its slot is reused, or forged
// (`sqlite::Db { h: 4096 }`). Each is a deterministic runtime error (exit 134,
// a message on stderr), never a dangling pointer handed to SQLite. Valid use
// is unchanged: `close` with a live statement is SQLITE_BUSY and both stay
// usable, and many live statements grow the registry.
const H_UAF: &str = r#"fn main() -> i32 {
    let mem = ":memory:"
    match sqlite::open(&mem) {
        Ok(db) => {
            let c = sqlite::close(db)
            let m = sqlite::errmsg(&db)
            print(len(m))
        }
        Err(e) => { return 1 }
    }
    return 0
}
"#;
const H_FORGE: &str = r#"fn main() -> i32 {
    let d = sqlite::Db { h: 4096 }
    let s = "SELECT 1"
    print(sqlite::exec(&d, &s))
    return 0
}
"#;
const H_REUSE: &str = r#"fn main() -> i32 {
    let mem = ":memory:"
    let q = "SELECT 1"
    match sqlite::open(&mem) {
        Ok(db) => {
            match sqlite::prepare(&db, &q) {
                Ok(a) => {
                    let f = sqlite::finalize(a)
                    match sqlite::prepare(&db, &q) {
                        Ok(b) => {
                            print(1)
                            print(sqlite::step(&b))
                            print(sqlite::step(&a))
                        }
                        Err(e) => { return 2 }
                    }
                }
                Err(e) => { return 3 }
            }
        }
        Err(e) => { return 4 }
    }
    return 0
}
"#;
const H_BUSY: &str = r#"fn main() -> i32 {
    let mem = ":memory:"
    let q = "SELECT 1"
    match sqlite::open(&mem) {
        Ok(db) => {
            match sqlite::prepare(&db, &q) {
                Ok(a) => {
                    print(sqlite::close(db))
                    print(sqlite::step(&a))
                    print(sqlite::finalize(a))
                    print(sqlite::close(db))
                    print(sqlite::close(db))
                }
                Err(e) => { return 3 }
            }
        }
        Err(e) => { return 4 }
    }
    return 0
}
"#;
const H_MANY: &str = r#"fn main() -> i32 {
    let mem = ":memory:"
    let q = "SELECT 1"
    match sqlite::open(&mem) {
        Ok(db) => {
            var n = 0
            var held: [sqlite::Stmt] = seq_new()
            while n < 100 {
                match sqlite::prepare(&db, &q) {
                    Ok(st) => { push(held, st) }
                    Err(e) => { return 2 }
                }
                n = n + 1
            }
            var ok = 0
            var i = 0
            while i < len(held) {
                let s = held[i]
                if sqlite::step(&s) == sqlite::row() { ok = ok + 1 }
                let f = sqlite::finalize(s)
                i = i + 1
            }
            print(ok)
            print(sqlite::close(db))
        }
        Err(e) => { return 4 }
    }
    return 0
}
"#;

fn run_handle_program(tag: &str, src: &str) -> Output {
    let s = Scratch::new(tag);
    let exe = cave_build(&s, src, &[]);
    run(&exe)
}

#[test]
fn closed_or_forged_handles_are_runtime_errors() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let bad_db = "cave: runtime error: sqlite database handle is closed or invalid";
    let bad_st = "cave: runtime error: sqlite statement handle is closed or invalid";
    for (tag, src, stdout, stderr) in [
        ("h-uaf", H_UAF, "", bad_db),
        ("h-forge", H_FORGE, "", bad_db),
        ("h-reuse", H_REUSE, "1\n100\n", bad_st),
        ("h-busy", H_BUSY, "5\n100\n0\n0\n", bad_db),
    ] {
        let out = run_handle_program(tag, src);
        assert_eq!(out.status.code(), Some(134), "{tag}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), stdout, "{tag}");
        assert!(
            String::from_utf8_lossy(&out.stderr).starts_with(stderr),
            "{tag}"
        );
    }
    let out = run_handle_program("h-many", H_MANY);
    assert_output(&out, "100\n0\n", "100 live statements");
}

#[test]
fn handle_registry_sanitizer_clean() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("h-san");
    let c = cave_emit_c(&s, H_MANY);
    let exe = s.dir.join("prog_san");
    let compiled = Command::new(cc())
        .args(["-std=c11", "-fsanitize=address,undefined", "-g"])
        .arg(&c)
        .arg("-lsqlite3")
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("spawn cc");
    if !compiled.status.success() {
        eprintln!(
            "skipping: sanitizer runtime unavailable:\n{}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        return;
    }
    let out = Command::new(&exe)
        .env(
            "ASAN_OPTIONS",
            "detect_leaks=1:abort_on_error=0:exitcode=86",
        )
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .output()
        .expect("run sanitized");
    assert_output(&out, "100\n0\n", "sanitized registry program");
}

/// ADR 0193: `open_existing` and `open_read_only` never create a database (a
/// missing file is SQLITE_CANTOPEN, 14); a read-only connection reads but a
/// write fails with SQLITE_READONLY (8); `open_existing` writes.
#[test]
fn open_existing_and_read_only_never_create() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("open-existing");
    let code_of = r#"
fn code_of(r: Result<Db, SqlError>) -> i32 {
    match r {
        Ok(db) => {
            let _c = sqlite::close(db)
            return 0
        }
        Err(e) => { return ecode(e) }
    }
}
"#;
    let missing = format!(
        "{HELPERS}{code_of}\nfn main() -> i32 {{\n    let p = \"t.db\"\n    print(code_of(sqlite::open_existing(&p)))\n    print(code_of(sqlite::open_read_only(&p)))\n    return 0\n}}\n"
    );
    let exe = cave_build(&s, &missing, &[]);
    let out = Command::new(&exe)
        .current_dir(&s.dir)
        .output()
        .expect("run");
    assert_output(&out, "-1014\n-1014\n", "missing database");
    assert!(
        !s.dir.join("t.db").exists(),
        "a missing database was created"
    );
    let rest = format!(
        r#"{HELPERS}
fn main() -> i32 {{
    let p = "t.db"
    match sqlite::open(&p) {{
        Ok(db) => {{
            print(run_sql(&db, "CREATE TABLE t (x INTEGER)"))
            print(run_sql(&db, "INSERT INTO t VALUES (7)"))
            let _c = sqlite::close(db)
        }}
        Err(e) => {{ print(ecode(e)) }}
    }}
    match sqlite::open_existing(&p) {{
        Ok(db) => {{
            print(run_sql(&db, "INSERT INTO t VALUES (8)"))
            let _c = sqlite::close(db)
        }}
        Err(e) => {{ print(ecode(e)) }}
    }}
    match sqlite::open_read_only(&p) {{
        Ok(db) => {{
            print(run_sql(&db, "INSERT INTO t VALUES (9)"))
            match prep(&db, "SELECT count(*) FROM t") {{
                Ok(st) => {{
                    let _s = sqlite::step(&st)
                    print(sqlite::column_int(&st, 0))
                    let _f = sqlite::finalize(st)
                }}
                Err(e) => {{ print(ecode(e)) }}
            }}
            let _c = sqlite::close(db)
        }}
        Err(e) => {{ print(ecode(e)) }}
    }}
    return 0
}}
"#
    );
    let exe = cave_build(&s, &rest, &[]);
    let out = Command::new(&exe)
        .current_dir(&s.dir)
        .output()
        .expect("run");
    assert_output(&out, "0\n0\n0\n8\n2\n", "existing database");
}
