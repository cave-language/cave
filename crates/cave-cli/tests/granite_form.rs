//! Native tests for Granite's `application/x-www-form-urlencoded` decoder
//! (`parse_form` and the `form_*` accessors in `packages/granite/src/granite.cave`).
//!
//! One Cave fixture is built once per test binary with the shipped `cave` driver
//! (`cave build --dep granite=...`). It decodes stdin with limits argv[1]/argv[2]
//! and prints a canonical report to stdout; each test runs it and compares. Gated on
//! a C compiler: tests skip cleanly when none is available.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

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

/// Prints `err <code>` on rejection, else `ok <n>` then one `[name]=[value]` line per
/// field, then the `form_optional("user")` and `form_required("nick")` outcomes.
const FIXTURE: &str = r#"use args::count
use args::get
use fs::read
use term::write_out
use std::Option
use std::Result
use granite::append_str
use granite::append_bytes
use granite::append_decimal
use granite::parse_form
use granite::FormResult
use granite::form_len
use granite::form_name_at
use granite::form_value_at
use granite::form_optional
use granite::form_required

fn parse_int(b: &bytes) -> i32 {
    var v = 0
    var i = 0
    while i < len(b) {
        v = v * 10 + ((b[i] - 48) as i32)
        i = i + 1
    }
    return v
}

// The whole of stdin (the body is not passed in argv: `args::get` is quadratic in
// the argument length, which would dominate large-body timings).
fn read_stdin() -> bytes {
    var out: bytes = seq_new()
    var buf: bytes = seq_new()
    var k = 0
    while k < 4096 {
        push(buf, 0)
        k = k + 1
    }
    var done = false
    while !done {
        let n = read(0, &mut buf)
        if n <= 0 {
            done = true
        } else {
            var j = 0
            while j < (n as i32) {
                push(out, buf[j])
                j = j + 1
            }
        }
    }
    return out
}

fn main() -> i32 {
    if count() < 3 {
        return 2
    }
    var a2: bytes = seq_new()
    var a3: bytes = seq_new()
    let g2 = get(1, &mut a2)
    let g3 = get(2, &mut a3)
    if !g2 || !g3 {
        return 2
    }
    let body = read_stdin()
    var out: bytes = seq_new()
    match parse_form(&body, parse_int(&a2), parse_int(&a3)) {
        Rejected(code) => {
            let s = "err "
            append_str(&mut out, &s)
            append_decimal(&mut out, code as i64)
        }
        Parsed(f) => {
            let s = "ok "
            append_str(&mut out, &s)
            append_decimal(&mut out, form_len(&f) as i64)
            var i = 0
            while i < form_len(&f) {
                push(out, 10)
                push(out, 91)
                let nm = form_name_at(&f, i)
                append_bytes(&mut out, &nm)
                push(out, 93)
                push(out, 61)
                push(out, 91)
                let vl = form_value_at(&f, i)
                append_bytes(&mut out, &vl)
                push(out, 93)
                i = i + 1
            }
            push(out, 10)
            let nu = "user"
            match form_optional(&f, &nu) {
                Ok(o) => {
                    match o {
                        Some(v) => {
                            let t = "user=Some:"
                            append_str(&mut out, &t)
                            append_bytes(&mut out, &v)
                        }
                        None => {
                            let t = "user=None"
                            append_str(&mut out, &t)
                        }
                    }
                }
                Err(e) => {
                    let t = "user=Err:"
                    append_str(&mut out, &t)
                    append_decimal(&mut out, e as i64)
                }
            }
            push(out, 10)
            let nn = "nick"
            match form_required(&f, &nn) {
                Ok(v) => {
                    let t = "nick=Ok:"
                    append_str(&mut out, &t)
                    append_str(&mut out, &v)
                }
                Err(e) => {
                    let t = "nick=Err:"
                    append_str(&mut out, &t)
                    append_decimal(&mut out, e as i64)
                }
            }
        }
    }
    push(out, 10)
    let _w = write_out(&out)
    return 0
}
"#;

/// An importing module that builds a `Form` by hand (Cave has no field privacy) with
/// repeated names `user` and `nick`; the accessors must reject them, never first-match.
const FORGED: &str = r#"use term::write_out
use std::Option
use std::Result
use granite::append_str
use granite::append_bytes
use granite::append_decimal
use granite::Form
use granite::FormField
use granite::form_optional
use granite::form_required

fn field(n: &str, v: &str) -> FormField {
    var nb: bytes = seq_new()
    append_str(&mut nb, n)
    var vb: bytes = seq_new()
    append_str(&mut vb, v)
    return FormField { name: nb, value: vb }
}

fn opt(f: &Form, n: &str) -> bytes {
    var out: bytes = seq_new()
    append_str(&mut out, n)
    match form_optional(f, n) {
        Ok(o) => {
            match o {
                Some(v) => {
                    let t = " opt=Some:"
                    append_str(&mut out, &t)
                    append_bytes(&mut out, &v)
                }
                None => {
                    let t = " opt=None"
                    append_str(&mut out, &t)
                }
            }
        }
        Err(e) => {
            let t = " opt=Err:"
            append_str(&mut out, &t)
            append_decimal(&mut out, e as i64)
        }
    }
    match form_required(f, n) {
        Ok(v) => {
            let t = " req=Ok:"
            append_str(&mut out, &t)
            append_str(&mut out, &v)
        }
        Err(e) => {
            let t = " req=Err:"
            append_str(&mut out, &t)
            append_decimal(&mut out, e as i64)
        }
    }
    push(out, 10)
    return out
}

fn main() -> i32 {
    var fs: [FormField] = seq_new()
    let user = "user"
    let nick = "nick"
    let solo = "solo"
    let absent = "absent"
    let first = "first"
    let second = "second"
    let a = "a"
    let x = "x"
    push(fs, field(&user, &first))
    push(fs, field(&nick, &a))
    push(fs, field(&solo, &x))
    push(fs, field(&user, &second))
    push(fs, field(&nick, &a))
    let f = Form { fields: fs }
    var out: bytes = seq_new()
    let l1 = opt(&f, &user)
    append_bytes(&mut out, &l1)
    let l2 = opt(&f, &nick)
    append_bytes(&mut out, &l2)
    let l3 = opt(&f, &solo)
    append_bytes(&mut out, &l3)
    let l4 = opt(&f, &absent)
    append_bytes(&mut out, &l4)
    let _w = write_out(&out)
    return 0
}
"#;

