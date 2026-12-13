//! Native tests for the strict Quartz string-token decoder.
use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn strict_tokens_against_python_and_errors() {
    let bs = 92u8;
    let mut valid = vec![
        vec![34, 34],
        vec![34, 0xc3, 0xa9, 0xf0, 0x9f, 0x98, 0x80, 34],
    ];
    for e in &[34u8, bs, 47, 98, 102, 110, 114, 116] {
        valid.push(vec![34, bs, *e, 34]);
    }
    for digits in [
        "0000", "007f", "0080", "07ff", "0800", "d7ff", "e000", "FFFF",
    ] {
        let mut token = vec![34, bs, b'u'];
        token.extend_from_slice(digits.as_bytes());
        token.push(34);
        valid.push(token);
    }
    valid.push(
        [
            vec![34, bs, b'u'],
            b"D834".to_vec(),
            vec![bs, b'u'],
            b"DD1E".to_vec(),
            vec![34],
        ]
        .concat(),
    );
    let mut source = String::from("use quartz::decode_json_string\nfn main() -> i32 {\n");
    for (index, token) in valid.iter().enumerate() {
        let mut child = Command::new("python3").args(["-B", "-I", "-c", "import json,sys; sys.stdout.buffer.write(json.loads(sys.stdin.buffer.read()).encode('utf-8'))"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("python3 required");
        child.stdin.take().unwrap().write_all(token).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        source.push_str(&format!("var s{index}: bytes = seq_new()\n"));
        for b in token {
            source.push_str(&format!("push(s{index}, {b} as u8)\n"));
        }
        source.push_str(&format!("match decode_json_string(&s{index}, 0, {}) {{\nOk(v) => {{ if v.end != {} || len(v.value) != {} {{ return 1 }}\n", output.stdout.len(), token.len(), output.stdout.len()));
        for (i, b) in output.stdout.iter().enumerate() {
            source.push_str(&format!("if v.value[{i}] != {b} {{ return 2 }}\n"));
        }
        source.push_str("}\nErr(e) => { return 3 }\n}\n");
    }
    let cases: Vec<(Vec<u8>, i32, i32, &str, i32)> = vec![
        (
            vec![34, bs, b'u', b'D', b'8', b'0', b'0', 34],
            0,
            99,
            "Surrogate",
            1,
        ),
        (
            vec![
                34, bs, b'u', b'D', b'C', b'0', b'0', bs, b'u', b'D', b'8', b'0', b'0', 34,
            ],
            0,
            99,
            "Surrogate",
            1,
        ),
        (
            vec![34, bs, b'u', b'0', b'0', b'X', b'0', 34],
            0,
            99,
            "Hex",
            5,
        ),
        (vec![34, bs, b'x', 34], 0, 99, "Escape", 2),
        (vec![34, 31, 34], 0, 99, "Control", 1),
        (vec![34, 0xc0, 0x80, 34], 0, 99, "Utf8", 1),
        (vec![34, 0xe2, 0x28, 0xa1, 34], 0, 99, "Utf8", 2),
        (vec![34, b'a'], 0, 99, "Unterminated", 2),
        (vec![b'a'], 0, 99, "Start", 0),
        (vec![34, 34], 2, 99, "Start", 2),
        (vec![34, b'a', b'b', 34], 0, 1, "Limit", 2),
    ];
    for (index, (token, start, limit, kind, offset)) in cases.iter().enumerate() {
        source.push_str(&format!("var e{index}: bytes = seq_new()\n"));
        for b in token {
            source.push_str(&format!("push(e{index}, {b} as u8)\n"));
        }
        source.push_str(&format!("match decode_json_string(&e{index}, {start}, {limit}) {{ Ok(v) => {{ return 4 }} Err(e) => {{ match e {{ "));
        for variant in [
            "Start",
            "Limit",
            "Unterminated",
            "Escape",
            "Hex",
            "Surrogate",
            "Control",
            "Utf8",
        ] {
            if variant == *kind {
                source.push_str(&format!(
                    "{variant}(o) => {{ if o != {offset} {{ return 5 }} }} "
                ));
            } else {
                source.push_str(&format!("{variant}(o) => {{ return 6 }} "));
            }
        }
        source.push_str("} } }\n");
    }
    source.push_str("var prefix: bytes = seq_new()\npush(prefix, 120 as u8)\npush(prefix, 34 as u8)\npush(prefix, 97 as u8)\npush(prefix, 34 as u8)\npush(prefix, 120 as u8)\nmatch decode_json_string(&prefix, 1, 1) { Ok(v) => { if v.end != 4 || len(v.value) != 1 || v.value[0] != 97 { return 7 } } Err(e) => { return 8 } }\n");
    source.push_str("return 0\n}\n");
    let dir = std::env::temp_dir().join(format!("quartz-string-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.cave");
    let binary = dir.join("main");
    std::fs::write(&file, source).unwrap();
    let quartz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/quartz/src");
    let build = Command::new(env!("CARGO_BIN_EXE_cave"))
        .arg("build")
        .arg("--dep")
        .arg(format!("quartz={}", quartz.display()))
        .arg(&file)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&binary).status().unwrap();
    assert!(run.success(), "native decoder returned {run}");
    std::fs::remove_dir_all(dir).unwrap();
}
