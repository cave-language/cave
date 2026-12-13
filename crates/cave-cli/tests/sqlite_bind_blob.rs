//! Native tests for the checked SQLite BLOB binding primitive
//! (`sqlite::bind_bytes` -> `cave_sqlite_bind_blob`, `std/sqlite.cave` +
//! `std/sqlite_shim.c`, ADR 0048).
//!
//! Two layers: (1) a Cave program built by the shipped driver proves the public
//! wrapper preserves arbitrary bytes and empty BLOBs under UTF-8 and UTF-16
//! database encodings; (2) a C harness that includes the shim directly lowers
//! `SQLITE_LIMIT_LENGTH` so the length boundary and copy-before-return are
//! checkable without a gigabyte allocation.
//!
//! Without a C compiler or the SQLite development prerequisites, the NULL
//! distinction test (`bind_null_is_distinct_and_reports_errors_through_cave`)
//! fails. The other tests here still return early, which libtest reports as
//! `ok`, so their passing alone does not show that they ran.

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
            std::env::temp_dir().join(format!("cave-sqlblob-{tag}-{}-{n}", std::process::id()));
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

fn have_sqlite() -> bool {
    let s = Scratch::new("probe");
    let c = s.write(
        "p.c",
        "#include <sqlite3.h>\nint main(void){sqlite3*db=0;int rc=sqlite3_open(\":memory:\",&db);sqlite3_close(db);return rc;}\n",
    );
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
            .map(|o| o.status.code() == Some(0))
            .unwrap_or(false),
        _ => false,
    }
}

fn run(exe: &Path) -> Output {
    Command::new(exe).output().expect("run program")
}

#[test]
fn bind_bool_round_trips_and_propagates_binding_errors() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("bool");
    let prog = s.write(
        "bool.cave",
        r#"
use std::Result
fn main() -> i32 {
    let path = ":memory:"
    match sqlite::open(&path) {
        Err(e) => { return 1 }
        Ok(db) => {
            let sql = "SELECT ?1, ?2, ?3"
            match sqlite::prepare(&db, &sql) {
                Err(e) => { return 2 }
                Ok(st) => {
                    print(sqlite::bind_bool(&st, 1, true))
                    print(sqlite::bind_bool(&st, 2, false))
                    print(sqlite::bind_int(&st, 3, 42))
                    print(sqlite::bind_bool(&st, 0, true))
                    print(sqlite::bind_bool(&st, 4, false))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::column_int(&st, 1))
                    print(sqlite::column_int(&st, 2))
                    print(sqlite::finalize(st))
                }
            }
            let comment = "-- nothing here"
            match sqlite::prepare(&db, &comment) {
                Err(e) => { return 3 }
                Ok(st) => {
                    print(sqlite::bind_bool(&st, 1, true))
                    print(sqlite::bind_bool(&st, 1, false))
                    print(sqlite::finalize(st))
                }
            }
            print(sqlite::close(db))
        }
    }
    return 0
}

"#,
    );
    let exe = s.dir.join("bool");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg(&prog)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run(&exe);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        out.stdout,
        b"0\n0\n0\n25\n25\n100\n1\n0\n42\n0\n21\n21\n0\n0\n"
    );
}

#[test]
fn bind_named_bool_round_trips_and_matches_named_int_errors() {
    assert!(have_sqlite(), "need a C compiler and libsqlite3");
    let s = Scratch::new("named-bool");
    let prog = s.write(
        "named_bool.cave",
        r#"
use std::Result
use sqlite::SqlError
use sqlite::Stmt

fn result_code(result: Result<i32, SqlError>) -> i32 {
    match result {
        Ok(code) => { return code }
        Err(e) => { match e {
            InteriorNul => { return 0 - 1 }
            Sql(code) => { return 0 - code }
            Open(code) => { return 0 - 99 }
        } }
    }
}
fn main() -> i32 {
    let path = ":memory:"
    match sqlite::open(&path) {
        Err(e) => { return 1 }
        Ok(db) => {
            let sql = "SELECT :a, @b, $c"
            match sqlite::prepare(&db, &sql) {
                Err(e) => { return 2 }
                Ok(st) => {
                    let a = ":a"
                    let b = "@b"
                    let c = "$c"
                    let missing = ":missing"
                    let invalid = ":a\0suffix"
                    print(result_code(sqlite::bind_named_bool(&st, &a, true)))
                    print(result_code(sqlite::bind_named_bool(&st, &b, false)))
                    print(result_code(sqlite::bind_named_bool(&st, &c, true)))
                    print(result_code(sqlite::bind_named_bool(&st, &missing, false)))
                    print(result_code(sqlite::bind_named_int(&st, &missing, 0)))
                    print(result_code(sqlite::bind_named_bool(&st, &invalid, false)))
                    print(result_code(sqlite::bind_named_int(&st, &invalid, 0)))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::column_int(&st, 1))
                    print(sqlite::column_int(&st, 2))
                    print(sqlite::finalize(st))
                }
            }
            let no_params = "SELECT 42"
            let name = ":a"
            match sqlite::prepare(&db, &no_params) {
                Err(e) => { return 3 }
                Ok(st) => {
                    print(result_code(sqlite::bind_named_bool(&st, &name, true)))
                    print(result_code(sqlite::bind_named_int(&st, &name, 1)))
                    print(sqlite::finalize(st))
                }
            }
            let comment = "-- nothing here"
            match sqlite::prepare(&db, &comment) {
                Err(e) => { return 4 }
                Ok(st) => {
                    print(result_code(sqlite::bind_named_bool(&st, &name, true)))
                    print(result_code(sqlite::bind_named_int(&st, &name, 1)))
                    print(sqlite::finalize(st))
                }
            }
            print(sqlite::close(db))
        }
    }
    return 0
}
"#,
    );
    let exe = s.dir.join("named_bool");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg(&prog)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run(&exe);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        out.stdout,
        b"0\n0\n0\n25\n25\n-1\n-1\n100\n1\n0\n1\n0\n25\n25\n0\n-21\n-21\n0\n0\n"
    );
}