/// Validate parsed and hand-built forms, then inspect their unchanged fields.
const ALLOWED_NAMES: &str = r#"use term::write_out
use std::Result
use granite::append_str
use granite::append_bytes
use granite::Form
use granite::FormField
use granite::FormResult
use granite::parse_form
use granite::form_allowed_names
use granite::form_len
use granite::form_name_at
use granite::form_value_at

fn field(n: &str, v: &str) -> FormField {
    var name: bytes = seq_new()
    var value: bytes = seq_new()
    append_str(&mut name, n)
    append_str(&mut value, v)
    return FormField { name: name, value: value }
}

fn report(f: &Form, allowed: &[bytes], out: &mut bytes) {
    match form_allowed_names(f, allowed) {
        Ok(b) => {
            if b { let t = "yes:"; append_str(&mut *out, &t) } else { let t = "no:"; append_str(&mut *out, &t) }
        }
        Err(e) => {
            if e == 4 { let t = "duplicate:"; append_str(&mut *out, &t) } else { let t = "other:"; append_str(&mut *out, &t) }
        }
    }
    var i = 0
    while i < form_len(f) {
        let n = form_name_at(f, i)
        let v = form_value_at(f, i)
        append_bytes(&mut *out, &n)
        let eq = "="
        append_str(&mut *out, &eq)
        append_bytes(&mut *out, &v)
        let sep = ";"
        append_str(&mut *out, &sep)
        i = i + 1
    }
    push(*out, 10)
}

fn parsed(body: &str, allowed: &[bytes], out: &mut bytes) {
    var b: bytes = seq_new()
    append_str(&mut b, body)
    match parse_form(&b, 8, 32) {
        Parsed(f) => { report(&f, allowed, &mut *out) }
        Rejected(_e) => { let t = "parse error\n"; append_str(&mut *out, &t) }
    }
}

fn main() -> i32 {
    var allowed: [bytes] = seq_new()
    var a: bytes = seq_new()
    let an = "a"
    append_str(&mut a, &an)
    push(allowed, a)
    var b: bytes = seq_new()
    let bn = "b"
    append_str(&mut b, &bn)
    push(allowed, b)
    var out: bytes = seq_new()
    let one = "a=1&b=2"
    let two = "b=2&%61=1"
    let unknown = "a=1&c=3"
    let empty = ""
    parsed(&one, &allowed, &mut out)
    parsed(&two, &allowed, &mut out)
    parsed(&unknown, &allowed, &mut out)
    parsed(&empty, &allowed, &mut out)
    var none: [bytes] = seq_new()
    parsed(&one, &none, &mut out)
    parsed(&empty, &none, &mut out)
    var fields: [FormField] = seq_new()
    let c = "c"
    let x = "x"
    let y = "y"
    push(fields, field(&c, &x))
    push(fields, field(&an, &x))
    push(fields, field(&an, &y))
    let forged = Form { fields: fields }
    report(&forged, &allowed, &mut out)
    report(&forged, &allowed, &mut out)
    let _w = write_out(&out)
    return 0
}
"#;

#[test]
fn allowed_names_validate_without_modifying_forms() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let out = Command::new(build_fixture("allowed-names", ALLOWED_NAMES))
        .output()
        .expect("run allowed names fixture");
    assert!(out.status.success(), "fixture exited {:?}", out.status);
    assert_eq!(
        out.stdout,
        concat!(
            "yes:a=1;b=2;\n",
            "yes:b=2;a=1;\n",
            "no:a=1;c=3;\n",
            "yes:\n",
            "no:a=1;b=2;\n",
            "yes:\n",
            "duplicate:c=x;a=x;a=y;\n",
            "duplicate:c=x;a=x;a=y;\n"
        )
        .as_bytes()
    );
}

/// Exercise optional text against parsed values and a manually constructed duplicate.
const OPTIONAL_TEXT: &str = r#"use term::write_out
use std::Option
use std::Result
use granite::append_str
use granite::append_decimal
use granite::parse_form
use granite::FormResult
use granite::Form
use granite::FormField
use granite::form_optional_text

fn report(f: &Form, name: &str, out: &mut bytes) {
    match form_optional_text(f, name) {
        Ok(o) => {
            match o {
                Some(v) => {
                    let t = "Some:"
                    append_str(&mut *out, &t)
                    append_str(&mut *out, &v)
                }
                None => {
                    let t = "None"
                    append_str(&mut *out, &t)
                }
            }
        }
        Err(e) => {
            let t = "Err:"
            append_str(&mut *out, &t)
            append_decimal(&mut *out, e as i64)
        }
    }
    push(*out, 10)
}

fn main() -> i32 {
    var body: bytes = seq_new()
    let encoded = "empty=&valid=caf%C3%A9%00x&invalid=%FF&truncated=%C3"
    append_str(&mut body, &encoded)
    var out: bytes = seq_new()
    match parse_form(&body, 8, 32) {
        Rejected(code) => { return code }
        Parsed(f) => {
            let absent = "absent"
            let empty = "empty"
            let valid = "valid"
            let invalid = "invalid"
            let truncated = "truncated"
            report(&f, &absent, &mut out)
            report(&f, &empty, &mut out)
            report(&f, &valid, &mut out)
            report(&f, &invalid, &mut out)
            report(&f, &truncated, &mut out)
        }
    }
    var fields: [FormField] = seq_new()
    var name1: bytes = seq_new()
    var name2: bytes = seq_new()
    var bad: bytes = seq_new()
    let dup = "dup"
    append_str(&mut name1, &dup)
    append_str(&mut name2, &dup)
    push(bad, 255)
    push(fields, FormField { name: name1, value: bad })
    var empty_value: bytes = seq_new()
    push(empty_value, 120)
    push(fields, FormField { name: name2, value: empty_value })
    let forged = Form { fields: fields }
    report(&forged, &dup, &mut out)
    let _w = write_out(&out)
    return 0
}
"#;

