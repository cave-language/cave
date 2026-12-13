//! Native integration tests for Quartz's output escaping appenders
//! (`packages/quartz/src/quartz.cave`): `append_json_string` (one quoted JSON
//! string token) and `append_html_text` (an ordinary HTML text node).
//!
//! A dedicated test target (not `e2e.rs`) so this slice does not overlap other
//! work on the shared driver tests. Every consumer is an ordinary Cave program
//! built by the shipped `cave` driver through the normal `cave build
//! --dep quartz=...` path; it appends into one caller-owned `bytes` buffer and
//! writes that buffer to stdout with `fs::write_all`. The test compares the
//! emitted bytes against expected values written out independently here (hand
//! literals, plus a separate Rust table for the 32 JSON control bytes). Gated on
//! a C compiler; each test skips cleanly when none is available. The sanitizer
//! test additionally skips (only itself) when ASan/UBSan cannot link.

use std::path::PathBuf;
use std::process::{Command, Output};

fn cave_bin() -> &'static str {
    env!("CARGO_BIN_EXE_cave")
}

fn cc() -> String {
    std::env::var("CC").unwrap_or_else(|_| "cc".to_string())
}

fn have_cc() -> bool {
    Command::new(cc())
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn have_python3() -> bool {
    Command::new("python3")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn quartz_src() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/quartz/src")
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
        let dir = std::env::temp_dir().join(format!("cave-qout-{tag}-{}-{n}", std::process::id()));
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

/// Encode raw bytes as a Cave string literal (with quotes). Printable ASCII is
/// written as is (escaping `"` and `\`); every other byte uses `\xHH`, so the
/// decoded literal is exactly `b` (which must itself be valid UTF-8).
fn cave_lit(b: &[u8]) -> String {
    assert!(std::str::from_utf8(b).is_ok(), "fixture text must be UTF-8");
    let mut s = String::from("\"");
    for &c in b {
        match c {
            b'"' => s.push_str("\\\""),
            b'\\' => s.push_str("\\\\"),
            0x20..=0x7e => s.push(c as char),
            _ => s.push_str(&format!("\\x{c:02X}")),
        }
    }
    s.push('"');
    s
}

/// One step of a consumer program: append trusted raw bytes, a JSON string
/// token, or an HTML text node.
enum Step<'a> {
    Raw(&'a [u8]),
    Json(&'a [u8]),
    MemberName(&'a [u8]),
    Html(&'a [u8]),
    PageOpen(&'a [u8]),
    PageClose,
    Bool(bool),
    Null,
    Integer(&'a str),
    ArrayStart,
    ArraySeparator,
    ArrayEnd,
    ObjectStart,
    ObjectSeparator,
    ObjectEnd,
}

/// Generate a consumer that runs `steps` in order over one buffer, `reps` times,
/// then writes the buffer to stdout.
fn consumer(steps: &[Step], reps: u32) -> String {
    let mut body = String::new();
    for (i, st) in steps.iter().enumerate() {
        match st {
            Step::ArrayStart
            | Step::ArraySeparator
            | Step::ArrayEnd
            | Step::ObjectStart
            | Step::ObjectSeparator
            | Step::ObjectEnd => {
                let name = match st {
                    Step::ArrayStart => "append_json_array_start",
                    Step::ArraySeparator => "append_json_array_separator",
                    Step::ArrayEnd => "append_json_array_end",
                    Step::ObjectStart => "append_json_object_start",
                    Step::ObjectSeparator => "append_json_object_separator",
                    Step::ObjectEnd => "append_json_object_end",
                    _ => unreachable!(),
                };
                body.push_str(&format!("        {name}(&mut out)\n"));
                continue;
            }
            Step::Bool(value) => {
                body.push_str(&format!("        append_json_bool(&mut out, {value})\n"));
                continue;
            }
            Step::PageClose => {
                body.push_str("        page_close(&mut out)\n");
                continue;
            }
            Step::Null => {
                body.push_str("        append_json_null(&mut out)\n");
                continue;
            }
            Step::Integer(value) => {
                body.push_str(&format!("        append_json_i64(&mut out, {value})\n"));
                continue;
            }
            _ => {}
        }
        let (lit, call) = match st {
            Step::Raw(b) => (cave_lit(b), "put"),
            Step::Json(b) => (cave_lit(b), "append_json_string"),
            Step::MemberName(b) => (cave_lit(b), "append_json_member_name"),
            Step::Html(b) => (cave_lit(b), "append_html_text"),
            Step::PageOpen(b) => (cave_lit(b), "page_open"),
            _ => unreachable!(),
        };
        body.push_str(&format!(
            "        let t{i} = {lit}\n        {call}(&mut out, &t{i})\n"
        ));
    }
    format!(
        "use quartz::append_json_string\n\
         use quartz::append_json_member_name\n\
         use quartz::append_json_bool\n\
         use quartz::append_json_null\n\
         use quartz::append_json_i64\n\
         use quartz::append_json_array_start\n\
         use quartz::append_json_array_separator\n\
         use quartz::append_json_array_end\n\
         use quartz::append_json_object_start\n\
         use quartz::append_json_object_separator\n\
         use quartz::append_json_object_end\n\
         use quartz::append_html_text\n\
         use quartz::page_open\n\
         use quartz::page_close\n\
         use fs::write_all\n\
         \n\
         // Append trusted markup/syntax bytes unchanged.\n\
         fn put(out: &mut bytes, s: &str) {{\n\
         \x20   var i = 0\n\
         \x20   while i < len(s) {{\n\
         \x20       push(out, s[i])\n\
         \x20       i = i + 1\n\
         \x20   }}\n\
         }}\n\
         \n\
         fn main() -> i32 {{\n\
         \x20   var out: bytes = seq_new()\n\
         \x20   var r = 0\n\
         \x20   while r < {reps} {{\n\
         {body}\
         \x20       r = r + 1\n\
         \x20   }}\n\
         \x20   if !write_all(1, &out) {{\n\
         \x20       return 1\n\
         \x20   }}\n\
         \x20   return 0\n\
         }}\n"
    )
}

#[test]
fn json_object_delimiters_append_and_compose() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let got = run_steps(
        "objects",
        &[
            Step::Raw(b"prefix:"),
            Step::ObjectStart,
            Step::ObjectEnd,
            Step::ObjectStart,
            Step::MemberName(b"quote\"\\\n"),
            Step::Json(b"value"),
            Step::ObjectSeparator,
            Step::MemberName(b"count"),
            Step::Integer("42"),
            Step::ObjectEnd,
        ],
        1,
    );
    assert_bytes(
        &got,
        b"prefix:{}{\"quote\\\"\\\\\\n\":\"value\",\"count\":42}",
    );
    if have_python3() {
        let parsed = Command::new("python3")
            .args([
                "-c",
                "import json,sys; assert json.loads(sys.argv[1]) == {}; assert json.loads(sys.argv[2]) == {'quote\"\\\\\\n': 'value', 'count': 42}",
                std::str::from_utf8(&got[b"prefix:".len()..b"prefix:{}".len()]).unwrap(),
                std::str::from_utf8(&got[b"prefix:{}".len()..]).unwrap(),
            ])
            .output()
            .unwrap();
        assert!(
            parsed.status.success(),
            "JSON parsing failed: {}",
            String::from_utf8_lossy(&parsed.stderr)
        );
    }
}

#[test]
fn json_object_delimiters_reject_wrong_buffer_type() {
    for f in [
        "append_json_object_start",
        "append_json_object_separator",
        "append_json_object_end",
    ] {
        let s = Scratch::new("object-type-error");
        let src = format!("use quartz::{f}\nfn main() -> i32 {{\n    var n: i32 = 0\n    {f}(&mut n)\n    return 0\n}}\n");
        let (out, _) = build(&s, &src, &[]);
        assert!(!out.status.success(), "{f} accepted an i32 buffer");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("expected `&mut [u8]`"),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn json_array_delimiters_append_and_compose() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let got = run_steps(
        "arrays",
        &[
            Step::Raw(b"prefix:"),
            Step::ArrayStart,
            Step::ArrayEnd,
            Step::ArrayStart,
            Step::Bool(true),
            Step::ArraySeparator,
            Step::Json(b"a\n"),
            Step::ArraySeparator,
            Step::Null,
            Step::ArrayEnd,
        ],
        1,
    );
    assert_bytes(&got, b"prefix:[][true,\"a\\n\",null]");
    if have_python3() {
        let parsed = Command::new("python3").args([
            "-c", "import json,sys; assert json.loads(sys.argv[1]) == []; assert json.loads(sys.argv[2]) == [True, 'a\\n', None]",
            std::str::from_utf8(&got[b"prefix:".len()..b"prefix:[]".len()]).unwrap(),
            std::str::from_utf8(&got[b"prefix:[]".len()..]).unwrap(),
        ]).output().unwrap();
        assert!(
            parsed.status.success(),
            "JSON parsing failed: {}",
            String::from_utf8_lossy(&parsed.stderr)
        );
    }
}

#[test]
fn json_array_delimiters_reject_wrong_buffer_type() {
    if !have_cc() {
        return;
    }
    for f in [
        "append_json_array_start",
        "append_json_array_separator",
        "append_json_array_end",
    ] {
        let s = Scratch::new("array-type-error");
        let src = format!("use quartz::{f}\nfn main() -> i32 {{\n    var n: i32 = 0\n    {f}(&mut n)\n    return 0\n}}\n");
        let (out, _) = build(&s, &src, &[]);
        assert!(!out.status.success(), "{f} accepted an i32 buffer");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("expected `&mut [u8]`"),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn runnable_object_example_preserves_values() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let s = Scratch::new("object-example");
    let example =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/quartz_json_object.cave");
    let src = std::fs::read_to_string(example).unwrap();
    let (out, exe) = build(&s, &src, &[]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(exe).output().unwrap();
    assert!(run.status.success());
    assert_bytes(
        &run.stdout,
        "{\"name\\n\":\"café ☃\\n\\u0000\\\"\\\\\",\"count\":-42,\"active\":true,\"missing\":null}"
            .as_bytes(),
    );
    if !have_python3() {
        eprintln!("skipping independent JSON parsing: python3 unavailable");
        return;
    }
    let parsed = Command::new("python3")
        .args(["-c", "import json,sys; assert json.loads(sys.argv[1]) == {'name\\n': 'café ☃\\n\\x00\"\\\\', 'count': -42, 'active': True, 'missing': None}", std::str::from_utf8(&run.stdout).unwrap()])
        .output().unwrap();
    assert!(
        parsed.status.success(),
        "independent JSON parser failed: {}",
        String::from_utf8_lossy(&parsed.stderr)
    );
}

#[test]
fn json_member_names_escape_and_preserve_prefix() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let got = run_steps(
        "member-names",
        &[
            Step::Raw(b"prefix:{"),
            Step::MemberName(b""),
            Step::Raw(b"null,"),
            Step::MemberName(b"a\"\\b"),
            Step::Raw(b"true,"),
            Step::MemberName(b"\0\n\x1f"),
            Step::Raw(b"false,"),
            Step::MemberName("caf\u{e9} \u{2603} </script>".as_bytes()),
            Step::Raw(b"null}"),
        ],
        1,
    );
    assert_bytes(
        &got,
        "prefix:{\"\":null,\"a\\\"\\\\b\":true,\"\\u0000\\n\\u001f\":false,\"caf\u{e9} \u{2603} </script>\":null}".as_bytes(),
    );
}

#[test]
fn json_boolean_and_null_append_and_compose() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    for (step, expected) in [
        (Step::Bool(true), &b"prefix:true"[..]),
        (Step::Bool(false), &b"prefix:false"[..]),
        (Step::Null, &b"prefix:null"[..]),
    ] {
        assert_bytes(
            &run_steps("literal-prefix", &[Step::Raw(b"prefix:"), step], 1),
            expected,
        );
    }
    let json = run_steps(
        "literal-json",
        &[
            Step::Raw(b"["),
            Step::Bool(true),
            Step::Raw(b","),
            Step::Bool(false),
            Step::Raw(b","),
            Step::Null,
            Step::Raw(b","),
            Step::Json(b"hello\n"),
            Step::Raw(b"]"),
        ],
        1,
    );
    assert_bytes(&json, b"[true,false,null,\"hello\\n\"]");
    if !have_python3() {
        eprintln!("skipping independent JSON parsing: python3 unavailable");
        return;
    }
    let parsed = Command::new("python3")
        .args([
            "-c",
            "import json,sys; assert json.loads(sys.argv[1]) == [True, False, None, 'hello\\n']",
            std::str::from_utf8(&json).unwrap(),
        ])
        .output()
        .expect("python3 is required for independent JSON parsing");
    assert!(
        parsed.status.success(),
        "independent JSON parser failed: {}",
        String::from_utf8_lossy(&parsed.stderr)
    );
}

#[test]
fn json_i64_exact_tokens_append_to_existing_bytes() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let got = run_steps(
        "json-i64",
        &[
            Step::Raw(b"["),
            Step::Integer("0"),
            Step::Raw(b","),
            Step::Integer("42"),
            Step::Raw(b","),
            Step::Integer("0 - 42"),
            Step::Raw(b","),
            Step::Integer("0 - 9223372036854775807 - 1"),
            Step::Raw(b","),
            Step::Integer("9223372036854775807"),
            Step::Raw(b"]"),
        ],
        1,
    );
    assert_bytes(&got, b"[0,42,-42,-9223372036854775808,9223372036854775807]");
}

/// Build `src` against Quartz with `cave build --dep quartz=...` plus `extra`
/// driver arguments. Returns the build output and the executable path.
fn build(s: &Scratch, src: &str, extra: &[&str]) -> (Output, PathBuf) {
    let prog = s.write("main.cave", src);
    let exe = s.dir.join("prog");
    let out = Command::new(cave_bin())
        .arg("build")
        .arg("--dep")
        .arg(format!("quartz={}", quartz_src().display()))
        .args(extra)
        .arg(&prog)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("spawn cave");
    (out, exe)
}

/// Build and run a consumer; assert a clean build and exit, return stdout bytes.
fn run_steps(tag: &str, steps: &[Step], reps: u32) -> Vec<u8> {
    let s = Scratch::new(tag);
    let (out, exe) = build(&s, &consumer(steps, reps), &[]);
    assert!(
        out.status.success(),
        "cave build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(&exe).output().expect("run consumer");
    assert_eq!(
        run.status.code(),
        Some(0),
        "consumer failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    run.stdout
}

fn assert_bytes(got: &[u8], want: &[u8]) {
    assert!(
        got == want,
        "emitted bytes differ\n got: {:?}\nwant: {:?}",
        String::from_utf8_lossy(got),
        String::from_utf8_lossy(want)
    );
}

/// The JSON escape for each byte 0x00..=0x1F, written out by hand (independent of
/// the Cave implementation): short escapes for BS/HT/LF/FF/CR, `\u00xx` otherwise.
const JSON_CONTROL: [&str; 32] = [
    "\\u0000", "\\u0001", "\\u0002", "\\u0003", "\\u0004", "\\u0005", "\\u0006", "\\u0007", "\\b",
    "\\t", "\\n", "\\u000b", "\\f", "\\r", "\\u000e", "\\u000f", "\\u0010", "\\u0011", "\\u0012",
    "\\u0013", "\\u0014", "\\u0015", "\\u0016", "\\u0017", "\\u0018", "\\u0019", "\\u001a",
    "\\u001b", "\\u001c", "\\u001d", "\\u001e", "\\u001f",
];

#[test]
fn json_string_empty_ordinary_multibyte_quotes_backslashes() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let got = run_steps(
        "json-basic",
        &[
            Step::Json(b""),
            Step::Raw(b","),
            Step::Json(b"hello world"),
            Step::Raw(b","),
            // 2-, 3- and 4-byte UTF-8 sequences pass through unchanged.
            Step::Json("caf\u{e9} \u{2603} \u{1f600}".as_bytes()),
            Step::Raw(b","),
            Step::Json(br#"say "hi" \ path\to\ "#),
            Step::Raw(b","),
            // `/`, DEL and HTML metacharacters are not JSON escapes.
            Step::Json(b"</script>&'/\x7f"),
        ],
        1,
    );
    let mut want: Vec<u8> = Vec::new();
    want.extend_from_slice(b"\"\",\"hello world\",");
    want.extend_from_slice("\"caf\u{e9} \u{2603} \u{1f600}\",".as_bytes());
    want.extend_from_slice(br#""say \"hi\" \\ path\\to\\ ","#);
    want.extend_from_slice(b"\"</script>&'/\x7f\"");
    assert_bytes(&got, &want);
    let back: Vec<String> =
        serde_like_split(&got).expect("each token must be a well-formed JSON string");
    assert_eq!(back.len(), 5);
}

/// Minimal independent JSON-string decoder for the comma-joined tokens above
/// (sanity check that the output is well-formed; the exact-bytes assertion is the
/// authority). Returns the decoded strings, or `None` on a malformed token.
fn serde_like_split(b: &[u8]) -> Option<Vec<String>> {
    let s = std::str::from_utf8(b).ok()?;
    let mut out = Vec::new();
    let mut it = s.chars().peekable();
    loop {
        if it.next()? != '"' {
            return None;
        }
        let mut cur = String::new();
        loop {
            match it.next()? {
                '"' => break,
                '\\' => match it.next()? {
                    '"' => cur.push('"'),
                    '\\' => cur.push('\\'),
                    'n' => cur.push('\n'),
                    't' => cur.push('\t'),
                    'r' => cur.push('\r'),
                    'b' => cur.push('\u{8}'),
                    'f' => cur.push('\u{c}'),
                    'u' => {
                        let h: String = (0..4).filter_map(|_| it.next()).collect();
                        cur.push(char::from_u32(u32::from_str_radix(&h, 16).ok()?)?);
                    }
                    _ => return None,
                },
                c if (c as u32) < 0x20 => return None,
                c => cur.push(c),
            }
        }
        out.push(cur);
        match it.next() {
            None => return Some(out),
            Some(',') => {}
            Some(_) => return None,
        }
    }
}

#[test]
fn json_string_escapes_every_control_byte_including_nul() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    // Every byte 0x00..=0x1F, with NUL embedded mid-text and at both ends.
    let mut text: Vec<u8> = (0u8..0x20).collect();
    text.extend_from_slice(b"a\0b\0");
    let got = run_steps("json-ctl", &[Step::Json(&text)], 1);
    let mut want = String::from("\"");
    for e in JSON_CONTROL {
        want.push_str(e);
    }
    want.push_str("a\\u0000b\\u0000\"");
    assert_bytes(&got, want.as_bytes());
    // No raw control byte survives in the token.
    assert!(got.iter().all(|&c| c >= 0x20));
    let back = serde_like_split(&got).expect("well-formed");
    assert_eq!(back[0].as_bytes(), &text[..], "decodes back to the input");
}

#[test]
fn html_text_list_is_bounded_and_preserves_buffer() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let s = Scratch::new("html-list");
    let src = r#"
use quartz::append_html_text_list
use fs::write_all
fn main() -> i32 {
    var out: bytes = seq_new()
    push(out, 33 as u8)
    var empty: [str] = seq_new()
    if append_html_text_list(&mut out, &empty, 9) { return 1 }
    if append_html_text_list(&mut out, &empty, 0 - 1) { return 2 }
    if !append_html_text_list(&mut out, &empty, 10) { return 3 }
    var values: [str] = seq_new()
    let text = "<script>&\"'\0é</script>"
    let blank = ""
    push(values, text)
    push(values, blank)
    if append_html_text_list(&mut out, &values, 86) { return 4 }
    if !append_html_text_list(&mut out, &values, 87) { return 5 }
    if !write_all(1, &out) { return 6 }
    return 0
}
"#;
    let (out, exe) = build(&s, src, &[]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(exe).output().unwrap();
    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_bytes(
        &run.stdout,
        "!<ul></ul><ul><li>&lt;script&gt;&amp;&quot;&#39;�é&lt;/script&gt;</li><li></li></ul>"
            .as_bytes(),
    );
}

#[test]
fn html_text_elements_escape_and_reject_unsupported_tags() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let s = Scratch::new("html-elements");
    let src = r#"
use quartz::append_html_text_element
use fs::write_all
fn main() -> i32 {
    var out: bytes = seq_new()
    let p = "p"
    let span = "span"
    let div = "div"
    let plain = "ordinary"
    let empty = ""
    let text = "café ☃ <b>&\"'\0</b>"
    if !append_html_text_element(&mut out, &p, &plain) { return 1 }
    if !append_html_text_element(&mut out, &span, &empty) { return 2 }
    if !append_html_text_element(&mut out, &div, &text) { return 3 }
    let bad = "script"
    let attr = "p class=evil"
    let markup = "<p>"
    let upper = "P"
    let none = ""
    if append_html_text_element(&mut out, &bad, &plain) { return 4 }
    if append_html_text_element(&mut out, &attr, &plain) { return 5 }
    if append_html_text_element(&mut out, &markup, &plain) { return 6 }
    if append_html_text_element(&mut out, &upper, &plain) { return 7 }
    if append_html_text_element(&mut out, &none, &plain) { return 8 }
    if !write_all(1, &out) { return 9 }
    return 0
}
"#;
    let (out, exe) = build(&s, src, &[]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(exe).output().unwrap();
    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_bytes(
        &run.stdout,
        "<p>ordinary</p><span></span><div>café ☃ &lt;b&gt;&amp;&quot;&#39;�&lt;/b&gt;</div>"
            .as_bytes(),
    );
}

#[test]
fn page_framing_escapes_headings_and_appends() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let got = run_steps(
        "page-frame",
        &[
            Step::Raw(b"prefix|"),
            Step::PageOpen(b"Records"),
            Step::Raw(b"content"),
            Step::PageClose,
            Step::PageOpen(b""),
            Step::PageClose,
            Step::PageOpen(b"<&>\"'\0"),
            Step::PageClose,
            Step::Raw(b"|suffix"),
        ],
        1,
    );
    let want = concat!(
        "prefix|<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Records</title></head><body>\n<h1>Records</h1>\ncontent</body></html>\n",
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title></title></head><body>\n<h1></h1>\n</body></html>\n",
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>&lt;&amp;&gt;&quot;&#39;�</title></head><body>\n<h1>&lt;&amp;&gt;&quot;&#39;�</h1>\n</body></html>\n|suffix"
    );
    assert_bytes(&got, want.as_bytes());
}

/// Build and run a standalone program; assert success, return stdout bytes.
fn run_program(tag: &str, src: &str) -> Vec<u8> {
    let s = Scratch::new(tag);
    let (out, exe) = build(&s, src, &[]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(exe).output().unwrap();
    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    run.stdout
}

/// Shared helpers for the bounded framing programs: `prefix` builds a nonempty
/// buffer, `untouched` checks that it still holds exactly those bytes.
const BOUNDED_HELPERS: &str = r#"
use quartz::page_open
use quartz::page_close
use quartz::page_open_bounded
use quartz::page_close_bounded
use fs::write_all
fn prefix() -> bytes {
    var out: bytes = seq_new()
    push(out, 80 as u8)
    push(out, 58 as u8)
    return out
}
fn untouched(out: &bytes) -> bool {
    if len(out) != 2 { return false }
    return out[0] == 80 && out[1] == 58
}
"#;

/// Independent expectation for the escaped heading.
fn html_escaped(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            '\'' => "&#39;".to_string(),
            '\0' => "\u{fffd}".to_string(),
            c => c.to_string(),
        })
        .collect()
}

#[test]
fn bounded_page_framing_enforces_total_limit_without_mutation() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    // The prefix is 2 bytes. Opening "H" needs 89 + 2 more, 93 in total; closing
    // needs 15 more, 17 in total. Limits 0 and 1 are below the existing prefix.
    // Every refusal is followed by a check that the buffer is unchanged.
    let mut body = String::from("let h = \"H\"\n var a = prefix()\n var b = prefix()\n");
    let mut code = 1;
    for limit in ["92", "2", "1", "0", "0 - 1", "0 - 2147483647 - 1"] {
        body.push_str(&format!(
            "if page_open_bounded(&mut a, &h, {limit}) {{ return {code} }}\n\
             if !untouched(&a) {{ return {} }}\n",
            code + 1
        ));
        code += 2;
    }
    for limit in ["16", "2", "1", "0", "0 - 1", "0 - 2147483647 - 1"] {
        body.push_str(&format!(
            "if page_close_bounded(&mut b, {limit}) {{ return {code} }}\n\
             if !untouched(&b) {{ return {} }}\n",
            code + 1
        ));
        code += 2;
    }
    body.push_str(
        r#"
    if !page_open_bounded(&mut a, &h, 93) { return 100 }
    if !page_close_bounded(&mut b, 17) { return 101 }
    var c = prefix()
    if !page_open_bounded(&mut c, &h, 2147483647) { return 102 }
    if !page_close_bounded(&mut c, 2147483647) { return 103 }
    if !write_all(1, &a) { return 104 }
    if !write_all(1, &b) { return 105 }
    if !write_all(1, &c) { return 106 }
    return 0
"#,
    );
    let src = format!("{BOUNDED_HELPERS}\nfn main() -> i32 {{\n{body}}}\n");
    let open =
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>H</title></head><body>\n<h1>H</h1>\n";
    let close = "</body></html>\n";
    let want = format!("P:{open}P:{close}P:{open}{close}");
    assert_bytes(&run_program("bounded-limits", &src), want.as_bytes());
}

#[test]
fn bounded_page_framing_matches_unbounded_with_exact_escaped_sizes() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    // Each escape class appears alone, so one wrong size cannot hide another.
    let headings = [
        "",
        "Records",
        "&",
        "<",
        ">",
        "\"",
        "'",
        "\0",
        "\u{e9}",
        "\u{2603}",
        "\u{1f600}",
        "</title><script>&amp;\"'\0caf\u{e9} \u{2603} \u{1f600}\0",
    ];
    let mut body = String::new();
    let mut want = String::new();
    for heading in headings {
        let escaped = html_escaped(heading);
        let page = format!(
            "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>{escaped}</title></head><body>\n<h1>{escaped}</h1>\n"
        );
        let open_limit = 2 + page.len();
        let close_limit = open_limit + 15;
        // One byte short, and room for the escaped heading only once.
        let mut shorts = vec![open_limit - 1];
        if !escaped.is_empty() {
            shorts.push(2 + 89 + escaped.len());
        }
        body.push_str(&format!(
            "{{\n let h = {}\n var a = prefix()\n page_open(&mut a, &h)\n page_close(&mut a)\n var b = prefix()\n",
            cave_lit(heading.as_bytes())
        ));
        for short in shorts {
            body.push_str(&format!(
                "if page_open_bounded(&mut b, &h, {short}) {{ return 1 }}\n\
                 if !untouched(&b) {{ return 2 }}\n"
            ));
        }
        body.push_str(&format!(
            "if !page_open_bounded(&mut b, &h, {open_limit}) {{ return 3 }}\n\
             if page_close_bounded(&mut b, {}) {{ return 4 }}\n\
             if len(b) != {open_limit} {{ return 5 }}\n\
             if !page_close_bounded(&mut b, {close_limit}) {{ return 6 }}\n\
             if !write_all(1, &a) {{ return 7 }}\n\
             if !write_all(1, &b) {{ return 8 }}\n}}\n",
            close_limit - 1
        ));
        // The unbounded buffer, then the bounded one.
        let full = format!("P:{page}</body></html>\n");
        want.push_str(&full);
        want.push_str(&full);
    }
    let src = format!("{BOUNDED_HELPERS}\nfn main() -> i32 {{\n{body}return 0\n}}\n");
    assert_bytes(&run_program("bounded-match", &src), want.as_bytes());
}

#[test]
fn html_text_metacharacters_entities_nul_and_multibyte() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let got = run_steps(
        "html-basic",
        &[
            Step::Html(b""),
            Step::Raw(b"|"),
            Step::Html(b"plain text"),
            Step::Raw(b"|"),
            Step::Html(br#"<script>alert("x" & 'y')</script>"#),
            Step::Raw(b"|"),
            // Entity-like input is text: escaped again, never passed through.
            Step::Html(b"&amp; &lt;b&gt; &#39; &#x26;"),
            Step::Raw(b"|"),
            // NUL becomes U+FFFD; other controls, `\`, `/`, `=`, backtick and
            // multibyte UTF-8 are preserved.
            Step::Html("\0a\0\t\n\\/=`\u{e9}\u{2603}\u{1f600}".as_bytes()),
        ],
        1,
    );
    let mut want: Vec<u8> = Vec::new();
    want.extend_from_slice(b"|plain text|");
    want.extend_from_slice(b"&lt;script&gt;alert(&quot;x&quot; &amp; &#39;y&#39;)&lt;/script&gt;|");
    want.extend_from_slice(b"&amp;amp; &amp;lt;b&amp;gt; &amp;#39; &amp;#x26;|");
    want.extend_from_slice("\u{fffd}a\u{fffd}\t\n\\/=`\u{e9}\u{2603}\u{1f600}".as_bytes());
    assert_bytes(&got, &want);
    assert!(!got.contains(&0), "no NUL in HTML output");
}

#[test]
fn composed_json_object_and_html_fragment_exact_bytes() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let name = "O'Brien <ops> & \"team\" \u{2603}".as_bytes();
    let note = b"line1\nline2\t\\end\0";
    let json = run_steps(
        "compose-json",
        &[
            Step::Raw(b"{\"name\":"),
            Step::Json(name),
            Step::Raw(b",\"note\":"),
            Step::Json(note),
            Step::Raw(b",\"empty\":"),
            Step::Json(b""),
            Step::Raw(b"}"),
        ],
        1,
    );
    assert_bytes(
        &json,
        "{\"name\":\"O'Brien <ops> & \\\"team\\\" \u{2603}\",\
         \"note\":\"line1\\nline2\\t\\\\end\\u0000\",\"empty\":\"\"}"
            .as_bytes(),
    );
    let html = run_steps(
        "compose-html",
        &[
            Step::Raw(b"<ul class=\"people\"><li>"),
            Step::Html(name),
            Step::Raw(b"</li><li>"),
            Step::Html(note),
            Step::Raw(b"</li><li>"),
            Step::Html(b""),
            Step::Raw(b"</li></ul>"),
        ],
        1,
    );
    assert_bytes(
        &html,
        "<ul class=\"people\"><li>O&#39;Brien &lt;ops&gt; &amp; &quot;team&quot; \u{2603}\
         </li><li>line1\nline2\t\\end\u{fffd}</li><li></li></ul>"
            .as_bytes(),
    );
}

/// The repeated-append fixture: a trusted prefix, then many alternating JSON and
/// HTML appends that grow the buffer through many reallocations.
const GROWTH_REPS: u32 = 400;
fn growth_steps() -> Vec<Step<'static>> {
    vec![
        Step::Raw(b"P:"),
        Step::Json("a\"\\\0\x1f\u{e9}".as_bytes()),
        Step::Html(b"<&>\"'\0"),
        Step::Raw(b";"),
    ]
}

fn growth_expected() -> Vec<u8> {
    let one: Vec<u8> = [
        &b"P:"[..],
        "\"a\\\"\\\\\\u0000\\u001f\u{e9}\"".as_bytes(),
        "&lt;&amp;&gt;&quot;&#39;\u{fffd}".as_bytes(),
        b";",
    ]
    .concat();
    one.repeat(GROWTH_REPS as usize)
}

#[test]
fn repeated_appends_preserve_prefix_across_growth() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let got = run_steps("growth", &growth_steps(), GROWTH_REPS);
    let want = growth_expected();
    assert!(want.len() > 16_000, "fixture forces many growth steps");
    assert_bytes(&got, &want);
}

/// Whether the C compiler can build and run an ASan+UBSan executable here.
fn have_sanitizers() -> bool {
    let s = Scratch::new("san-probe");
    let c = s.write("p.c", "int main(void){return 0;}\n");
    let exe = s.dir.join("p");
    let ok = Command::new(cc())
        .args(["-fsanitize=address,undefined"])
        .arg(&c)
        .arg("-o")
        .arg(&exe)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    ok && Command::new(&exe)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[test]
fn growth_fixture_is_sanitizer_clean_under_both_placements() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    if !have_sanitizers() {
        eprintln!("skipping: ASan/UBSan unavailable for this C compiler");
        return;
    }
    let src = consumer(&growth_steps(), GROWTH_REPS);
    for strat in ["heap", "data-stack-all"] {
        let s = Scratch::new(&format!("growth-san-{strat}"));
        let (out, exe) = build(
            &s,
            &src,
            &[
                "--experimental-placement",
                strat,
                "--copt",
                "-fsanitize=address,undefined",
                "--copt",
                "-fno-sanitize-recover=undefined",
                "--copt",
                "-g",
            ],
        );
        assert!(
            out.status.success(),
            "sanitized cave build ({strat}) failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let run = Command::new(&exe)
            .env("ASAN_OPTIONS", "detect_leaks=1:abort_on_error=0")
            .output()
            .expect("run sanitized");
        assert_eq!(
            run.status.code(),
            Some(0),
            "sanitizer reported an error ({strat}):\n{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert_bytes(&run.stdout, &growth_expected());
    }
}

#[test]
fn appenders_require_validated_str_input() {
    // Raw `bytes` carry no UTF-8 obligation, so they must not be accepted as the
    // text argument: the `&str` boundary is enforced by the type checker.
    for f in [
        "append_json_string",
        "append_json_member_name",
        "append_html_text",
    ] {
        let s = Scratch::new("str-boundary");
        let src = format!(
            "use quartz::{f}\n\
             fn main() -> i32 {{\n\
             \x20   var out: bytes = seq_new()\n\
             \x20   var raw: bytes = seq_new()\n\
             \x20   push(raw, 255 as u8)\n\
             \x20   {f}(&mut out, &raw)\n\
             \x20   return 0\n\
             }}\n"
        );
        let (out, _exe) = build(&s, &src, &[]);
        assert!(
            !out.status.success(),
            "{f} accepted `&bytes` text:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("str"), "type error names `str`: {err}");
    }
}

#[test]
fn template_closing_tag_limit_counts_escaped_output() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let src = r#"
use quartz::render_template
use quartz::TemplateError
use std::Result
use fs::write_all
fn main() -> i32 {
    var names: [str] = seq_new()
    var values: [str] = seq_new()
    let name = "x"
    let value = "&"
    push(names, name)
    push(values, value)
    let template = "<p>{{x}}</p>"
    match render_template(&template, &names, &values, 12) {
        Ok(out) => { if !write_all(1, &out) { return 1 } }
        Err(e) => { return 2 }
    }
    match render_template(&template, &names, &values, 11) {
        Ok(out) => { return 3 }
        Err(e) => { match e { Limit(o) => { if o != 8 { return 4 } } InvalidLimit => { return 5 } Syntax(o) => { return 5 } Missing(o) => { return 5 } } }
    }
    return 0
}
"#;
    assert_bytes(
        &run_program("template-closing-tag-limit", src),
        b"<p>&amp;</p>",
    );
}

#[test]
fn template_interpolation_limit_counts_multibyte_output() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let s = Scratch::new("template-multibyte-limit");
    let src = r#"
use quartz::render_template
use quartz::TemplateError
use std::Result
use fs::write_all
fn main() -> i32 {
    var names: [str] = seq_new()
    var values: [str] = seq_new()
    let name = "x"
    let value = "é"
    push(names, name)
    push(values, value)
    let template = "abc{{x}}"
    match render_template(&template, &names, &values, 5) {
        Ok(out) => { if !write_all(1, &out) { return 1 } }
        Err(e) => { return 2 }
    }
    match render_template(&template, &names, &values, 4) {
        Ok(out) => { return 3 }
        Err(e) => { match e { Limit(o) => { if o != 3 { return 4 } } InvalidLimit => { return 5 } Syntax(o) => { return 5 } Missing(o) => { return 5 } } }
    }
    return 0
}
"#;
    let (out, exe) = build(&s, src, &[]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(exe).output().unwrap();
    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_bytes(&run.stdout, "abcé".as_bytes());
}

#[test]
fn template_literal_limit_counts_multibyte_output() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let s = Scratch::new("template-literal-multibyte-limit");
    let src = r#"
use quartz::render_template
use quartz::TemplateError
use std::Result
use fs::write_all
fn main() -> i32 {
    var names: [str] = seq_new()
    var values: [str] = seq_new()
    let template = "abcé"
    match render_template(&template, &names, &values, 5) {
        Ok(out) => { if !write_all(1, &out) { return 1 } }
        Err(e) => { return 2 }
    }
    match render_template(&template, &names, &values, 4) {
        Ok(out) => { return 3 }
        Err(e) => { match e { Limit(o) => { if o != 4 { return 4 } } InvalidLimit => { return 5 } Syntax(o) => { return 5 } Missing(o) => { return 5 } } }
    }
    return 0
}
"#;
    let (out, exe) = build(&s, src, &[]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(exe).output().unwrap();
    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_bytes(&run.stdout, b"abc\xc3\xa9");
}

#[test]
fn confined_templates_render_and_reject_invalid_input() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let s = Scratch::new("templates");
    let src = r#"
use quartz::render_template
use quartz::TemplateError
use std::Result
use fs::write_all
fn main() -> i32 {
    var names: [str] = seq_new()
    var values: [str] = seq_new()
    let name = "x"
    let value = "&<>\"'\0é"
    push(names, name)
    push(values, value)
    let template = "<p>{{x}}</p>"
    match render_template(&template, &names, &values, 100) {
        Ok(out) => { if !write_all(1, &out) { return 1 } }
        Err(e) => { return 2 }
    }
    let exact = "{{x}}"
    match render_template(&exact, &names, &values, 29) {
        Ok(out) => { if len(out) != 29 { return 3 } }
        Err(e) => { return 4 }
    }
    match render_template(&exact, &names, &values, 28) {
        Ok(out) => { return 5 }
        Err(e) => { match e { Limit(o) => { if o != 0 { return 6 } } InvalidLimit => { return 7 } Syntax(o) => { return 7 } Missing(o) => { return 7 } } }
    }
    let missing = "{{missing}}"
    match render_template(&missing, &names, &values, 100) {
        Ok(out) => { return 8 }
        Err(e) => { match e { Missing(o) => { if o != 0 { return 9 } } InvalidLimit => { return 10 } Syntax(o) => { return 10 } Limit(o) => { return 10 } } }
    }
    let bad = "<p title=\"x\">{{x}}</p>"
    match render_template(&bad, &names, &values, 100) {
        Ok(out) => { return 11 }
        Err(e) => { match e { Syntax(o) => { if o != 0 { return 12 } } InvalidLimit => { return 13 } Missing(o) => { return 13 } Limit(o) => { return 13 } } }
    }
    let unclosed = "<p>"
    match render_template(&unclosed, &names, &values, 100) {
        Ok(out) => { return 14 }
        Err(e) => { match e { Syntax(o) => { if o != 3 { return 15 } } InvalidLimit => { return 16 } Missing(o) => { return 16 } Limit(o) => { return 16 } } }
    }
    var malformed: [str] = seq_new()
    push(malformed, "{{x")
    push(malformed, "{{{x}}}")
    push(malformed, "{{}}")
    push(malformed, "{{x.y}}")
    push(malformed, "{{x}}}")
    push(malformed, "<p>{{x}}</div>")
    push(malformed, "</p>")
    push(malformed, "<p")
    push(malformed, "<script>{{x}}</script>")
    push(malformed, "<!--x-->")
    var i = 0
    while i < 10 {
        match render_template(&malformed[i], &names, &values, 100) {
            Ok(out) => { return 17 }
            Err(e) => { match e { Syntax(o) => {} InvalidLimit => { return 18 } Missing(o) => { return 18 } Limit(o) => { return 18 } } }
        }
        i = i + 1
    }
    match render_template(&exact, &names, &values, 0 - 1) {
        Ok(out) => { return 19 }
        Err(e) => { match e { InvalidLimit => {} Syntax(o) => { return 20 } Missing(o) => { return 20 } Limit(o) => { return 20 } } }
    }
    let repeated = "<div>{{x}}{{x}}</div>"
    match render_template(&repeated, &names, &values, 69) {
        Ok(out) => { if len(out) != 69 { return 21 } }
        Err(e) => { return 22 }
    }
    let empty = ""
    match render_template(&empty, &names, &values, 0) {
        Ok(out) => { if len(out) != 0 { return 23 } }
        Err(e) => { return 24 }
    }
    return 0
}
"#;
    let (out, exe) = build(&s, src, &[]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(exe).output().unwrap();
    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_bytes(&run.stdout, "<p>&amp;&lt;&gt;&quot;&#39;�é</p>".as_bytes());
}

/// A consumer block that copies `json` into `bytes`, parses it and runs one arm.
fn parse_block(json: &str, ok_arm: &str, err_arm: &str) -> String {
    format!(
        "{{\n let text = {}\n var b: bytes = seq_new()\n var i = 0\n while i < len(text) {{ push(b, text[i]); i = i + 1 }}\n match parse(&b) {{\n Ok(doc) => {{\n {ok_arm}\n }}\n Err(e) => {{\n {err_arm}\n }}\n }}\n}}\n",
        cave_lit(json.as_bytes())
    )
}

#[test]
fn reader_typed_u63_lookup() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    // `code` maps Missing to -1 and Other to -2; `Value` is returned as is.
    let mut src = String::from(
        r#"
use quartz::parse
use quartz::lookup_u63
use quartz::get_u63
use quartz::get_literal
use quartz::error_kind
use quartz::error_offset
fn code(v: quartz::U63Lookup) -> i64 {
    match v {
        Value(n) => { return n }
        Missing => { return 0 - 1 }
        Other => { return 0 - 2 }
    }
}
fn literal_code(v: quartz::Literal) -> i32 {
    match v {
        True => { return 1 }
        False => { return 2 }
        Null => { return 3 }
        Missing => { return 4 }
        Other => { return 5 }
    }
}
fn main() -> i32 {
"#,
    );
    const MISSING: &str = "0 - 1";
    const OTHER: &str = "0 - 2";
    // (name, typed outcome, get_u63 result, get_literal code)
    let expected = [
        ("zero", "0", "0", 5),
        ("pos", "42", "42", 5),
        ("max", "999999999999999999", "999999999999999999", 5),
        ("s", OTHER, MISSING, 5),
        ("digits", OTHER, MISSING, 5),
        ("t", OTHER, MISSING, 1),
        ("f", OTHER, MISSING, 2),
        ("n", OTHER, MISSING, 3),
        ("a", OTHER, MISSING, 5),
        ("o", OTHER, MISSING, 5),
        ("neg", OTHER, MISSING, 5),
        ("negzero", OTHER, MISSING, 5),
        ("frac", OTHER, MISSING, 5),
        ("exp", OTHER, MISSING, 5),
        ("upexp", OTHER, MISSING, 5),
        ("hidden", MISSING, MISSING, 4),
        ("absent", MISSING, MISSING, 4),
        ("ze", MISSING, MISSING, 4),
        ("zeros", MISSING, MISSING, 4),
    ];
    let mut checks = String::new();
    // Two passes over the same `Doc`: lookups repeat without consuming it.
    for pass in 0..2 {
        for (i, (name, typed, sentinel, literal)) in expected.iter().enumerate() {
            let k = format!("k{pass}x{i}");
            checks.push_str(&format!(
                "let {k} = \"{name}\"\n let {k}t: i64 = {typed}\n let {k}s: i64 = {sentinel}\n if code(lookup_u63(&doc, &{k})) != {k}t {{ return {} }}\n if get_u63(&doc, &{k}) != {k}s {{ return {} }}\n if literal_code(get_literal(&doc, &{k})) != {literal} {{ return {} }}\n",
                10 + i,
                40 + i,
                70 + i
            ));
        }
    }
    let members = [
        r#""zero":0"#,
        r#""pos":42"#,
        r#""max":999999999999999999"#,
        r#""s":"x""#,
        r#""digits":"7""#,
        r#""t":true"#,
        r#""f":false"#,
        r#""n":null"#,
        r#""a":[1]"#,
        r#""o":{"hidden":7}"#,
        r#""neg":-5"#,
        r#""negzero":-0"#,
        r#""frac":1.5"#,
        r#""exp":1e3"#,
        r#""upexp":2E+1"#,
    ];
    let mut reordered = members;
    reordered.reverse();
    for order in [members, reordered] {
        let json = format!("{{{}}}", order.join(","));
        src.push_str(&parse_block(&json, &checks, "return 2"));
    }
    // Tokens of 19 or more digits parse (ADR 0205), even when they would not fit
    // in i64, and are `Other` / -1 for the u63 lookups.
    for token in [
        "9223372036854775807",
        "1000000000000000000",
        "99999999999999999999999999999",
    ] {
        src.push_str(&parse_block(
            &format!("{{\"x\":{token}}}"),
            "let kx = \"x\"\n let other: i64 = 0 - 2\n let none: i64 = 0 - 1\n if code(lookup_u63(&doc, &kx)) != other { return 4 }\n if get_u63(&doc, &kx) != none { return 5 }",
            "return 3",
        ));
    }
    src.push_str("return 0\n}\n");

    let s = Scratch::new("reader-typed-u63");
    let (out, exe) = build(&s, &src, &[]);
    assert!(
        out.status.success(),
        "cave build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(exe).output().unwrap();
    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn reader_literal_lookup_and_regressions() {
    if !have_cc() {
        return;
    }
    let mut src = String::from(
        r#"
use quartz::parse
use quartz::get_literal
use quartz::get_u63
use quartz::error_kind
use quartz::error_offset
fn code(v: quartz::Literal) -> i32 {
    match v {
        True => { return 1 }
        False => { return 2 }
        Null => { return 3 }
        Missing => { return 4 }
        Other => { return 5 }
    }
}
fn main() -> i32 {
"#,
    );
    for json in [
        r#"{"t":true,"f":false,"n":null,"i":42,"s":"x","a":[true],"o":{"hidden":false}}"#,
        r#"{"o":{"hidden":false},"a":[true],"s":"x","i":42,"n":null,"f":false,"t":true}"#,
    ] {
        src.push_str(&format!("{{\n let text = {}\n var b: bytes = seq_new()\n var i = 0\n while i < len(text) {{ push(b, text[i]); i = i + 1 }}\n match parse(&b) {{\n Ok(doc) => {{\n", cave_lit(json.as_bytes())));
        for (name, code) in [
            ("t", 1),
            ("f", 2),
            ("n", 3),
            ("hidden", 4),
            ("i", 5),
            ("s", 5),
            ("a", 5),
            ("o", 5),
        ] {
            src.push_str(&format!("let k{code}{name} = \"{name}\"\n if code(get_literal(&doc, &k{code}{name})) != {code} {{ return 10 }}\n"));
        }
        src.push_str("let key = \"i\"\n if get_u63(&doc, &key) != 42 { return 11 }\n let non = \"t\"\n let missing: i64 = 0 - 1\n if get_u63(&doc, &non) != missing { return 12 }\n }\n Err(e) => { return 13 }\n }\n}\n");
    }
    let depth_ok = format!("{{\"x\":{}0{}}}", "[".repeat(63), "]".repeat(63));
    let depth_bad = format!("{{\"x\":{}0{}}}", "[".repeat(64), "]".repeat(64));
    let cases = [
        (r#"{"x":true,"x":false}"#.to_string(), 4, 10),
        (r#"{"\x":true}"#.to_string(), 7, 1),
        (r#"{"x":tru}"#.to_string(), 2, 5),
        (r#"{"x":fals"#.to_string(), 2, 5),
        (r#"{"x":nul}"#.to_string(), 2, 5),
        (r#"{"x":true}x"#.to_string(), 5, 10),
        (depth_bad, 6, 68),
    ];
    for (json, kind, offset) in cases {
        src.push_str(&format!("{{ let text = {}\n var b: bytes = seq_new()\n var i = 0\n while i < len(text) {{ push(b, text[i]); i = i + 1 }}\n match parse(&b) {{ Ok(doc) => {{ return 20 }} Err(e) => {{ if error_kind(e) != {kind} {{ return 21 }} if error_offset(e) != {offset} {{ return 22 }} }} }}\n}}\n", cave_lit(json.as_bytes())));
    }
    src.push_str(&format!("{{ let text = {}\n var b: bytes = seq_new()\n var i = 0\n while i < len(text) {{ push(b, text[i]); i = i + 1 }}\n match parse(&b) {{ Ok(doc) => {{ }} Err(e) => {{ return 23 }} }} }}\n return 0\n}}\n", cave_lit(depth_ok.as_bytes())));
    let s = Scratch::new("reader-literals");
    let (out, exe) = build(&s, &src, &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(exe).output().unwrap();
    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn bounded_json_appends_exact_bytes_and_preserves_refusals() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let mut fixtures: Vec<(Vec<u8>, Vec<u8>)> = vec![
        (vec![], vec![]),
        (b"\"".to_vec(), b"\\\"".to_vec()),
        (b"\\".to_vec(), b"\\\\".to_vec()),
        (b"/\x7f".to_vec(), b"/\x7f".to_vec()),
        ("é".as_bytes().to_vec(), "é".as_bytes().to_vec()),
        ("☃".as_bytes().to_vec(), "☃".as_bytes().to_vec()),
        ("😀".as_bytes().to_vec(), "😀".as_bytes().to_vec()),
    ];
    for (c, escaped) in JSON_CONTROL.iter().enumerate() {
        fixtures.push((vec![c as u8], escaped.as_bytes().to_vec()));
    }
    let mut body = String::new();
    let mut want = Vec::new();
    for (bounded, unbounded, colon) in [
        ("append_json_string_bounded", "append_json_string", false),
        (
            "append_json_member_name_bounded",
            "append_json_member_name",
            true,
        ),
    ] {
        for (input, escaped) in &fixtures {
            for prefix in [false, true] {
                let mut token = vec![b'"'];
                token.extend_from_slice(escaped);
                token.push(b'"');
                if colon {
                    token.push(b':');
                }
                let prefix_len = if prefix { 2 } else { 0 };
                let exact = prefix_len + token.len();
                let create = if prefix { "prefix()" } else { "seq_new()" };
                let untouched = if prefix {
                    "untouched(&b)"
                } else {
                    "len(b) == 0"
                };
                body.push_str(&format!(
                    "{{\n let s = {}\n var a: bytes = {create}\n var b: bytes = {create}\n\
                     {unbounded}(&mut a, &s)\n",
                    cave_lit(input)
                ));
                for limit in [
                    (exact - 1).to_string(),
                    "0 - 1".to_string(),
                    "0 - 2147483647 - 1".to_string(),
                    "0".to_string(),
                ] {
                    body.push_str(&format!(
                        "if {bounded}(&mut b, &s, {limit}) {{ return 1 }}\n\
                         if !({untouched}) {{ return 2 }}\n"
                    ));
                }
                body.push_str(&format!(
                    "if !{bounded}(&mut b, &s, {exact}) {{ return 3 }}\n\
                     if !write_all(1, &a) {{ return 4 }}\n\
                     if !write_all(1, &b) {{ return 5 }}\n\
                     var c: bytes = {create}\n\
                     if !{bounded}(&mut c, &s, 2147483647) {{ return 6 }}\n\
                     if !write_all(1, &c) {{ return 7 }}\n}}\n"
                ));
                for _ in 0..3 {
                    if prefix {
                        want.extend_from_slice(b"P:");
                    }
                    want.extend_from_slice(&token);
                }
            }
        }
    }
    let src = format!(
        "{BOUNDED_HELPERS}\nuse quartz::append_json_string\nuse quartz::append_json_member_name\n\
         use quartz::append_json_string_bounded\nuse quartz::append_json_member_name_bounded\n\
         fn main() -> i32 {{\n{body}return 0\n}}\n"
    );
    assert_bytes(&run_program("bounded-json", &src), &want);
}

#[test]
fn bounded_json_scalars_fit_and_compose() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let integers = [
        ("0", "0"),
        ("9", "9"),
        ("10", "10"),
        ("99", "99"),
        ("100", "100"),
        ("0 - 9", "-9"),
        ("0 - 10", "-10"),
        ("0 - 99", "-99"),
        ("0 - 100", "-100"),
        ("999999999999999999", "999999999999999999"),
        ("1000000000000000000", "1000000000000000000"),
        ("0 - 999999999999999999", "-999999999999999999"),
        ("0 - 1000000000000000000", "-1000000000000000000"),
        ("9223372036854775807", "9223372036854775807"),
        ("0 - 9223372036854775807 - 1", "-9223372036854775808"),
    ];
    let mut fixtures: Vec<(&str, &str, &str, &str)> = integers
        .iter()
        .map(|(value, expected)| {
            (
                "append_json_i64_bounded",
                "append_json_i64",
                *value,
                *expected,
            )
        })
        .collect();
    fixtures.extend([
        (
            "append_json_bool_bounded",
            "append_json_bool",
            "true",
            "true",
        ),
        (
            "append_json_bool_bounded",
            "append_json_bool",
            "false",
            "false",
        ),
        ("append_json_null_bounded", "append_json_null", "", "null"),
    ]);
    let mut body = String::new();
    let mut want = Vec::new();
    for (bounded, unbounded, value, expected) in fixtures {
        let arg = if value.is_empty() {
            String::new()
        } else {
            format!(", {value}")
        };
        for prefix in [false, true] {
            let create = if prefix { "prefix()" } else { "seq_new()" };
            let untouched = if prefix {
                "untouched(&b)"
            } else {
                "len(b) == 0"
            };
            let exact = expected.len() + if prefix { 2 } else { 0 };
            body.push_str(&format!(
                "{{ var a: bytes = {create}\n var b: bytes = {create}\n {unbounded}(&mut a{arg})\n"
            ));
            let mut limits = vec![
                (exact - 1).to_string(),
                "0".into(),
                "0 - 1".into(),
                "0 - 2147483647 - 1".into(),
            ];
            if prefix {
                limits.push("1".into());
            }
            if value == "false" {
                limits.push((exact - 1).to_string());
            }
            for limit in limits {
                body.push_str(&format!("if {bounded}(&mut b{arg}, {limit}) {{ return 1 }}\n if !({untouched}) {{ return 2 }}\n"));
            }
            body.push_str(&format!("if !{bounded}(&mut b{arg}, {exact}) {{ return 3 }}\n if !write_all(1, &a) {{ return 4 }}\n if !write_all(1, &b) {{ return 5 }}\n var c: bytes = {create}\n if !{bounded}(&mut c{arg}, 2147483647) {{ return 6 }}\n if !write_all(1, &c) {{ return 7 }}\n}}\n"));
            for _ in 0..3 {
                if prefix {
                    want.extend_from_slice(b"P:");
                }
                want.extend_from_slice(expected.as_bytes());
            }
        }
    }
    body.push_str(
        r#"
    {
        var b: bytes = seq_new()
        push(b, 123 as u8)
        let name = "n"
        let other = "s"
        let text = "x"
        if !append_json_member_name_bounded(&mut b, &name, 16) { return 8 }
        if append_json_i64_bounded(&mut b, 42, 6) { return 9 }
        if !append_json_i64_bounded(&mut b, 42, 16) { return 10 }
        push(b, 44 as u8)
        if !append_json_member_name_bounded(&mut b, &other, 16) { return 11 }
        if !append_json_string_bounded(&mut b, &text, 16) { return 12 }
        push(b, 125 as u8)
        if !write_all(1, &b) { return 13 }
    }
"#,
    );
    want.extend_from_slice(b"{\"n\":42,\"s\":\"x\"}");
    let src = format!("{BOUNDED_HELPERS}\nuse quartz::append_json_i64\nuse quartz::append_json_bool\nuse quartz::append_json_null\nuse quartz::append_json_i64_bounded\nuse quartz::append_json_bool_bounded\nuse quartz::append_json_null_bounded\nuse quartz::append_json_member_name_bounded\nuse quartz::append_json_string_bounded\nfn main() -> i32 {{\n{body}return 0\n}}\n");
    assert_bytes(&run_program("bounded-scalars", &src), &want);
}

/// ADR 0202: `append_json_f64` writes the shortest round-tripping text and
/// refuses NaN and the infinities; `lookup_f64` reads any JSON number back.
/// 300 pseudo-random doubles (from raw bits, plus edge values) are written
/// as one object, parsed back with Quartz and compared exactly (the sign of
/// zero too), and the text is checked independently by Python's `json`.
#[test]
fn json_f64_round_trips_through_quartz_and_python() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let mut vals: Vec<f64> = vec![
        0.0,
        -0.0,
        1.0,
        -2.5,
        0.1,
        1e21,
        1e-7,
        5e-324,
        f64::MAX,
        f64::MIN_POSITIVE,
        123456789.125,
    ];
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    while vals.len() < 300 {
        x = x
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let v = f64::from_bits(x);
        if v.is_finite() {
            vals.push(v);
        }
    }
    let mut src = String::from(
        "use quartz::parse\nuse quartz::lookup_f64\nuse quartz::append_json_f64\n\
         use quartz::append_json_object_start\nuse quartz::append_json_object_separator\n\
         use quartz::append_json_object_end\nuse quartz::append_json_member_name\n\
         use quartz::F64Lookup\n\
         fn same(r: F64Lookup, want: f64) -> bool {\n    match r {\n        Value(x) => {\n            \
         if x != want { return false }\n            if x == 0.0 { return (1.0 / x < 0.0) == (1.0 / want < 0.0) }\n            \
         return true\n        }\n        Missing => { return false }\n        Other => { return false }\n        \
         TooLarge => { return false }\n    }\n}\n\
         fn main() -> i32 {\n    var out: bytes = seq_new()\n    var vals: [f64] = seq_new()\n",
    );
    for v in &vals {
        src.push_str(&format!("    push(vals, {:.17e})\n", v));
    }
    src.push_str(
        "    let z = 0.0\n    if append_json_f64(&mut out, z / z) { return 2 }\n    \
         if append_json_f64(&mut out, 1.0 / z) { return 3 }\n    \
         if append_json_f64(&mut out, -1.0 / z) { return 4 }\n    \
         if len(out) != 0 { return 5 }\n    append_json_object_start(&mut out)\n",
    );
    for i in 0..vals.len() {
        if i > 0 {
            src.push_str("    append_json_object_separator(&mut out)\n");
        }
        src.push_str(&format!(
            "    append_json_member_name(&mut out, \"k{i}\")\n    \
             if !append_json_f64(&mut out, vals[{i}]) {{ return 6 }}\n"
        ));
    }
    src.push_str("    append_json_object_end(&mut out)\n    var bad = 0\n    match parse(&out) {\n        Ok(doc) => {\n");
    for i in 0..vals.len() {
        src.push_str(&format!(
            "            if !same(lookup_f64(&doc, \"k{i}\"), vals[{i}]) {{ bad += 1 }}\n"
        ));
    }
    src.push_str(
        "        }\n        Err(e) => { return 7 }\n    }\n    print(bad)\n    print(&out)\n    return 0\n}\n",
    );
    let s = Scratch::new("json-f64");
    let (out, exe) = build(&s, &src, &[]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(exe).output().unwrap();
    assert_eq!(run.status.code(), Some(0), "{run:?}");
    let text = String::from_utf8(run.stdout).unwrap();
    let (bad, json) = text.split_once('\n').unwrap();
    assert_eq!(bad, "0", "values that did not read back exactly");
    if !have_python3() {
        eprintln!("skipping independent JSON parsing: python3 unavailable");
        return;
    }
    let expected: Vec<String> = vals.iter().map(|v| format!("{:?}", v.to_bits())).collect();
    let script = "import json,struct,sys\n\
        d=json.loads(sys.argv[1])\n\
        want=sys.argv[2].split(',')\n\
        assert list(d)==['k%d'%i for i in range(len(want))]\n\
        for i,w in enumerate(want):\n    \
            got=struct.unpack('<Q',struct.pack('<d',d['k%d'%i]))[0]\n    \
            assert got==int(w),(i,d['k%d'%i])\n";
    let parsed = Command::new("python3")
        .args(["-c", script, json.trim_end(), &expected.join(",")])
        .output()
        .unwrap();
    assert!(
        parsed.status.success(),
        "independent JSON parser failed: {}",
        String::from_utf8_lossy(&parsed.stderr)
    );
}

/// ADR 0202: `lookup_f64` reads any top-level JSON number (sign, fraction,
/// exponent), reports `TooLarge` for `1E400` and `-1e400`, `Other` for a
/// string, `null` or array, and `Missing` for an absent name; `1e-400` is
/// `0.0` and `-0` keeps its sign. `lookup_u63` is unchanged. Also checks
/// `append_json_f64`'s refusals and text.
#[test]
fn json_lookup_f64_kinds() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let src = r#"use quartz::parse
use quartz::lookup_f64
use quartz::lookup_u63
use quartz::append_json_f64
use quartz::F64Lookup
use quartz::U63Lookup

fn show(r: F64Lookup) {
    match r {
        Value(x) => { print(x) }
        Missing => { print(-1) }
        Other => { print(-2) }
        TooLarge => { print(-3) }
    }
}

fn main() -> i32 {
    let src = "{\"a\": 7, \"b\": -2.5, \"c\": 1e-3, \"d\": 1E400, \"e\": \"x\", \"f\": null, \"g\": 1e-400, \"h\": -0, \"i\": 0.1, \"j\": [1.5], \"k\": 123456789012345678, \"l\": -1e400, \"m\": 12345678901234567890, \"n\": 10000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000}"
    var b: bytes = seq_new()
    var i = 0
    while i < len(src) {
        push(b, src[i])
        i += 1
    }
    match parse(&b) {
        Ok(doc) => {
            show(lookup_f64(&doc, "a"))
            show(lookup_f64(&doc, "b"))
            show(lookup_f64(&doc, "c"))
            show(lookup_f64(&doc, "d"))
            show(lookup_f64(&doc, "e"))
            show(lookup_f64(&doc, "f"))
            show(lookup_f64(&doc, "g"))
            show(lookup_f64(&doc, "h"))
            show(lookup_f64(&doc, "i"))
            show(lookup_f64(&doc, "j"))
            show(lookup_f64(&doc, "k"))
            show(lookup_f64(&doc, "l"))
            show(lookup_f64(&doc, "m"))
            show(lookup_f64(&doc, "n"))
            show(lookup_f64(&doc, "zz"))
            match lookup_u63(&doc, "a") {
                Value(v) => { print(v) }
                Missing => { print(-1) }
                Other => { print(-2) }
            }
        }
        Err(e) => { return 1 }
    }
    var out: bytes = seq_new()
    let z = 0.0
    print(append_json_f64(&mut out, 0.1 + 0.2))
    print(append_json_f64(&mut out, z / z))
    print(append_json_f64(&mut out, 1.0 / z))
    print(append_json_f64(&mut out, -1.0 / z))
    print(append_json_f64(&mut out, 1.0e21))
    print(&out)
    return 0
}
"#;
    let s = Scratch::new("json-lookup-f64");
    let (out, exe) = build(&s, src, &[]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(exe).output().unwrap();
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "7.0\n-2.5\n0.001\n-3\n-2\n-2\n0.0\n-0.0\n0.1\n-2\n123456789012345680.0\n-3\n12345678901234567000.0\n-3\n-1\n7\n\
         true\nfalse\nfalse\nfalse\ntrue\n0.300000000000000041e+21\n"
    );
}

/// Duplicate top-level keys are found by a sorted check (O(n log n)) instead
/// of comparing each key with every earlier one. The reported error is what
/// the left-to-right check gave: the first repeated key, at its own offset,
/// ahead of any error later in the document but after any error before it.
/// A 60,000-member document with a repeat at the end parses in well under a
/// second (the quadratic check took over a minute at 100,000).
#[test]
fn json_duplicate_keys_keep_their_precedence_and_scale() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let src = "use fs::read_stdin\nuse quartz::parse\nuse quartz::error_kind\nuse quartz::error_offset\n\
         fn main() -> i32 {\n    var b: bytes = seq_new()\n    match read_stdin(&mut b) {\n        Ok(n) => {}\n        \
         Err(e) => { return 1 }\n    }\n    match parse(&b) {\n        Ok(d) => { print(0) }\n        Err(e) => {\n            \
         print(error_kind(e))\n            print(error_offset(e))\n        }\n    }\n    return 0\n}\n";
    let s = Scratch::new("json-dup");
    let (out, exe) = build(&s, src, &[]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run_doc = |doc: &str| -> String {
        use std::io::Write;
        let mut child = Command::new(&exe)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(doc.as_bytes())
            .unwrap();
        let o = child.wait_with_output().unwrap();
        assert_eq!(o.status.code(), Some(0));
        String::from_utf8(o.stdout).unwrap()
    };
    // (document, kind, offset): 4 Duplicate, 2 Syntax, 5 Trailing, 7 EscapedKey.
    let cases: &[(&str, &str)] = &[
        (r#"{"a":1,"b":2,"a":3}"#, "4\n13\n"),
        // The first repeat in document order wins, not the first-sorted name.
        (r#"{"b":1,"a":2,"b":3,"a":4}"#, "4\n13\n"),
        (r#"{"z":1,"a":2,"a":3,"z":4}"#, "4\n13\n"),
        // A repeat before a later error is reported first ...
        (r#"{"a":1,"a":2,"c":01}"#, "4\n7\n"),
        (r#"{"a":1,"a":2} x"#, "4\n7\n"),
        (r#"{"a":1,"a":tru}"#, "4\n7\n"),
        (r#"{"a":1,"a":2,"b\n":1}"#, "4\n7\n"),
        // ... and an error before the repeat is reported instead.
        (r#"{"a":01,"a":2}"#, "2\n6\n"),
        (r#"{"a\x":1,"a":2,"a":3}"#, "7\n1\n"),
        (r#"{"a":1,"b":2}"#, "0\n"),
    ];
    for (doc, want) in cases {
        assert_eq!(&run_doc(doc), want, "{doc}");
    }
    let mut big = String::from("{");
    for i in 0..60_000 {
        big.push_str(&format!("\"k{i}\":{i},"));
    }
    let off = big.len();
    big.push_str("\"k123\":0}");
    let t = std::time::Instant::now();
    assert_eq!(run_doc(&big), format!("4\n{off}\n"));
    assert!(
        t.elapsed() < std::time::Duration::from_secs(20),
        "60,000 members took {:?}",
        t.elapsed()
    );
}

/// ADR 0203: `lookup_str` returns a top-level string member's strictly
/// decoded text. 400 pseudo-random strings (ASCII, controls, quotes,
/// backslashes, two-, three- and four-byte characters), each written by
/// Python's `json.dumps` with and without `ensure_ascii` (so `\u` escapes and
/// surrogate pairs appear), decode to exactly Python's text. Fixed cases
/// cover `Missing`, `Other`, `Invalid` with its offset, and an empty string.
#[test]
fn json_lookup_str_matches_python() {
    if !have_cc() || !have_python3() {
        eprintln!("skipping: needs a C compiler and python3");
        return;
    }
    let src = "use fs::read_stdin\nuse quartz::parse\nuse quartz::lookup_str\nuse quartz::StrLookup\n\
         fn show(r: StrLookup) {\n    match r {\n        Value(s) => {\n            print(len(s))\n            \
         print(&s)\n        }\n        Missing => { print(\"missing\") }\n        Other => { print(\"other\") }\n        \
         Invalid(o) => {\n            print(\"invalid\")\n            print(o)\n        }\n    }\n}\n\
         fn main() -> i32 {\n    var b: bytes = seq_new()\n    match read_stdin(&mut b) {\n        \
         Ok(n) => {}\n        Err(e) => { return 9 }\n    }\n    match parse(&b) {\n        Ok(doc) => {\n            \
         show(lookup_str(&doc, \"a\"))\n            show(lookup_str(&doc, \"b\"))\n            \
         show(lookup_str(&doc, \"c\"))\n            show(lookup_str(&doc, \"d\"))\n        }\n        \
         Err(e) => { print(\"parse-error\") }\n    }\n    return 0\n}\n";
    let s = Scratch::new("json-str");
    let (out, exe) = build(&s, src, &[]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run_doc = |doc: &[u8]| -> Vec<u8> {
        use std::io::Write;
        let mut child = Command::new(&exe)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(doc).unwrap();
        let o = child.wait_with_output().unwrap();
        assert_eq!(o.status.code(), Some(0));
        o.stdout
    };
    // Fixed cases. Since ADR 0206 `parse` itself rejects an invalid string,
    // so `Invalid` is not reached from a parsed `Doc`: the document with
    // `\x` and an unpaired `\ud800` is a parse error (offsets are pinned in
    // `json_parse_checks_every_string`), and without them it reads back.
    let fixed = br#"{"a":"","b":7,"c":"bad \x","d":"\ud800x"}"#;
    assert_eq!(String::from_utf8(run_doc(fixed)).unwrap(), "parse-error\n");
    let fixed = br#"{"a":"","b":7}"#;
    assert_eq!(
        String::from_utf8(run_doc(fixed)).unwrap(),
        "0\n\nother\nmissing\nmissing\n"
    );
    // Random strings, encoded and checked by Python.
    let script = r#"
import json, random, subprocess, sys
random.seed(20261211)
exe = sys.argv[1]
pool = [chr(c) for c in range(0x20, 0x7f)] + ['\x00', '\x01', '\x1f', '"', '\\', '/', '\n', '\t',
        'é', 'ࠀ', '￿', '﻿', '\U0001f600', '\U0010ffff', ' ']
for case in range(100):
    vals = [''.join(random.choice(pool) for _ in range(random.randint(0, 40))) for _ in range(4)]
    for ascii_only in (True, False):
        doc = '{' + ','.join('"%s":%s' % (k, json.dumps(v, ensure_ascii=ascii_only))
                             for k, v in zip('abcd', vals)) + '}'
        out = subprocess.run([exe], input=doc.encode('utf-8'), capture_output=True).stdout
        want = b''.join(b'%d\n' % len(v.encode('utf-8')) + v.encode('utf-8') + b'\n' for v in vals)
        assert out == want, (case, ascii_only, doc, out, want)
print('ok')
"#;
    let checked = Command::new("python3")
        .args(["-c", script, exe.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        checked.status.success() && checked.stdout == b"ok\n",
        "python check failed: {}",
        String::from_utf8_lossy(&checked.stderr)
    );
}

/// ADR 0204: a top-level name with a valid escape is decoded, so the escaped
/// spelling of a key is that key, and duplicates are found on decoded names.
/// A name that does not decode strictly is still `EscapedKey`.
#[test]
fn json_escaped_keys_are_decoded() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let src = "use fs::read_stdin\nuse quartz::parse\nuse quartz::lookup_str\nuse quartz::lookup_u63\n\
         use quartz::error_kind\nuse quartz::error_offset\nuse quartz::StrLookup\nuse quartz::U63Lookup\n\
         fn main() -> i32 {\n    var b: bytes = seq_new()\n    match read_stdin(&mut b) {\n        Ok(n) => {}\n        \
         Err(e) => { return 9 }\n    }\n    match parse(&b) {\n        Ok(doc) => {\n            print(\"ok\")\n            \
         match lookup_str(&doc, \"host\") {\n                Value(s) => { print(&s) }\n                Missing => { print(\"missing\") }\n                \
         Other => { print(\"other\") }\n                Invalid(o) => { print(o) }\n            }\n            \
         match lookup_u63(&doc, \"sent\") {\n                Value(v) => { print(v) }\n                Missing => { print(\"missing\") }\n                \
         Other => { print(\"other\") }\n            }\n        }\n        Err(e) => {\n            print(error_kind(e))\n            \
         print(error_offset(e))\n        }\n    }\n    return 0\n}\n";
    let s = Scratch::new("json-esc-key");
    let (out, exe) = build(&s, src, &[]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    // `~` stands for a backslash, built at runtime so no escape in this
    // source can be decoded by an editor or tool.
    let cases: &[(&str, &str)] = &[
        (r#"{"h~u006fst":"a","~u0073ent":5}"#, "ok\na\n5\n"),
        (r#"{"sent":1,"~u0073ent":2}"#, "4\n10\n"),
        (r#"{"~u0073ent":1,"sent":2}"#, "4\n15\n"),
        (r#"{"~x":1}"#, "7\n1\n"),
        (r#"{"~ud800":1}"#, "7\n1\n"),
        (r#"{"~ud83d~ude00":1,"host":"q"}"#, "ok\nq\nmissing\n"),
        (r#"{"ho~"st":"z","host":"y"}"#, "ok\ny\nmissing\n"),
    ];
    let bs = (92u8 as char).to_string();
    for (tmpl, want) in cases {
        use std::io::Write;
        let doc = tmpl.replace('~', &bs);
        let mut child = Command::new(&exe)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(doc.as_bytes())
            .unwrap();
        let o = child.wait_with_output().unwrap();
        assert_eq!(String::from_utf8_lossy(&o.stdout), *want, "{doc}");
    }
}

/// ADR 0206: `parse` checks every string strictly, nested ones included, and
/// reports a bad one as `Syntax` (kind 2) at the offending byte; an
/// unterminated string at its opening quote. A top-level name with a `\`
/// that does not decode is still `EscapedKey` (kind 7).
#[test]
fn json_parse_checks_every_string() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let src = "use fs::read_stdin\nuse quartz::parse\nuse quartz::error_kind\nuse quartz::error_offset\n\
         fn main() -> i32 {\n    var b: bytes = seq_new()\n    match read_stdin(&mut b) {\n        Ok(n) => {}\n        \
         Err(e) => { return 9 }\n    }\n    match parse(&b) {\n        Ok(doc) => { print(\"ok\") }\n        \
         Err(e) => {\n            print(error_kind(e))\n            print(error_offset(e))\n        }\n    }\n    return 0\n}\n";
    let s = Scratch::new("json-strict-strings");
    let (out, exe) = build(&s, src, &[]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    // `~` stands for a backslash, built at runtime.
    let cases: &[(&[u8], &str)] = &[
        (br#"{"a":["~x"]}"#, "2\n8\n"),
        (br#"{"a":{"k":"~ud800"}}"#, "2\n11\n"),
        (b"{\"a\":[1,\"x\x01\"]}", "2\n10\n"),
        (b"{\"a\":\"\xff\"}", "2\n6\n"),
        (b"{\"a\":[\"\xed\xa0\x80\"]}", "2\n7\n"),
        (br#"{"a":{"~q":1}}"#, "2\n8\n"),
        (b"{\"a\x01\":1}", "2\n3\n"),
        (b"{\"\xc0\x80\":1}", "2\n2\n"),
        (br#"{"~x":1}"#, "7\n1\n"),
        (br#"{"a":["x"#, "2\n6\n"),
        (
            br#"{"a":["~u00e9",{"~ud83d~ude00":"~n~"~/"}],"b":"~t"}"#,
            "ok\n",
        ),
        ("{\"a\":[\"é😀\"],\"é\":1}".as_bytes(), "ok\n"),
    ];
    for (tmpl, want) in cases {
        use std::io::Write;
        let doc: Vec<u8> = tmpl
            .iter()
            .map(|&c| if c == b'~' { 92 } else { c })
            .collect();
        let mut child = Command::new(&exe)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&doc).unwrap();
        let o = child.wait_with_output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&o.stdout),
            *want,
            "{}",
            String::from_utf8_lossy(&doc)
        );
    }
}

/// ADR 0207: `quartz::kind` names a top-level member's JSON kind, checked
/// against Python's types for random documents.
#[test]
fn json_kind_matches_python() {
    if !have_cc() || !have_python3() {
        eprintln!("skipping: needs a C compiler and python3");
        return;
    }
    let src = "use fs::read_stdin\nuse quartz::parse\nuse quartz::kind\nuse quartz::Kind\n\
         fn show(k: Kind) {\n    match k {\n        Missing => { print(\"missing\") }\n        Null => { print(\"null\") }\n        \
         Bool(b) => { print(b) }\n        Number => { print(\"number\") }\n        String => { print(\"string\") }\n        \
         Array => { print(\"array\") }\n        Object => { print(\"object\") }\n    }\n}\n\
         fn main() -> i32 {\n    var b: bytes = seq_new()\n    match read_stdin(&mut b) {\n        Ok(n) => {}\n        \
         Err(e) => { return 9 }\n    }\n    match parse(&b) {\n        Ok(doc) => {\n            show(kind(&doc, \"a\"))\n            \
         show(kind(&doc, \"b\"))\n            show(kind(&doc, \"c\"))\n            show(kind(&doc, \"zz\"))\n        }\n        \
         Err(e) => { print(\"parse-error\") }\n    }\n    return 0\n}\n";
    let s = Scratch::new("json-kind");
    let (out, exe) = build(&s, src, &[]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let script = r#"
import json, random, subprocess, sys
random.seed(207)
exe = sys.argv[1]
vals = ['null', 'true', 'false', '0', '-0', '1.5e3', '1e400', '12345678901234567890', '"s"', '""',
        '[]', '[1,{"x":2}]', '{}', '{"k":[null]}', '"[1]"', '"{}"']
def kind(v):
    t = json.loads(v, parse_constant=float)
    if t is None: return 'null'
    if t is True: return 'true'
    if t is False: return 'false'
    if isinstance(t, (int, float)): return 'number'
    if isinstance(t, str): return 'string'
    return 'array' if isinstance(t, list) else 'object'
for case in range(300):
    keys = random.sample(['a', 'b', 'c', 'd'], random.randint(0, 4))
    chosen = {k: random.choice(vals) for k in keys}
    doc = '{' + ','.join('"%s" : %s' % (k, v) for k, v in chosen.items()) + '}'
    out = subprocess.run([exe], input=doc.encode(), capture_output=True).stdout.decode()
    want = ''.join((kind(chosen[k]) if k in chosen else 'missing') + '\n' for k in ['a', 'b', 'c', 'zz'])
    assert out == want, (doc, out, want)
print('ok')
"#;
    let checked = Command::new("python3")
        .args(["-c", script, exe.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        checked.status.success() && checked.stdout == b"ok\n",
        "python check failed: {}",
        String::from_utf8_lossy(&checked.stderr)
    );
}