const CAVE_PROGRAM: &str = r#"
use std::Option
use std::Result
use sqlite::SqlError
use sqlite::ColumnType
use sqlite::Db
use sqlite::Stmt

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

fn print_bytes(b: &bytes) {
    let n = len(b)
    print(n)
    var i = 0
    while i < n {
        print(b[i] as i32)
        i = i + 1
    }
}

fn payload() -> bytes {
    var b: bytes = seq_new()
    push(b, 0)
    push(b, 255)
    push(b, 128)
    push(b, 195)
    push(b, 0)
    push(b, 65)
    return b
}

// Insert `v` as a BLOB and read it back; prints the read result.
fn round_trip(db: &Db, v: &bytes) {
    let ins = prep(db, "INSERT INTO t(b) VALUES (?1)")
    match ins {
        Err(e) => { print(0 - 1) }
        Ok(st) => {
            print(sqlite::bind_bytes(&st, 1, v))
            print(sqlite::step(&st))
            print(sqlite::finalize(st))
        }
    }
    let sel = prep(db, "SELECT b FROM t ORDER BY rowid DESC LIMIT 1")
    match sel {
        Err(e) => { print(0 - 2) }
        Ok(st) => {
            print(sqlite::step(&st))
            match sqlite::column_type(&st, 0) {
                Err(e) => { print(0 - 3) }
                Ok(t) => {
                    match t {
                        Blob => { print(4) }
                        Null => { print(5) }
                        Integer => { print(1) }
                        Real => { print(2) }
                        Text => { print(3) }
                    }
                }
            }
            match sqlite::column_bytes(&st, 0) {
                Err(e) => { print(0 - 4) }
                Ok(o) => {
                    match o {
                        None => { print(0 - 5555) }
                        Some(b) => { print_bytes(&b) }
                    }
                }
            }
            print(sqlite::finalize(st))
        }
    }
}

fn case(db: Db, pragma: str) {
    print(run_sql(&db, pragma))
    print(run_sql(&db, "CREATE TABLE t(b BLOB)"))
    let p = payload()
    round_trip(&db, &p)
    var e: bytes = seq_new()
    round_trip(&db, &e)
    print(sqlite::close(db))
}

fn main() -> i32 {
    match open_mem() {
        Err(e) => { print(0 - 9) }
        Ok(db) => { case(db, "SELECT 1") }
    }
    match open_mem() {
        Err(e) => { print(0 - 9) }
        Ok(db) => { case(db, "PRAGMA encoding='UTF-16le'") }
    }
    match open_mem() {
        Err(e) => { print(0 - 9) }
        Ok(db) => { case(db, "PRAGMA encoding='UTF-16be'") }
    }
    return 0
}
"#;

// bind(0) step(101) finalize(0); select step(100) type(4=Blob) len+bytes close(0)
fn expected_case(pragma_rc: bool) -> String {
    let mut s = String::new();
    if pragma_rc {
        s.push_str("0\n");
    }
    s.push_str("0\n"); // create table
    s.push_str("0\n101\n0\n100\n4\n6\n0\n255\n128\n195\n0\n65\n0\n"); // payload
    s.push_str("0\n101\n0\n100\n4\n0\n0\n"); // empty BLOB: Blob, length 0, not NULL
    s.push_str("0\n"); // close
    s
}

#[test]
fn bind_bytes_preserves_arbitrary_and_empty_blobs_across_encodings() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("cave");
    let prog = s.write("prog.cave", CAVE_PROGRAM);
    let exe = s.dir.join("prog");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg(&prog)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("spawn cave");
    assert!(
        out.status.success(),
        "cave build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run(&exe);
    let expected = format!(
        "{}{}{}",
        expected_case(true),
        expected_case(true),
        expected_case(true)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        expected,
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn bind_text_empty_through_cave_wrapper() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("text");
    let prog = s.write(
        "text.cave",
        r#"
use std::Result
use sqlite::ColumnType
fn main() -> i32 {
    let path = ":memory:"
    match sqlite::open(&path) {
        Err(e) => { return 1 }
        Ok(db) => {
            let sql = "SELECT ?1"
            match sqlite::prepare(&db, &sql) {
                Err(e) => { return 2 }
                Ok(st) => {
                    let empty = ""
                    print(sqlite::bind_text(&st, 1, &empty))
                    print(sqlite::step(&st))
                    match sqlite::column_type(&st, 0) {
                        Err(e) => { return 3 }
                        Ok(t) => { match t {
                            Text => { print(3) }
                            Null => { print(5) }
                            Integer => { print(1) }
                            Real => { print(2) }
                            Blob => { print(4) }
                        } }
                    }
                    print(sqlite::finalize(st))
                }
            }
            print(sqlite::close(db))
        }
    }
    return 0
}

"#,
    );
    let exe = s.dir.join("text");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg(&prog)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run(&exe);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, b"0\n100\n3\n0\n0\n");
}