const DECIMAL: &str = r#"use term::write_out
use std::Option
use std::Result
use granite::append_str
use granite::append_decimal
use granite::parse_form
use granite::FormResult
use granite::Form
use granite::FormField
use granite::form_required_decimal
use granite::form_optional_decimal

fn report(f: &Form, name: &str, out: &mut bytes) {
    match form_required_decimal(f, name) {
        Ok(v) => { append_decimal(&mut *out, v) }
        Err(e) => {
            let prefix = "Err:"
            append_str(&mut *out, &prefix)
            append_decimal(&mut *out, e as i64)
        }
    }
    push(*out, 10)
}

fn report_optional(f: &Form, name: &str, out: &mut bytes) {
    match form_optional_decimal(f, name) {
        Ok(o) => {
            match o {
                Some(v) => {
                    let prefix = "Some:"
                    append_str(&mut *out, &prefix)
                    append_decimal(&mut *out, v)
                }
                None => {
                    let prefix = "None"
                    append_str(&mut *out, &prefix)
                }
            }
        }
        Err(e) => {
            let prefix = "Err:"
            append_str(&mut *out, &prefix)
            append_decimal(&mut *out, e as i64)
        }
    }
    push(*out, 10)
}

fn main() -> i32 {
    var body: bytes = seq_new()
    let encoded = "zero=0&max=9223372036854775807&leading=00042&empty=&plus=%2B1&minus=-1&space=1+2&unicode=%C3%A9&bad=%FF&overflow=9223372036854775808&huge=999999999999999999999999&mixed=999999999999999999999x"
    append_str(&mut body, &encoded)
    var out: bytes = seq_new()
    match parse_form(&body, 16, 64) {
        Rejected(code) => { return code }
        Parsed(f) => {
            var names: [str] = seq_new()
            push(names, "zero")
            push(names, "max")
            push(names, "leading")
            push(names, "empty")
            push(names, "plus")
            push(names, "minus")
            push(names, "space")
            push(names, "unicode")
            push(names, "bad")
            push(names, "overflow")
            push(names, "huge")
            push(names, "mixed")
            push(names, "missing")
            var i = 0
            while i < 13 {
                report(&f, &names[i], &mut out)
                i = i + 1
            }
            i = 0
            while i < 13 {
                report_optional(&f, &names[i], &mut out)
                i = i + 1
            }
        }
    }
    var fields: [FormField] = seq_new()
    var name1: bytes = seq_new()
    var name2: bytes = seq_new()
    var value1: bytes = seq_new()
    var value2: bytes = seq_new()
    let dup = "dup"
    let invalid = "x"
    let valid = "1"
    append_str(&mut name1, &dup)
    append_str(&mut name2, &dup)
    append_str(&mut value1, &invalid)
    append_str(&mut value2, &valid)
    push(fields, FormField { name: name1, value: value1 })
    push(fields, FormField { name: name2, value: value2 })
    let forged = Form { fields: fields }
    report(&forged, &dup, &mut out)
    report_optional(&forged, &dup, &mut out)
    let _w = write_out(&out)
    return 0
}
"#;

#[test]
fn decimal_accessors_check_syntax_bounds_and_named_lookup() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let exe = build_fixture("decimal", DECIMAL);
    let out = Command::new(exe).output().expect("run fixture");
    assert!(out.status.success(), "fixture exited {:?}", out.status);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        concat!(
            "0\n9223372036854775807\n42\n",
            "Err:7\nErr:7\nErr:7\nErr:7\nErr:7\nErr:7\n",
            "Err:8\nErr:8\nErr:7\nErr:5\n",
            "Some:0\nSome:9223372036854775807\nSome:42\n",
            "Err:7\nErr:7\nErr:7\nErr:7\nErr:7\nErr:7\n",
            "Err:8\nErr:8\nErr:7\nNone\nErr:4\nErr:4\n"
        )
    );
}

const SIGNED_DECIMAL: &str = r#"use term::write_out
use std::Option
use std::Result
use granite::append_str
use granite::append_decimal
use granite::parse_form
use granite::FormResult
use granite::Form
use granite::FormField
use granite::form_required_signed_decimal
use granite::form_optional_signed_decimal

fn signed(out: &mut bytes, v: i64) {
    let min: i64 = (0 - 9223372036854775807) - 1
    if v == min {
        let text = "-9223372036854775808"
        append_str(&mut *out, &text)
    } else if v < 0 {
        push(*out, 45)
        append_decimal(&mut *out, 0 - v)
    } else {
        append_decimal(&mut *out, v)
    }
}

fn report(f: &Form, name: &str, out: &mut bytes) {
    match form_required_signed_decimal(f, name) {
        Ok(v) => { signed(&mut *out, v) }
        Err(e) => {
            let prefix = "Err:"
            append_str(&mut *out, &prefix)
            append_decimal(&mut *out, e as i64)
        }
    }
    push(*out, 10)
}

fn report_optional(f: &Form, name: &str, out: &mut bytes) {
    match form_optional_signed_decimal(f, name) {
        Ok(o) => {
            match o {
                Some(v) => {
                    let prefix = "Some:"
                    append_str(&mut *out, &prefix)
                    signed(&mut *out, v)
                }
                None => {
                    let prefix = "None"
                    append_str(&mut *out, &prefix)
                }
            }
        }
        Err(e) => {
            let prefix = "Err:"
            append_str(&mut *out, &prefix)
            append_decimal(&mut *out, e as i64)
        }
    }
    push(*out, 10)
}

