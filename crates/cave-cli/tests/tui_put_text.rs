//! `tui::put_text` / `put_text_str` write untrusted text with every terminal
//! control replaced by `?`, so it cannot drive the terminal; ordinary UTF-8 is
//! unchanged. `put_bytes` stays raw.
use std::path::PathBuf;
use std::process::Command;

const FIXTURE: &str = r#"use tui::put_text
use tui::put_text_str
use tui::put_bytes

fn main() -> i32 {
    var input: bytes = seq_new()
    let plain = "ok "
    std::append_str(&mut input, &plain)
    push(input, 27)  // ESC [ 3 1 m: a colour change
    push(input, 91)
    push(input, 51)
    push(input, 49)
    push(input, 109)
    push(input, 13)  // CR
    push(input, 10)  // LF
    push(input, 9)   // TAB
    push(input, 0)   // NUL
    push(input, 127) // DEL
    push(input, 194) // UTF-8 C1 CSI: C2 9B
    push(input, 155)
    push(input, 155) // raw 8-bit CSI
    push(input, 195) // e-acute: C3 A9, kept
    push(input, 169)
    push(input, 194) // no-break space: C2 A0, kept
    push(input, 160)
    push(input, 226) // em dash: E2 80 94, kept whole (continuations in 0x80..0x9F)
    push(input, 128)
    push(input, 148)
    push(input, 240) // U+1F600: F0 9F 98 80, kept whole
    push(input, 159)
    push(input, 152)
    push(input, 128)
    push(input, 226) // a truncated E2 80 then '!': E2 copied, stray 80 -> '?'
    push(input, 128)
    push(input, 33)
    push(input, 195) // A-grave: C3 80, kept whole
    push(input, 128)
    push(input, 195) // sharp s: C3 9F, kept whole
    push(input, 159)
    push(input, 226) // euro sign: E2 82 AC, kept whole
    push(input, 130)
    push(input, 172)
    push(input, 224) // overlong E0 80 80 -> three '?'
    push(input, 128)
    push(input, 128)
    push(input, 237) // surrogate ED A0 80 -> three '?'
    push(input, 160)
    push(input, 128)
    push(input, 245) // F5, never valid -> '?'
    push(input, 194) // a lone C2 at the end -> '?'
    var out: bytes = seq_new()
    put_text(&mut out, &input)
    push(out, 124)   // '|'
    let s = "a\x1b]0;title\x07b"
    put_text_str(&mut out, &s)
    push(out, 124)
    put_bytes(&mut out, &input)
    let ok = fs::write_all(1, &out)
    return 0
}
"#;

#[test]
fn put_text_neutralises_terminal_controls() {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    if !Command::new(cc)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("tui-put-text-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.cave");
    let exe = dir.join("fixture");
    std::fs::write(&source, FIXTURE).unwrap();
    let tui = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/tui/src");
    let output = Command::new(env!("CARGO_BIN_EXE_cave"))
        .arg("build")
        .arg("--dep")
        .arg(format!("tui={}", tui.display()))
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "fixture build failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let run = Command::new(&exe).output().unwrap();
    assert_eq!(run.status.code(), Some(0));
    let raw: &[u8] = b"ok \x1b[31m\r\n\t\x00\x7f\xc2\x9b\x9b\xc3\xa9\xc2\xa0\xe2\x80\x94\xf0\x9f\x98\x80\xe2\x80!\xc3\x80\xc3\x9f\xe2\x82\xac\xe0\x80\x80\xed\xa0\x80\xf5\xc2";
    let mut expected: Vec<u8> = Vec::new();
    // ESC becomes `?` and the rest of the sequence is inert text.
    expected.extend_from_slice(b"ok ?[31m?????");
    // Well-formed UTF-8 is kept whole (including continuation bytes in
    // 0x80..0x9F); every byte of an ill-formed sequence becomes `?`.
    expected.extend_from_slice(b"??\xc3\xa9\xc2\xa0\xe2\x80\x94\xf0\x9f\x98\x80??!");
    expected.extend_from_slice(b"\xc3\x80\xc3\x9f\xe2\x82\xac????????");
    expected.extend_from_slice(b"|a?]0;title?b|");
    expected.extend_from_slice(raw);
    assert_eq!(
        run.stdout,
        expected,
        "{:?}",
        String::from_utf8_lossy(&run.stdout)
    );
}

const BIDI_FIXTURE: &str = r#"use tui::put_text

fn main() -> i32 {
    var input: bytes = seq_new()
    // ALM (U+061C, D8 9C) first: a mark, kept.
    push(input, 216)
    push(input, 156)
    push(input, 46)
    // Each code point as UTF-8 E2 xx yy, then a '.' separator.
    var cps: [i32] = seq_new()
    push(cps, 128 * 256 + 169) // U+2029 paragraph separator: kept
    push(cps, 128 * 256 + 170) // U+202A LRE
    push(cps, 128 * 256 + 171) // U+202B RLE
    push(cps, 128 * 256 + 172) // U+202C PDF
    push(cps, 128 * 256 + 173) // U+202D LRO
    push(cps, 128 * 256 + 174) // U+202E RLO
    push(cps, 128 * 256 + 175) // U+202F narrow no-break space: kept
    push(cps, 129 * 256 + 165) // U+2065 (unassigned): kept
    push(cps, 129 * 256 + 166) // U+2066 LRI
    push(cps, 129 * 256 + 167) // U+2067 RLI
    push(cps, 129 * 256 + 168) // U+2068 FSI
    push(cps, 129 * 256 + 169) // U+2069 PDI
    push(cps, 129 * 256 + 170) // U+206A: kept
    push(cps, 128 * 256 + 142) // U+200E LRM: kept
    push(cps, 128 * 256 + 143) // U+200F RLM: kept
    var i = 0
    while i < len(cps) {
        push(input, 226)
        push(input, (cps[i] / 256) as u8)
        push(input, (cps[i] % 256) as u8)
        push(input, 46)
        i = i + 1
    }
    var out: bytes = seq_new()
    put_text(&mut out, &input)
    let ok = fs::write_all(1, &out)
    return 0
}
"#;

// The nine bidi embedding, override and isolate controls become `?`, so
// untrusted text cannot reorder the rest of a line; their neighbours and the
// LRM, RLM and ALM marks are kept whole.
#[test]
fn put_text_neutralises_bidi_controls() {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    if !Command::new(cc)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("tui-put-text-bidi-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.cave");
    let exe = dir.join("fixture");
    std::fs::write(&source, BIDI_FIXTURE).unwrap();
    let tui = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/tui/src");
    let output = Command::new(env!("CARGO_BIN_EXE_cave"))
        .arg("build")
        .arg("--dep")
        .arg(format!("tui={}", tui.display()))
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "fixture build failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let run = Command::new(&exe).output().unwrap();
    assert_eq!(run.status.code(), Some(0));
    let expected: &[u8] =
        b"\xd8\x9c.\xe2\x80\xa9.?.?.?.?.?.\xe2\x80\xaf.\xe2\x81\xa5.?.?.?.?.\xe2\x81\xaa.\xe2\x80\x8e.\xe2\x80\x8f.";
    assert_eq!(
        run.stdout,
        expected,
        "{:?}",
        String::from_utf8_lossy(&run.stdout)
    );
}