#[test]
fn parameter_count_reports_sqlite_indexes_without_changing_bindings() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("parameter-count");
    let prog = s.write(
        "count.cave",
        r#"
use std::Result
use sqlite::Db

fn count(db: &Db, sql: str) -> i32 {
    match sqlite::prepare(db, &sql) {
        Err(e) => { return 0 - 1 }
        Ok(st) => {
            let n = sqlite::bind_parameter_count(&st)
            sqlite::finalize(st)
            return n
        }
    }
}

fn main() -> i32 {
    let path = ":memory:"
    match sqlite::open(&path) {
        Err(e) => { return 1 }
        Ok(db) => {
            print(count(&db, "SELECT 42"))
            print(count(&db, "SELECT ?, ?, ?"))
            print(count(&db, "SELECT :name, :name, :other"))
            print(count(&db, "SELECT ?5"))
            print(count(&db, "-- nothing here"))
            let sql = "SELECT ?1 + ?1"
            match sqlite::prepare(&db, &sql) {
                Err(e) => { return 2 }
                Ok(st) => {
                    print(sqlite::bind_int(&st, 1, 21))
                    print(sqlite::bind_parameter_count(&st))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::finalize(st))
                }
            }
            print(sqlite::close(db))
        }
    }
    return 0
}
"#,
    );
    let exe = s.dir.join("count");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg(&prog)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run(&exe);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, b"0\n3\n2\n5\n0\n0\n1\n100\n42\n0\n0\n");
}

#[test]
fn parameter_index_resolves_names_and_rejects_invalid_input() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("parameter-index");
    let prog = s.write(
        "index.cave",
        r#"
use std::Result
use sqlite::SqlError
use sqlite::Stmt

fn lookup(st: &Stmt, name: str) -> i32 {
    match sqlite::bind_parameter_index(st, &name) {
        Ok(n) => { return n }
        Err(e) => { match e {
            InteriorNul => { return 0 - 1 }
            Sql(code) => { return 0 - code }
            Open(code) => { return 0 - 99 }
        } }
    }
}
fn main() -> i32 {
    let path = ":memory:"
    match sqlite::open(&path) {
        Err(e) => { return 1 }
        Ok(db) => {
            let sql = "SELECT :name, :name, @other, $third, ?5"
            match sqlite::prepare(&db, &sql) {
                Err(e) => { return 2 }
                Ok(st) => {
                    print(lookup(&st, ":name"))
                    print(lookup(&st, "@other"))
                    print(lookup(&st, "$third"))
                    print(lookup(&st, "?5"))
                    print(lookup(&st, "name"))
                    print(lookup(&st, ":missing"))
                    print(lookup(&st, ":name\0suffix"))
                    print(sqlite::bind_int(&st, 1, 42))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::finalize(st))
                }
            }
            let comment = "-- nothing here"
            match sqlite::prepare(&db, &comment) {
                Err(e) => { return 3 }
                Ok(st) => {
                    print(lookup(&st, ":name"))
                    print(sqlite::finalize(st))
                }
            }
            print(sqlite::close(db))
        }
    }
    return 0
}
"#,
    );
    let exe = s.dir.join("index");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg(&prog)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run(&exe);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        out.stdout,
        b"1\n2\n3\n5\n0\n0\n-1\n0\n100\n42\n0\n-21\n0\n0\n"
    );
}

#[test]
fn bind_named_int_preserves_values_and_reports_errors() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("named-int");
    let prog = s.write(
        "named.cave",
        r#"
use std::Result
use sqlite::SqlError
use sqlite::Stmt

fn bind(st: &Stmt, name: str, value: i64) -> i32 {
    match sqlite::bind_named_int(st, &name, value) {
        Ok(code) => { return code }
        Err(e) => { match e {
            InteriorNul => { return 0 - 1 }
            Sql(code) => { return 0 - code }
            Open(code) => { return 0 - 99 }
        } }
    }
}
fn main() -> i32 {
    let path = ":memory:"
    match sqlite::open(&path) {
        Err(e) => { return 1 }
        Ok(db) => {
            let sql = "SELECT :x, :x, @y, $z, ?5"
            match sqlite::prepare(&db, &sql) {
                Err(e) => { return 2 }
                Ok(st) => {
                    print(bind(&st, ":x", 4294967297))
                    print(bind(&st, "@y", 0 - 4294967297))
                    print(bind(&st, "$z", 0))
                    print(bind(&st, "?5", 73))
                    print(bind(&st, ":missing", 9))
                    print(bind(&st, "x", 9))
                    print(bind(&st, ":x\0suffix", 9))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::column_int(&st, 1))
                    print(sqlite::column_int(&st, 2))
                    print(sqlite::column_int(&st, 3))
                    print(sqlite::column_int(&st, 4))
                    print(bind(&st, ":x", 9))
                    print(sqlite::reset(&st))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::finalize(st))
                }
            }
            let comment = "-- nothing here"
            match sqlite::prepare(&db, &comment) {
                Err(e) => { return 3 }
                Ok(st) => {
                    print(bind(&st, ":x", 1))
                    print(sqlite::finalize(st))
                }
            }
            print(sqlite::close(db))
        }
    }
    return 0
}
"#,
    );
    let exe = s.dir.join("named");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg(&prog)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run(&exe);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, b"0\n0\n0\n0\n25\n25\n-1\n100\n4294967297\n4294967297\n-4294967297\n0\n73\n21\n0\n100\n4294967297\n0\n-21\n0\n0\n");
}