fn main() -> i32 {
    var body: bytes = seq_new()
    let encoded = "zero=0&negzero=-0&zeros=000&negzeros=-000&leading=00042&negleading=-00042&max=9223372036854775807&min=-9223372036854775808&over=9223372036854775808&under=-9223372036854775809&empty=&minus=-&plus=%2B&plusone=%2B1&space=+1&unicode=%C3%A9&bad=%FF&junk=1x&double=--1&bigjunk=99999999999999999999x&negbigjunk=-99999999999999999999x"
    append_str(&mut body, &encoded)
    var out: bytes = seq_new()
    match parse_form(&body, 32, 64) {
        Rejected(code) => { return code }
        Parsed(f) => {
            var names: [str] = seq_new()
            push(names, "zero")
            push(names, "negzero")
            push(names, "zeros")
            push(names, "negzeros")
            push(names, "leading")
            push(names, "negleading")
            push(names, "max")
            push(names, "min")
            push(names, "over")
            push(names, "under")
            push(names, "empty")
            push(names, "minus")
            push(names, "plus")
            push(names, "plusone")
            push(names, "space")
            push(names, "unicode")
            push(names, "bad")
            push(names, "junk")
            push(names, "double")
            push(names, "bigjunk")
            push(names, "negbigjunk")
            push(names, "missing")
            var i = 0
            while i < 22 {
                report(&f, &names[i], &mut out)
                i = i + 1
            }
            i = 0
            while i < 22 {
                report_optional(&f, &names[i], &mut out)
                i = i + 1
            }
        }
    }
    var fields: [FormField] = seq_new()
    var name1: bytes = seq_new()
    var name2: bytes = seq_new()
    var value1: bytes = seq_new()
    var value2: bytes = seq_new()
    let dup = "dup"
    let invalid = "x"
    let valid = "1"
    append_str(&mut name1, &dup)
    append_str(&mut name2, &dup)
    append_str(&mut value1, &invalid)
    append_str(&mut value2, &valid)
    push(fields, FormField { name: name1, value: value1 })
    push(fields, FormField { name: name2, value: value2 })
    let forged = Form { fields: fields }
    report(&forged, &dup, &mut out)
    report_optional(&forged, &dup, &mut out)
    let _w = write_out(&out)
    return 0
}
"#;

#[test]
fn signed_decimal_accessors_validate_syntax_bounds_and_lookup() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let out = Command::new(build_fixture("signed-decimal", SIGNED_DECIMAL))
        .output()
        .expect("run signed decimal fixture");
    assert!(out.status.success(), "fixture exited {:?}", out.status);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        concat!(
            "0\n0\n0\n0\n42\n-42\n9223372036854775807\n-9223372036854775808\n",
            "Err:8\nErr:8\n",
            "Err:7\nErr:7\nErr:7\nErr:7\nErr:7\nErr:7\nErr:7\nErr:7\nErr:7\nErr:7\nErr:7\nErr:5\n",
            "Some:0\nSome:0\nSome:0\nSome:0\nSome:42\nSome:-42\nSome:9223372036854775807\nSome:-9223372036854775808\n",
            "Err:8\nErr:8\n",
            "Err:7\nErr:7\nErr:7\nErr:7\nErr:7\nErr:7\nErr:7\nErr:7\nErr:7\nErr:7\nErr:7\nNone\nErr:4\nErr:4\n"
        )
    );
}

const DECIMAL_RANGE: &str = r#"use std::Result
use granite::append_str
use granite::parse_form
use granite::FormResult
use granite::form_required_decimal
use granite::form_decimal_range_valid

fn main() -> i32 {
    var body: bytes = seq_new()
    let encoded = "low=10&middle=15&high=20&below=9&above=21&zero=0&max=9223372036854775807"
    append_str(&mut body, &encoded)
    match parse_form(&body, 7, 32) {
        Rejected(code) => { return code }
        Parsed(f) => {
            var names: [str] = seq_new()
            push(names, "low")
            push(names, "middle")
            push(names, "high")
            push(names, "below")
            push(names, "above")
            var i = 0
            while i < 5 {
                match form_required_decimal(&f, &names[i]) {
                    Err(_e) => { return 1 }
                    Ok(v) => {
                        if form_decimal_range_valid(v, 10, 20) != (i < 3) { return 2 }
                    }
                }
                i = i + 1
            }
            match form_required_decimal(&f, &names[0]) {
                Err(_e) => { return 3 }
                Ok(v) => {
                    if !form_decimal_range_valid(v, 10, 10) { return 4 }
                    if form_decimal_range_valid(v, 11, 11) { return 5 }
                    if form_decimal_range_valid(v, 20, 10) { return 6 }
                }
            }
            let zero = "zero"
            let max_name = "max"
            let max: i64 = 9223372036854775807
            let min: i64 = 0 - max - 1
            match form_required_decimal(&f, &zero) {
                Err(_e) => { return 7 }
                Ok(v) => { if !form_decimal_range_valid(v, min, max) { return 8 } }
            }
            match form_required_decimal(&f, &max_name) {
                Err(_e) => { return 9 }
                Ok(v) => {
                    if !form_decimal_range_valid(v, min, max) { return 10 }
                    if !form_decimal_range_valid(v, max, max) { return 11 }
                    if form_decimal_range_valid(v, max, min) { return 12 }
                }
            }
            if !form_decimal_range_valid(min, min, min) { return 13 }
            if form_decimal_range_valid(min, min + 1, max) { return 14 }
        }
    }
    return 0
}
"#;

#[test]
fn decimal_range_is_inclusive_and_handles_extreme_and_reversed_bounds() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let out = Command::new(build_fixture("decimal-range", DECIMAL_RANGE))
        .output()
        .expect("run decimal range fixture");
    assert!(out.status.success(), "fixture exited {:?}", out.status);
}

const TEXT_LENGTH: &str = r#"use term::write_out
use std::Result
use granite::append_str
use granite::append_decimal
use granite::parse_form
use granite::FormResult
use granite::Form
use granite::form_required
use granite::form_text_length_valid