#[test]
fn bind_named_text_round_trips_and_rejects_invalid_names() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("named-text");
    let prog = s.write(
        "named_text.cave",
        r#"
use std::Result
use std::Option
use sqlite::SqlError
use sqlite::Stmt

fn bind(st: &Stmt, name: str, value: str) -> i32 {
    match sqlite::bind_named_text(st, &name, &value) {
        Ok(code) => { return code }
        Err(e) => { match e {
            InteriorNul => { return 0 - 1 }
            Sql(code) => { return 0 - code }
            Open(code) => { return 0 - 99 }
        } }
    }
}
fn show(st: &Stmt, col: i32) -> i32 {
    match sqlite::column_text(st, col) {
        Err(e) => { return 1 }
        Ok(o) => { match o {
            None => { return 2 }
            Some(s) => {
                print(len(s))
                var i = 0
                while i < len(s) { print(s[i] as i32) i = i + 1 }
            }
        } }
    }
    return 0
}
fn main() -> i32 {
    let path = ":memory:"
    match sqlite::open(&path) {
        Err(e) => { return 1 }
        Ok(db) => {
            let sql = "SELECT :empty, @unicode, $quoted, :empty, ?5"
            match sqlite::prepare(&db, &sql) {
                Err(e) => { return 2 }
                Ok(st) => {
                    print(bind(&st, ":empty", ""))
                    print(bind(&st, "@unicode", "雪é"))
                    print(bind(&st, "$quoted", "O'Reilly \"yes\""))
                    print(bind(&st, "?5", "keep"))
                    print(bind(&st, ":missing", "overwrite"))
                    print(bind(&st, "empty", "overwrite"))
                    print(bind(&st, ":empty\0suffix", "overwrite"))
                    print(sqlite::step(&st))
                    if show(&st, 0) != 0 { return 3 }
                    if show(&st, 1) != 0 { return 4 }
                    if show(&st, 2) != 0 { return 5 }
                    if show(&st, 3) != 0 { return 6 }
                    if show(&st, 4) != 0 { return 7 }
                    print(bind(&st, ":empty", "late"))
                    print(sqlite::finalize(st))
                }
            }
            let comment = "-- nothing here"
            match sqlite::prepare(&db, &comment) {
                Err(e) => { return 8 }
                Ok(st) => {
                    print(bind(&st, ":empty", "x"))
                    print(sqlite::finalize(st))
                }
            }
            print(sqlite::close(db))
        }
    }
    return 0
}
"#,
    );
    let exe = s.dir.join("named_text");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg(&prog)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run(&exe);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, b"0\n0\n0\n0\n25\n25\n-1\n100\n0\n5\n233\n155\n170\n195\n169\n14\n79\n39\n82\n101\n105\n108\n108\n121\n32\n34\n121\n101\n115\n34\n0\n4\n107\n101\n101\n112\n21\n0\n-21\n0\n0\n");
}

#[test]
fn clear_bindings_preserves_statement_for_reset_and_reuse() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("clear");
    let prog = s.write(
        "clear.cave",
        r#"
use std::Result
use sqlite::ColumnType
fn main() -> i32 {
    let path = ":memory:"
    match sqlite::open(&path) {
        Err(e) => { return 1 }
        Ok(db) => {
            let sql = "SELECT ?1, ?2"
            match sqlite::prepare(&db, &sql) {
                Err(e) => { return 2 }
                Ok(st) => {
                    let text = "hello"
                    print(sqlite::bind_int(&st, 1, 42))
                    print(sqlite::bind_text(&st, 2, &text))
                    print(sqlite::clear_bindings(&st))
                    print(sqlite::step(&st))
                    match sqlite::column_type(&st, 0) {
                        Ok(t) => { match t { Null => {} Integer => { return 3 } Real => { return 3 } Text => { return 3 } Blob => { return 3 } } }
                        Err(e) => { return 4 }
                    }
                    match sqlite::column_type(&st, 1) {
                        Ok(t) => { match t { Null => {} Integer => { return 5 } Real => { return 5 } Text => { return 5 } Blob => { return 5 } } }
                        Err(e) => { return 6 }
                    }
                    print(sqlite::reset(&st))
                    print(sqlite::bind_int(&st, 1, 73))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::reset(&st))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::finalize(st))
                }
            }
            let comment = "-- nothing here"
            match sqlite::prepare(&db, &comment) {
                Err(e) => { return 7 }
                Ok(st) => {
                    print(sqlite::clear_bindings(&st))
                    print(sqlite::finalize(st))
                }
            }
            print(sqlite::close(db))
        }
    }
    return 0
}

"#,
    );
    let exe = s.dir.join("clear");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg(&prog)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run(&exe);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        out.stdout,
        b"0\n0\n0\n100\n0\n0\n100\n73\n0\n100\n73\n0\n21\n0\n0\n"
    );
}

#[test]
fn bind_null_is_distinct_and_reports_errors_through_cave() {
    // Fail rather than return early: libtest reports an early return as `ok`.
    assert!(
        have_sqlite(),
        "SQLite NULL binding was not verified: the prerequisite probe failed. It needs a \
         working C compiler (CC={:?}), the SQLite development header <sqlite3.h> and a \
         linkable, loadable libsqlite3.",
        cc()
    );
    let s = Scratch::new("null");
    let prog = s.write(
        "null.cave",
        r#"
use std::Result
fn main() -> i32 {
    let path = ":memory:"
    match sqlite::open(&path) {
        Err(e) => { return 1 }
        Ok(db) => {
            let sql = "SELECT typeof(?1) = 'null', typeof(?2) = 'text' AND length(?2) = 0, typeof(?3) = 'blob' AND length(?3) = 0"
            match sqlite::prepare(&db, &sql) {
                Err(e) => { return 2 }
                Ok(st) => {
                    let empty = ""
                    var blob: bytes = seq_new()
                    print(sqlite::bind_int(&st, 1, 42))
                    print(sqlite::bind_null(&st, 1))
                    print(sqlite::bind_text(&st, 2, &empty))
                    print(sqlite::bind_bytes(&st, 3, &blob))
                    print(sqlite::bind_null(&st, 0))
                    print(sqlite::bind_null(&st, 4))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::column_int(&st, 1))
                    print(sqlite::column_int(&st, 2))
                    print(sqlite::finalize(st))
                }
            }
            let active = "SELECT ?1 IS NULL, ?1"
            match sqlite::prepare(&db, &active) {
                Err(e) => { return 4 }
                Ok(st) => {
                    // Binding while a row is active is SQLITE_MISUSE and
                    // changes neither that row nor the retained binding.
                    print(sqlite::bind_int(&st, 1, 42))
                    print(sqlite::step(&st))
                    print(sqlite::bind_null(&st, 1))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::column_int(&st, 1))
                    print(sqlite::reset(&st))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::column_int(&st, 1))
                    // After reset the NULL binding is accepted and executes.
                    print(sqlite::reset(&st))
                    print(sqlite::bind_null(&st, 1))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::step(&st))
                    print(sqlite::finalize(st))
                }
            }
            let comment = "-- no statement"
            match sqlite::prepare(&db, &comment) {
                Err(e) => { return 3 }
                Ok(st) => {
                    print(sqlite::bind_null(&st, 1))
                    print(sqlite::finalize(st))
                }
            }
            print(sqlite::close(db))
        }
    }
    return 0
}
"#,
    );
    let exe = s.dir.join("null");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg(&prog)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run(&exe);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let expected = concat!(
        // bind outcomes, row checks and finalize
        "0\n0\n0\n0\n25\n25\n100\n1\n1\n1\n0\n",
        // active row: bind_null is 21; the row and binding stay 42
        "0\n100\n21\n0\n42\n0\n100\n0\n42\n",
        // after reset: bind_null succeeds, one NULL row, then done
        "0\n0\n100\n1\n101\n0\n",
        // comment-only statement, then close
        "21\n0\n0\n",
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
}

#[test]
fn bind_optional_text_preserves_values_errors_and_independent_bindings() {
    assert!(
        have_sqlite(),
        "optional text binding requires a working C compiler and SQLite development library"
    );
    let s = Scratch::new("optional-text");
    let prog = s.write("optional.cave", r#"
use std::Option
use std::Result
fn main() -> i32 {
    let path = ":memory:"
    match sqlite::open(&path) {
        Err(e) => { return 1 }
        Ok(db) => {
            let sql = "SELECT typeof(?1) = 'null', typeof(?2) = 'text' AND length(?2) = 0, hex(?3) = '610062', ?3"
            match sqlite::prepare(&db, &sql) {
                Err(e) => { return 2 }
                Ok(st) => {
                    print(sqlite::bind_optional_text(&st, 1, Option::None))
                    print(sqlite::bind_optional_text(&st, 2, Option::Some("")))
                    print(sqlite::bind_optional_text(&st, 3, Option::Some("a\0b")))
                    print(sqlite::bind_optional_text(&st, 0, Option::None))
                    print(sqlite::bind_optional_text(&st, 4, Option::Some("bad")))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::column_int(&st, 1))
                    print(sqlite::column_int(&st, 2))
                    print(sqlite::bind_optional_text(&st, 1, Option::Some("active")))
                    print(sqlite::bind_optional_text(&st, 3, Option::None))
                    print(sqlite::reset(&st))
                    print(sqlite::bind_optional_text(&st, 1, Option::Some("new")))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::column_int(&st, 1))
                    print(sqlite::column_int(&st, 2))
                    print(sqlite::reset(&st))
                    print(sqlite::clear_bindings(&st))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::column_int(&st, 1))
                    print(sqlite::finalize(st))
                }
            }
            let comment = "-- no statement"
            match sqlite::prepare(&db, &comment) {
                Err(e) => { return 3 }
                Ok(st) => {
                    print(sqlite::bind_optional_text(&st, 1, Option::None))
                    print(sqlite::bind_optional_text(&st, 1, Option::Some("x")))
                    print(sqlite::finalize(st))
                }
            }
            print(sqlite::close(db))
        }
    }
    return 0
}
"#);
    let exe = s.dir.join("optional");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg(&prog)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run(&exe);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        concat!(
            "0\n0\n0\n25\n25\n100\n1\n1\n1\n21\n21\n",
            "0\n0\n100\n0\n1\n1\n0\n0\n100\n1\n0\n0\n",
            "21\n21\n0\n0\n",
        )
    );
}