fn report(f: &Form, name: &str, lo: i32, hi: i32, out: &mut bytes) {
    match form_required(f, name) {
        Ok(value) => {
            if form_text_length_valid(&value, lo, hi) { push(*out, 49) } else { push(*out, 48) }
        }
        Err(code) => {
            let prefix = "Err:"
            append_str(&mut *out, &prefix)
            append_decimal(&mut *out, code as i64)
        }
    }
    push(*out, 10)
}

fn main() -> i32 {
    var body: bytes = seq_new()
    let encoded = "empty=&low=ab&high=abcd&long=abcde&utf=%C3%A9&nul=a%00&bad=%FF"
    append_str(&mut body, &encoded)
    var out: bytes = seq_new()
    match parse_form(&body, 8, 8) {
        Rejected(code) => { return code }
        Parsed(f) => {
            let empty = "empty"
            let low = "low"
            let high = "high"
            let long = "long"
            let utf = "utf"
            let nul = "nul"
            let bad = "bad"
            let missing = "missing"
            report(&f, &empty, 0, 0, &mut out)
            report(&f, &empty, 1, 4, &mut out)
            report(&f, &low, 2, 4, &mut out)
            report(&f, &high, 2, 4, &mut out)
            report(&f, &long, 2, 4, &mut out)
            report(&f, &utf, 2, 2, &mut out)
            report(&f, &utf, 0, 1, &mut out)
            report(&f, &nul, 2, 2, &mut out)
            report(&f, &low, 0 - 1, 4, &mut out)
            report(&f, &low, 0, 0 - 1, &mut out)
            report(&f, &low, 3, 2, &mut out)
            report(&f, &bad, 0, 4, &mut out)
            report(&f, &missing, 0, 4, &mut out)
        }
    }
    let _w = write_out(&out)
    return 0
}
"#;

#[test]
fn decoded_text_length_uses_inclusive_byte_bounds() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let out = Command::new(build_fixture("text-length", TEXT_LENGTH))
        .output()
        .expect("run text length fixture");
    assert!(out.status.success(), "fixture exited {:?}", out.status);
    assert_eq!(
        out.stdout,
        b"1\n0\n1\n1\n0\n1\n0\n1\n0\n0\n0\nErr:6\nErr:5\n"
    );
}

const BOOLEAN: &str = r#"use term::write_out
use std::Option
use std::Result
use granite::append_str
use granite::append_decimal
use granite::parse_form
use granite::FormResult
use granite::Form
use granite::FormField
use granite::form_required_boolean
use granite::form_optional_boolean

fn report(f: &Form, name: &str, out: &mut bytes) {
    match form_required_boolean(f, name) {
        Ok(v) => {
            if v { push(*out, 49) } else { push(*out, 48) }
        }
        Err(e) => {
            let prefix = "Err:"
            append_str(&mut *out, &prefix)
            append_decimal(&mut *out, e as i64)
        }
    }
    push(*out, 10)
}

fn report_optional(f: &Form, name: &str, out: &mut bytes) {
    match form_optional_boolean(f, name) {
        Ok(value) => {
            match value {
                None => { let s = "None"; append_str(&mut *out, &s) }
                Some(v) => {
                    if v { let s = "Some(true)"; append_str(&mut *out, &s) } else { let s = "Some(false)"; append_str(&mut *out, &s) }
                }
            }
        }
        Err(e) => {
            let prefix = "Err:"
            append_str(&mut *out, &prefix)
            append_decimal(&mut *out, e as i64)
        }
    }
    push(*out, 10)
}

fn main() -> i32 {
    var body: bytes = seq_new()
    let encoded = "yes=true&no=false&encoded=%74rue&empty=&upper=True&number=1&space=true+&other=truth&unicode=%C3%A9&bad=%FF"
    append_str(&mut body, &encoded)
    var out: bytes = seq_new()
    match parse_form(&body, 16, 32) {
        Rejected(code) => { return code }
        Parsed(f) => {
            var names: [str] = seq_new()
            push(names, "yes")
            push(names, "no")
            push(names, "encoded")
            push(names, "empty")
            push(names, "upper")
            push(names, "number")
            push(names, "space")
            push(names, "other")
            push(names, "unicode")
            push(names, "bad")
            push(names, "missing")
            var i = 0
            while i < 11 {
                report(&f, &names[i], &mut out)
                i = i + 1
            }
            i = 0
            while i < 11 {
                report_optional(&f, &names[i], &mut out)
                i = i + 1
            }
        }
    }
    var fields: [FormField] = seq_new()
    var n1: bytes = seq_new()
    var n2: bytes = seq_new()
    var v1: bytes = seq_new()
    var v2: bytes = seq_new()
    let dup = "dup"
    let yes = "true"
    append_str(&mut n1, &dup)
    append_str(&mut n2, &dup)
    push(v1, 255)
    append_str(&mut v2, &yes)
    push(fields, FormField { name: n1, value: v1 })
    push(fields, FormField { name: n2, value: v2 })
    let forged = Form { fields: fields }
    report(&forged, &dup, &mut out)
    report_optional(&forged, &dup, &mut out)
    var valid_fields: [FormField] = seq_new()
    var n3: bytes = seq_new()
    var n4: bytes = seq_new()
    var v3: bytes = seq_new()
    var v4: bytes = seq_new()
    append_str(&mut n3, &dup)
    append_str(&mut n4, &dup)
    append_str(&mut v3, &yes)
    append_str(&mut v4, &yes)
    push(valid_fields, FormField { name: n3, value: v3 })
    push(valid_fields, FormField { name: n4, value: v4 })
    let valid_forged = Form { fields: valid_fields }
    report_optional(&valid_forged, &dup, &mut out)
    let _w = write_out(&out)
    return 0
}
"#;

#[test]
fn required_boolean_accepts_only_exact_spellings_and_reports_errors() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let exe = build_fixture("boolean", BOOLEAN);
    let out = Command::new(exe).output().expect("run fixture");
    assert!(out.status.success(), "fixture exited {:?}", out.status);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "1\n0\n1\nErr:9\nErr:9\nErr:9\nErr:9\nErr:9\nErr:9\nErr:6\nErr:5\nSome(true)\nSome(false)\nSome(true)\nErr:9\nErr:9\nErr:9\nErr:9\nErr:9\nErr:9\nErr:6\nNone\nErr:4\nErr:4\nErr:4\n"
    );
}