#[test]
fn bind_optional_bytes_preserves_values_errors_and_lifetimes() {
    assert!(
        have_sqlite(),
        "optional BLOB binding requires a working C compiler and SQLite development library"
    );
    let s = Scratch::new("optional-bytes");
    let prog = s.write("optional.cave", r#"
use std::Option
use std::Result
use sqlite::Stmt

fn payload() -> bytes {
    var b: bytes = seq_new()
    push(b, 0)
    push(b, 255)
    push(b, 128)
    push(b, 65)
    return b
}

// The input is destroyed when this function returns, before the statement steps.
fn bind_payload(st: &Stmt, idx: i32) -> i32 {
    return sqlite::bind_optional_bytes(st, idx, Option::Some(payload()))
}

fn main() -> i32 {
    let path = ":memory:"
    match sqlite::open(&path) {
        Err(e) => { return 1 }
        Ok(db) => {
            let sql = "SELECT typeof(?1) = 'null' AND length(?1) IS NULL, typeof(?2) = 'blob' AND length(?2) = 0, typeof(?3) = 'blob' AND length(?3) = 4 AND hex(?3) = '00FF8041'"
            match sqlite::prepare(&db, &sql) {
                Err(e) => { return 2 }
                Ok(st) => {
                    var empty: bytes = seq_new()
                    print(sqlite::bind_optional_bytes(&st, 1, Option::None))
                    print(sqlite::bind_optional_bytes(&st, 2, Option::Some(empty)))
                    print(bind_payload(&st, 3))
                    print(sqlite::bind_optional_bytes(&st, 0, Option::None))
                    print(bind_payload(&st, 4))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::column_int(&st, 1))
                    print(sqlite::column_int(&st, 2))
                    print(sqlite::bind_optional_bytes(&st, 1, Option::None))
                    print(bind_payload(&st, 3))
                    print(sqlite::reset(&st))
                    print(bind_payload(&st, 1))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::column_int(&st, 1))
                    print(sqlite::column_int(&st, 2))
                    print(sqlite::reset(&st))
                    print(sqlite::clear_bindings(&st))
                    print(sqlite::step(&st))
                    print(sqlite::column_int(&st, 0))
                    print(sqlite::column_int(&st, 1))
                    print(sqlite::column_int(&st, 2))
                    print(sqlite::finalize(st))
                }
            }
            let comment = "-- no statement"
            match sqlite::prepare(&db, &comment) {
                Err(e) => { return 3 }
                Ok(st) => {
                    print(sqlite::bind_optional_bytes(&st, 1, Option::None))
                    print(bind_payload(&st, 1))
                    print(sqlite::finalize(st))
                }
            }
            print(sqlite::close(db))
        }
    }
    return 0
}
"#);
    let exe = s.dir.join("optional");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg(&prog)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run(&exe);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        concat!(
            "0\n0\n0\n25\n25\n100\n1\n1\n1\n21\n21\n",
            "0\n0\n100\n0\n1\n1\n0\n0\n100\n1\n0\n0\n0\n",
            "21\n21\n0\n0\n",
        )
    );
}

fn shim_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std/sqlite_shim.c")
}

// C harness over the shim itself with SQLITE_LIMIT_LENGTH lowered to 64.
const C_HARNESS: &str = r#"
#include "SHIM"
#include <assert.h>

#define LIMIT 64
#define RT 48

static int64_t prep(int64_t db, const char *sql) {
    int64_t st = cave_sqlite_prepare(db, (const uint8_t *)sql, strlen(sql));
    assert(st > 0);
    return st;
}

/* Probe the size, then copy exactly that many bytes (the shim's protocol). */
static int64_t read_blob(int64_t sel, uint8_t *out) {
    int64_t n = cave_sqlite_column_bytes(sel, 0, NULL, 0);
    if (n > 0) {
        assert(cave_sqlite_column_bytes(sel, 0, out, (size_t)n) == n);
    }
    return n;
}

static void check_encoding(const char *pragma) {
    int64_t db = cave_sqlite_open((const uint8_t *)":memory:", 9);
    assert(db > 0);
    if (pragma) {
        assert(cave_sqlite_exec(db, (const uint8_t *)pragma, strlen(pragma) + 1) == 0);
    }
    assert(cave_sqlite_exec(db, (const uint8_t *)"CREATE TABLE t(b BLOB)", 23) == 0);
    sqlite3 *h = cave_sqlite_db(db);
    assert(sqlite3_limit(h, SQLITE_LIMIT_LENGTH, LIMIT) > 0);

    int64_t ins = prep(db, "INSERT INTO t(b) VALUES (?1)");
    uint8_t buf[LIMIT + 1];
    for (int i = 0; i < LIMIT + 1; i++) buf[i] = (uint8_t)(i * 7 + 1);
    buf[0] = 0; buf[1] = 0xff; buf[2] = 0xc3;

    /* exactly at the limit: the bind is accepted (the row itself would exceed
     * the same limit with its header, so it is not stepped); then a value that
     * fits the row is stored with every byte preserved */
    assert(cave_sqlite_bind_blob(ins, 1, buf, LIMIT) == SQLITE_OK);
    assert(cave_sqlite_bind_blob(ins, 1, buf, RT) == SQLITE_OK);
    assert(cave_sqlite_step(ins) == SQLITE_DONE);
    assert(cave_sqlite_reset(ins) == SQLITE_OK);

    /* copied before returning: mutating the source afterwards changes nothing */
    uint8_t tmp[4] = {9, 8, 7, 6};
    assert(cave_sqlite_bind_blob(ins, 1, tmp, 4) == SQLITE_OK);
    memset(tmp, 0, sizeof tmp);
    assert(cave_sqlite_step(ins) == SQLITE_DONE);
    assert(cave_sqlite_reset(ins) == SQLITE_OK);

    /* one past the limit: SQLITE_TOOBIG, nothing bound, step inserts NULL */
    assert(cave_sqlite_bind_blob(ins, 1, buf, LIMIT + 1) == SQLITE_TOOBIG);
    /* a length that would wrap a 32-bit int is still rejected, not truncated */
    assert(cave_sqlite_bind_blob(ins, 1, buf, ((size_t)1 << 32) + 4) == SQLITE_TOOBIG);
    assert(cave_sqlite_bind_blob(ins, 1, buf, (size_t)-1) == SQLITE_TOOBIG);

    /* empty, with NULL and non-NULL pointers: a BLOB of length 0, not NULL */
    assert(cave_sqlite_bind_blob(ins, 1, NULL, 0) == SQLITE_OK);
    assert(cave_sqlite_step(ins) == SQLITE_DONE);
    assert(cave_sqlite_reset(ins) == SQLITE_OK);
    assert(cave_sqlite_bind_blob(ins, 1, buf, 0) == SQLITE_OK);
    assert(cave_sqlite_step(ins) == SQLITE_DONE);
    assert(cave_sqlite_finalize(ins) == SQLITE_OK);

    /* comment-only / whitespace SQL prepares to a NULL statement: every bind,
     * empty or not, reports SQLITE_MISUSE and never touches a NULL handle */
    {
        int64_t nul = prep(db, "-- nothing here");
        assert(cave_sqlite_bind_blob(nul, 1, buf, 4) == SQLITE_MISUSE);
        assert(cave_sqlite_bind_blob(nul, 1, buf, LIMIT + 1) == SQLITE_MISUSE);
        assert(cave_sqlite_bind_blob(nul, 1, NULL, 0) == SQLITE_MISUSE);
        assert(cave_sqlite_finalize(nul) == SQLITE_OK);
    }

    /* Text binding: empty pointers, embedded NUL, copying, limits and errors. */
    {
        int64_t text = prep(db, "SELECT ?1");
        uint8_t value[] = {'a', 0, 'b'};
        assert(cave_sqlite_bind_text(text, 1, value, sizeof value) == SQLITE_OK);
        memset(value, 'x', sizeof value);
        assert(cave_sqlite_step(text) == SQLITE_ROW);
        assert(cave_sqlite_column_type(text, 0) == SQLITE_TEXT);
        assert(sqlite3_column_bytes(cave_sqlite_rec(text)->st, 0) == 3);
        assert(memcmp(sqlite3_column_text(cave_sqlite_rec(text)->st, 0), "a\0b", 3) == 0);
        assert(cave_sqlite_reset(text) == SQLITE_OK);
        assert(cave_sqlite_bind_text(text, 1, value, LIMIT + 1) == SQLITE_TOOBIG);
        assert(cave_sqlite_bind_text(text, 1, value, ((size_t)1 << 32) + 4) == SQLITE_TOOBIG);
        assert(cave_sqlite_bind_text(text, 1, value, (size_t)-1) == SQLITE_TOOBIG);
        for (int k = 0; k < 2; k++) {
            assert(cave_sqlite_bind_text(text, 1, k ? value : NULL, 0) == SQLITE_OK);
            assert(cave_sqlite_step(text) == SQLITE_ROW);
            assert(cave_sqlite_column_type(text, 0) == SQLITE_TEXT);
            assert(sqlite3_column_bytes(cave_sqlite_rec(text)->st, 0) == 0);
            assert(cave_sqlite_reset(text) == SQLITE_OK);
        }
        assert(cave_sqlite_bind_text(text, 2, value, 0) == SQLITE_RANGE);
        assert(cave_sqlite_finalize(text) == SQLITE_OK);
        int64_t nul = prep(db, "-- nothing here");
        assert(cave_sqlite_bind_text(nul, 1, NULL, 0) == SQLITE_MISUSE);
        assert(cave_sqlite_finalize(nul) == SQLITE_OK);
    }

    int64_t sel = prep(db, "SELECT b FROM t ORDER BY rowid");
    uint8_t out[LIMIT + 8];
    assert(cave_sqlite_step(sel) == SQLITE_ROW);
    assert(read_blob(sel, out) == RT);
    assert(memcmp(out, buf, RT) == 0);
    assert(cave_sqlite_step(sel) == SQLITE_ROW);
    assert(read_blob(sel, out) == 4);
    assert(out[0] == 9 && out[1] == 8 && out[2] == 7 && out[3] == 6);
    for (int k = 0; k < 2; k++) {
        assert(cave_sqlite_step(sel) == SQLITE_ROW);
        assert(cave_sqlite_column_type(sel, 0) == SQLITE_BLOB);
        assert(read_blob(sel, out) == 0);
    }
    assert(cave_sqlite_step(sel) == SQLITE_DONE);
    assert(cave_sqlite_finalize(sel) == SQLITE_OK);
    assert(cave_sqlite_close(db) == SQLITE_OK);
}

int main(void) {
    check_encoding(NULL);
    check_encoding("PRAGMA encoding='UTF-16le'");
    check_encoding("PRAGMA encoding='UTF-16be'");
    return 0;
}
"#;