const CHOICE: &str = r#"use term::write_out
use std::Result
use std::Option
use granite::append_str
use granite::append_decimal
use granite::parse_form
use granite::FormResult
use granite::Form
use granite::FormField
use granite::form_required_choice
use granite::form_optional_choice

fn report(f: &Form, name: &str, allowed: &[bytes], out: &mut bytes) {
    match form_required_choice(f, name, allowed) {
        Ok(i) => { append_decimal(&mut *out, i as i64) }
        Err(e) => {
            let prefix = "Err:"
            append_str(&mut *out, &prefix)
            append_decimal(&mut *out, e as i64)
        }
    }
    push(*out, 10)
}

fn report_optional(f: &Form, name: &str, allowed: &[bytes], out: &mut bytes) {
    match form_optional_choice(f, name, allowed) {
        Ok(value) => {
            match value {
                None => { let text = "None"; append_str(&mut *out, &text) }
                Some(i) => {
                    let text = "Some:"
                    append_str(&mut *out, &text)
                    append_decimal(&mut *out, i as i64)
                }
            }
        }
        Err(e) => {
            let prefix = "Err:"
            append_str(&mut *out, &prefix)
            append_decimal(&mut *out, e as i64)
        }
    }
    push(*out, 10)
}

fn main() -> i32 {
    var allowed: [bytes] = seq_new()
    var a: bytes = seq_new()
    var b: bytes = seq_new()
    var empty: bytes = seq_new()
    var again: bytes = seq_new()
    let red = "red"
    let blue = "blue"
    append_str(&mut a, &red)
    append_str(&mut b, &blue)
    append_str(&mut again, &red)
    push(allowed, a)
    push(allowed, b)
    push(allowed, empty)
    push(allowed, again)
    var body: bytes = seq_new()
    let encoded = "first=red&second=%62lue&empty=&unknown=Red&bad=%FF"
    append_str(&mut body, &encoded)
    var out: bytes = seq_new()
    match parse_form(&body, 8, 32) {
        Rejected(code) => { return code }
        Parsed(f) => {
            var names: [str] = seq_new()
            push(names, "first")
            push(names, "second")
            push(names, "empty")
            push(names, "unknown")
            push(names, "bad")
            push(names, "missing")
            var i = 0
            while i < 6 {
                report(&f, &names[i], &allowed, &mut out)
                i = i + 1
            }
            var none: [bytes] = seq_new()
            report(&f, &names[0], &none, &mut out)
            i = 0
            while i < 6 {
                report_optional(&f, &names[i], &allowed, &mut out)
                i = i + 1
            }
            report_optional(&f, &names[0], &none, &mut out)
        }
    }
    var fields: [FormField] = seq_new()
    var n1: bytes = seq_new()
    var n2: bytes = seq_new()
    var v1: bytes = seq_new()
    var v2: bytes = seq_new()
    let dup = "dup"
    append_str(&mut n1, &dup)
    append_str(&mut n2, &dup)
    push(v1, 255)
    append_str(&mut v2, &red)
    push(fields, FormField { name: n1, value: v1 })
    push(fields, FormField { name: n2, value: v2 })
    let forged = Form { fields: fields }
    report(&forged, &dup, &allowed, &mut out)
    report_optional(&forged, &dup, &allowed, &mut out)
    let _w = write_out(&out)
    return 0
}
"#;

#[test]
fn choice_accessors_validate_and_return_first_matching_index() {
    if !have_cc() {
        eprintln!("skipping: no C compiler available");
        return;
    }
    let out = Command::new(build_fixture("choice", CHOICE))
        .output()
        .expect("run choice fixture");
    assert!(out.status.success(), "fixture exited {:?}", out.status);
    assert_eq!(
        out.stdout,
        b"0\n1\n2\nErr:10\nErr:6\nErr:5\nErr:10\nSome:0\nSome:1\nSome:2\nErr:10\nErr:6\nNone\nErr:10\nErr:4\nErr:4\n"
    );
}

fn fixture() -> &'static Path {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    EXE.get_or_init(|| build_fixture("main", FIXTURE))
}

fn forged_fixture() -> &'static Path {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    EXE.get_or_init(|| build_fixture("forged", FORGED))
}

fn build_fixture(stem: &str, src: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("granite-form-{}-{stem}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.cave");
    std::fs::write(&main, src).unwrap();
    let exe = dir.join("form-fixture");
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
}

/// Decode `body` (fed on stdin) with the limits; returns stdout.
fn run(body: &str, max_fields: u32, max_field: u32) -> String {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(fixture())
        .arg(max_fields.to_string())
        .arg(max_field.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("run fixture");
    let mut stdin = child.stdin.take().unwrap();
    let input = body.as_bytes().to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let out = child.wait_with_output().expect("wait fixture");
    writer.join().unwrap().expect("write stdin");
    assert!(out.status.success(), "fixture exited {:?}", out.status);
    // Lossy: the field dump may echo non-UTF-8 decoded bytes (`form_value_at`).
    String::from_utf8_lossy(&out.stdout).into_owned()
}

macro_rules! need_cc {
    () => {
        if !have_cc() {
            eprintln!("skipping: no C compiler available");
            return;
        }
    };
}

#[test]
fn optional_text_distinguishes_absent_empty_utf8_and_duplicates() {
    need_cc!();
    let out = Command::new(build_fixture("optional-text", OPTIONAL_TEXT))
        .output()
        .expect("run optional text fixture");
    assert!(out.status.success(), "fixture exited {:?}", out.status);
    assert_eq!(
        out.stdout,
        "None\nSome:\nSome:café\0x\nErr:6\nErr:6\nErr:4\n".as_bytes()
    );
}

#[test]
fn well_formed_form_is_percent_decoded() {
    need_cc!();
    let r = run("user=al%69ce&nick=a+b%26c%3Dd&flag&empty=", 8, 32);
    assert_eq!(
        r,
        "ok 4\n[user]=[alice]\n[nick]=[a b&c=d]\n[flag]=[]\n[empty]=[]\nuser=Some:alice\nnick=Ok:a b&c=d\n"
    );
}

#[test]
fn encoded_names_hex_case_and_value_equals() {
    need_cc!();
    let r = run("%75ser=x%2f%2F&a%20b=c=d", 8, 32);
    assert_eq!(
        r,
        "ok 2\n[user]=[x//]\n[a b]=[c=d]\nuser=Some:x//\nnick=Err:5\n"
    );
}

#[test]
fn empty_body_is_zero_fields_and_accessors() {
    need_cc!();
    assert_eq!(run("", 8, 32), "ok 0\nuser=None\nnick=Err:5\n");
}

#[test]
fn malformed_inputs_are_rejected_with_code_1() {
    need_cc!();
    for body in [
        "a=%", "a=%4", "a=%zz", "a=%4g", "a=1&&b=2", "&a=1", "a=1&", "&", "&&", "a=b c",
        "a=\u{e9}", "a=\t", "a=\x7f", "%",
    ] {
        assert_eq!(run(body, 8, 32), "err 1\n", "body {body:?}");
    }
}

/// Standard serializer output (e.g. Python's `urllib.parse.urlencode`, the WHATWG
/// urlencoded serializer) that the review found wrongly rejected: an escaped NUL and
/// an empty field name are both well-formed.
#[test]
fn serializer_nul_and_empty_name_are_decoded() {
    need_cc!();
    // `urlencode({"nick": "x\0y"})` == "nick=x%00y": decoded to the 3-byte value.
    assert_eq!(
        run("nick=x%00y", 8, 32),
        "ok 1\n[nick]=[x\0y]\nuser=None\nnick=Ok:x\0y\n"
    );
    // A NUL in a name too, and `%00` alone.
    assert_eq!(
        run("u%00=%00", 8, 32),
        "ok 1\n[u\0]=[\0]\nuser=None\nnick=Err:5\n"
    );
    // `urlencode({"": "x"})` == "=x": a field with the empty name.
    assert_eq!(run("=x", 8, 32), "ok 1\n[]=[x]\nuser=None\nnick=Err:5\n");
    assert_eq!(
        run("a=1&=v&user=u", 8, 32),
        "ok 3\n[a]=[1]\n[]=[v]\n[user]=[u]\nuser=Some:u\nnick=Err:5\n"
    );
    // `=` alone: empty name, empty value. An empty name counts toward the limits.
    assert_eq!(run("=", 8, 32), "ok 1\n[]=[]\nuser=None\nnick=Err:5\n");
    assert_eq!(run("=a&=b", 8, 32), "err 4\n");
    assert_eq!(run("a=1&=v", 1, 32), "err 2\n");
    // NUL counts as one decoded byte toward `max_field_bytes`.
    assert!(run("a=%00%00%00%00", 8, 4).starts_with("ok 1"));
    assert_eq!(run("a=%00%00%00%00%00", 8, 4), "err 3\n");
}

#[test]
fn too_many_fields_is_rejected_with_code_2() {
    need_cc!();
    assert!(run("a=1&b=2&c=3", 3, 8).starts_with("ok 3"));
    assert_eq!(run("a=1&b=2&c=3&d=4", 3, 8), "err 2\n");
    assert_eq!(run("a=1", 0, 8), "err 2\n");
}

#[test]
fn oversized_fields_are_rejected_with_code_3() {
    need_cc!();
    assert!(run("abcd=wxyz", 4, 4).starts_with("ok 1"));
    assert_eq!(run("abcde=1", 4, 4), "err 3\n");
    assert_eq!(run("a=12345", 4, 4), "err 3\n");
    // The limit applies to DECODED bytes, so an escape counts once...
    assert!(run("a=%41%41%41%41", 4, 4).starts_with("ok 1"));
    // ...and a long escape run is still bounded.
    assert_eq!(run("a=%41%41%41%41%41", 4, 4), "err 3\n");
}

#[test]
fn duplicate_keys_are_rejected_with_code_4() {
    need_cc!();
    assert_eq!(run("a=1&a=2", 8, 8), "err 4\n");
    // Duplicates are detected on decoded names; names are case-sensitive.
    assert_eq!(run("a=1&%61=2", 8, 8), "err 4\n");
    assert_eq!(run("a+b=1&a%20b=2", 8, 8), "err 4\n");
    assert!(run("a=1&A=2", 8, 8).starts_with("ok 2"));
}

#[test]
fn required_is_a_validated_str() {
    need_cc!();
    assert!(run("nick=caf%C3%A9", 8, 32).ends_with("nick=Ok:caf\u{e9}\n"));
    // Invalid UTF-8 is a predictable error, not a byte string or a trap.
    assert!(run("nick=%FF", 8, 32).ends_with("nick=Err:6\n"));
    assert!(run("nick=%C3", 8, 32).ends_with("nick=Err:6\n"));
}

#[test]
fn truncated_escape_at_end_is_rejected() {
    need_cc!();
    for body in ["a=%", "a=%4", "a=1&b=%", "a=1&b=%4", "a%=1", "a%4=1"] {
        assert_eq!(run(body, 8, 32), "err 1\n", "body {body:?}");
    }
    assert!(run("a=%41", 8, 32).starts_with("ok 1"));
}

#[test]
fn long_adversarial_body_does_not_panic() {
    need_cc!();
    let body = "%".repeat(100_000);
    assert_eq!(run(&body, 8, 32), "err 1\n");
    let many = "a=1&".repeat(5000);
    assert!(run(&many, 8, 32).starts_with("err "));
}

/// A distinct five-letter name for `i` (base-26).
fn name5(mut i: usize) -> String {
    let mut s = [b'a'; 5];
    for c in s.iter_mut().rev() {
        *c = b'a' + (i % 26) as u8;
        i /= 26;
    }
    String::from_utf8(s.to_vec()).unwrap()
}

#[test]
fn duplicate_detection_scales_to_the_field_limit() {
    need_cc!();
    // The review case: 16,000 distinct five-byte names, a 127,999-byte body within
    // the limits (a pairwise scan does ~128M name comparisons here).
    let body: Vec<String> = (0..16_000).map(|i| format!("{}=x", name5(i))).collect();
    let body = body.join("&");
    assert_eq!(body.len(), 127_999);
    let t = std::time::Instant::now();
    let r = run(&body, 16_000, 16);
    let took = t.elapsed();
    assert!(
        r.starts_with("ok 16000\n[aaaaa]=[x]\n"),
        "{}",
        &r[..r.len().min(80)]
    );
    assert!(took.as_secs() < 5, "decoding took {took:?}");
    // 200,000 fields (1.6 MB): a pairwise scan needs ~2e10 comparisons (it took
    // ~6 s at 120,000 fields when measured); the sort-based check is O(B log n).
    let big: Vec<String> = (0..200_000).map(|i| format!("{}=x", name5(i))).collect();
    let big = big.join("&");
    let t = std::time::Instant::now();
    let r = run(&big, 200_000, 16);
    let took = t.elapsed();
    assert!(r.starts_with("ok 200000\n"), "{}", &r[..r.len().min(80)]);
    assert!(took.as_secs() < 5, "decoding took {took:?}");
    // A duplicate anywhere (here: the last name repeats one from the middle) is found.
    let mut dup: Vec<String> = (0..15_999).map(|i| format!("{}=x", name5(i))).collect();
    dup.push(format!("{}=y", name5(7_777)));
    assert_eq!(run(&dup.join("&"), 16_000, 16), "err 4\n");
    // Adjacent-after-sorting duplicates in small forms, and prefix-related names.
    assert_eq!(run("b=1&c=2&a=3&b=4", 8, 8), "err 4\n");
    assert_eq!(run("z=1&y=2&x=3&y=4&w=5", 8, 8), "err 4\n");
    assert_eq!(
        run("ab=1&a=2&abc=3&b=4", 8, 8),
        "ok 4\n[ab]=[1]\n[a]=[2]\n[abc]=[3]\n[b]=[4]\nuser=None\nnick=Err:5\n"
    );
}

#[test]
fn hand_built_form_with_duplicate_names_is_rejected_by_accessors() {
    need_cc!();
    let out = Command::new(forged_fixture())
        .output()
        .expect("run fixture");
    assert!(out.status.success(), "fixture exited {:?}", out.status);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        concat!(
            "user opt=Err:4 req=Err:4\n",
            "nick opt=Err:4 req=Err:4\n",
            "solo opt=Some:x req=Ok:x\n",
            "absent opt=None req=Err:5\n"
        )
    );
}