fn run_harness(sanitize: bool) {
    let s = Scratch::new(if sanitize { "charn" } else { "charn-plain" });
    let shim = shim_path().canonicalize().expect("shim path");
    let src = C_HARNESS.replace("SHIM", shim.to_str().unwrap());
    let c = s.write("h.c", &src);
    let exe = s.dir.join("h");
    let mut cmd = Command::new(cc());
    cmd.args(["-std=c11", "-g"]);
    if sanitize {
        cmd.args(["-fsanitize=address,undefined"]);
    }
    let built = cmd
        .arg(&c)
        .arg("-lsqlite3")
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("spawn cc");
    if !built.status.success() {
        if sanitize {
            eprintln!("skipping: sanitizer runtime unavailable");
            return;
        }
        panic!(
            "harness build failed:\n{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }
    let out = Command::new(&exe)
        .env(
            "ASAN_OPTIONS",
            "detect_leaks=1:abort_on_error=0:exitcode=86",
        )
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .output()
        .expect("run harness");
    assert_eq!(
        out.status.code(),
        Some(0),
        "harness failed:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn bind_blob_length_boundary_copy_and_empty_in_every_encoding() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    run_harness(false);
}

#[test]
fn bind_blob_boundary_sanitizer_clean() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    run_harness(true);
}

#[test]
fn named_binding_example_bounds_results_and_handles_missing_parameter() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("named-example");
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/sqlite-named/main.cave");
    let exe = s.dir.join("named-example");
    let build = Command::new(cave_bin())
        .arg("build")
        .arg(source)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let success = run(&exe);
    assert_eq!(success.status.code(), Some(0));
    assert_eq!(success.stdout, b"1\n3\n");
    assert!(success.stderr.is_empty());
    let missing = Command::new(&exe).arg("missing").output().unwrap();
    assert_eq!(missing.status.code(), Some(2));
    assert!(missing.stdout.is_empty());
    assert!(missing.stderr.is_empty());
}

#[test]
fn nullable_example_distinguishes_null_and_empty_values() {
    if !have_sqlite() {
        eprintln!("skipping: need a C compiler and libsqlite3");
        return;
    }
    let s = Scratch::new("nullable-example");
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/sqlite-nullable/main.cave");
    let exe = s.dir.join("nullable-example");
    let build = Command::new(cave_bin())
        .arg("build")
        .arg(source)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let output = Command::new(&exe)
        .arg(s.dir.join("example.db"))
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"1\n2\n3\n4\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn named_null_and_bytes_preserve_values_and_report_errors() {
    assert!(have_sqlite(), "need a C compiler and libsqlite3");
    let s = Scratch::new("named-null-bytes");
    let prog = s.write(
        "named.cave",
        r#"
use std::Result
use std::Option
use sqlite::SqlError
use sqlite::Stmt
fn code(r: Result<i32, SqlError>) -> i32 {
    match r {
        Ok(n) => { return n }
        Err(e) => { match e {
            InteriorNul => { return 0 - 1 }
            Sql(n) => { return 0 - n }
            Open(n) => { return 0 - 99 }
        } }
    }
}
fn is_null(st: &Stmt, col: i32) -> i32 {
    match sqlite::column_is_null(st, col) {
        Err(e) => { return 0 - 1 }
        Ok(v) => { if v { return 1 } return 0 }
    }
}
fn show(st: &Stmt, col: i32) -> i32 {
    match sqlite::column_bytes(st, col) {
        Err(e) => { return 1 }
        Ok(v) => { match v {
            None => { return 2 }
            Some(b) => {
                print(len(b))
                var i = 0
                while i < len(b) { print(b[i] as i32) i = i + 1 }
            }
        } }
    }
    return 0
}
fn main() -> i32 {
    let path = ":memory:"
    match sqlite::open(&path) {
        Err(e) => { return 1 }
        Ok(db) => {
            let sql = "SELECT :n, @n, $n, :empty, @blob, $other, :big"
            match sqlite::prepare(&db, &sql) {
                Err(e) => { return 2 }
                Ok(st) => {
                    let a = ":n" let b = "@n" let c = "$n"
                    let empty_name = ":empty" let blob_name = "@blob" let other = "$other"
                    let big_name = ":big" let missing = ":missing" let invalid = ":n\0x"
                    var empty: bytes = seq_new()
                    var blob: bytes = seq_new()
                    push(blob, 0) push(blob, 255) push(blob, 128) push(blob, 65)
                    var big: bytes = seq_new()
                    var i = 0
                    while i < 129 { push(big, 65) i = i + 1 }
                    print(code(sqlite::bind_named_null(&st, &a)))
                    print(code(sqlite::bind_named_null(&st, &b)))
                    print(code(sqlite::bind_named_null(&st, &c)))
                    print(code(sqlite::bind_named_bytes(&st, &empty_name, &empty)))
                    print(code(sqlite::bind_named_bytes(&st, &blob_name, &blob)))
                    print(code(sqlite::bind_named_bytes(&st, &other, &blob)))
                    print(code(sqlite::bind_named_null(&st, &missing)))
                    print(code(sqlite::bind_named_bytes(&st, &missing, &empty)))
                    print(code(sqlite::bind_named_null(&st, &invalid)))
                    print(code(sqlite::bind_named_bytes(&st, &invalid, &empty)))
                    print(code(sqlite::bind_named_bytes(&st, &big_name, &big)))
                    print(sqlite::step(&st))
                    print(is_null(&st, 0))
                    print(is_null(&st, 1))
                    print(is_null(&st, 2))
                    if show(&st, 3) != 0 { return 3 }
                    if show(&st, 4) != 0 { return 4 }
                    if show(&st, 5) != 0 { return 5 }
                    print(is_null(&st, 6))
                    print(sqlite::finalize(st))
                }
            }
            let comment = "-- empty"
            let name = ":n"
            var empty: bytes = seq_new()
            match sqlite::prepare(&db, &comment) {
                Err(e) => { return 6 }
                Ok(st) => {
                    print(code(sqlite::bind_named_null(&st, &name)))
                    print(code(sqlite::bind_named_bytes(&st, &name, &empty)))
                    print(sqlite::finalize(st))
                }
            }
            print(sqlite::close(db))
        }
    }
    return 0
}
"#,
    );
    // Install a SQLite auto-extension in the native process to lower its connection limit.
    let helper = s.write(
        "limit.c",
        r#"
#include <sqlite3.h>
static int limit(sqlite3 *db, char **err, const sqlite3_api_routines *api) {
    (void)err; (void)api;
    sqlite3_limit(db, SQLITE_LIMIT_LENGTH, 128);
    return SQLITE_OK;
}
__attribute__((constructor)) static void install(void) {
    sqlite3_auto_extension((void (*)(void))limit);
}
"#,
    );
    let shared = s.dir.join("limit.so");
    let out = Command::new(cc())
        .args(["-shared", "-fPIC"])
        .arg(&helper)
        .arg("-lsqlite3")
        .arg("-o")
        .arg(&shared)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let exe = s.dir.join("named");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg(&prog)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = Command::new(&exe)
        .env("LD_PRELOAD", &shared)
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, b"0\n0\n0\n0\n0\n0\n25\n25\n-1\n-1\n18\n100\n1\n1\n1\n0\n4\n0\n255\n128\n65\n4\n0\n255\n128\n65\n1\n0\n-21\n-21\n0\n0\n");
}