const ENCODE_COMPONENT: &str = r#"use term::write_out
use granite::append_form_component
use granite::append_str
use granite::parse_form
use granite::FormResult
use granite::form_value_at

fn main() -> i32 {
    var input: bytes = seq_new()
    var i = 0
    while i < 256 {
        push(input, i as u8)
        i = i + 1
    }
    var body: bytes = seq_new()
    let prefix = "x="
    append_str(&mut body, &prefix)
    var empty: bytes = seq_new()
    append_form_component(&mut body, &empty)
    append_form_component(&mut body, &input)
    let written = write_out(&body)
    if written < 0 { return 1 }
    var newline: bytes = seq_new()
    push(newline, 10)
    let written = write_out(&newline)
    if written < 0 { return 1 }
    match parse_form(&body, 1, 256) {
        Parsed(f) => {
            let decoded = form_value_at(&f, 0)
            let written = write_out(&decoded)
            if written < 0 { return 1 }
        }
        Rejected(_e) => { return 2 }
    }
    return 0
}
"#;

#[test]
fn form_component_encodes_all_bytes_and_round_trips() {
    need_cc!();
    let out = Command::new(build_fixture("encode-component", ENCODE_COMPONENT))
        .output()
        .expect("run encoder fixture");
    assert!(out.status.success(), "fixture exited {:?}", out.status);
    let mut expected = b"x=".to_vec();
    for b in 0..=255u8 {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            expected.push(b);
        } else if b == b' ' {
            expected.push(b'+');
        } else {
            expected.extend_from_slice(format!("%{b:02X}").as_bytes());
        }
    }
    expected.push(b'\n');
    expected.extend(0..=255u8);
    assert_eq!(out.stdout, expected);
}

#[test]
fn typed_form_example_handles_bounded_input() {
    use std::io::Write;
    use std::process::Stdio;

    need_cc!();
    let source = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/granite-form/main.cave"),
    )
    .unwrap();
    let exe = build_fixture("typed-example", &source);
    for (body, expected) in [
        (
            "note=caf%C3%A9&amount=0042&choice=red",
            "note present; amount=42; choice=0\n",
        ),
        (
            "note=&amount=1&choice=blue",
            "note present; amount=1; choice=1\n",
        ),
        (
            "amount=100&choice=%72ed",
            "note absent; amount=100; choice=0\n",
        ),
        ("note=x&choice=red", "error 5\n"),
        ("amount=1", "error 5\n"),
        ("amount=1&%61mount=2", "error 4\n"),
        ("amount=1&choice=red&%63hoice=blue", "error 4\n"),
        ("amount=1&choice=Red", "error 10\n"),
        ("amount=0&choice=red", "error amount out of range\n"),
        ("amount=101&choice=red", "error amount out of range\n"),
        (
            "amount=9223372036854775807&choice=red",
            "error amount out of range\n",
        ),
        ("note=%FF&amount=1", "error 6\n"),
        ("amount=9223372036854775808", "error 8\n"),
        ("amount=-1", "error 7\n"),
        ("amount=%", "error 1\n"),
    ] {
        let mut child = Command::new(&exe)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(body.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "body {body:?}");
        assert_eq!(out.stdout, expected.as_bytes(), "body {body:?}");
    }
    let mut child = Command::new(&exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&vec![b'a'; 1025])
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"body too large\n");
}
