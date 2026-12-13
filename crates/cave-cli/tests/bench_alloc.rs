use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "cave-alloc-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn run(cave: &Path, source: &Path, tmp: &Path) -> Output {
    Command::new("bash")
        .arg(root().join("bench/alloc_compare.sh"))
        .arg(source)
        .env("CAVE", cave)
        .env("TMPDIR", tmp)
        .output()
        .unwrap()
}

#[test]
fn existing_workload_reports_both_strategies_and_cleans_up() {
    let scratch = Scratch::new();
    let output = run(
        Path::new(env!("CARGO_BIN_EXE_cave")),
        &root().join("bench/cases/loop_temporary.cave"),
        &scratch.0,
    );
    assert!(output.status.success(), "{:?}", output);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("== heap"), "{stdout}");
    assert!(stdout.contains("== data-stack"), "{stdout}");
    assert_eq!(stdout.matches("[alloc] malloc=").count(), 2, "{stdout}");
    assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 0);
}

#[test]
fn failed_workloads_report_strategy_and_diagnostics_and_clean_up() {
    for strategy in ["heap", "data-stack"] {
        let scratch = Scratch::new();
        let fake = scratch.0.join("fake-cave");
        // Emit a C workload that fails only for the selected placement strategy.
        fs::write(
            &fake,
            format!(
                r##"#!/usr/bin/env bash
set -eu
strategy="$4"
out="$6"
if [ "$strategy" = "{strategy}" ]; then
    printf '#include <stdio.h>\nint main(void) {{ fputs("fixture diagnostic\\n", stderr); return 23; }}\n' > "$out"
else
    printf 'int main(void) {{ return 0; }}\n' > "$out"
fi
"##
            ),
        )
        .unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
        let output = run(&fake, Path::new("unused.cave"), &scratch.0);
        assert_eq!(output.status.code(), Some(23), "{:?}", output);
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stdout.contains("fixture diagnostic"), "{stdout}");
        assert!(stdout.contains("[alloc] malloc="), "{stdout}");
        assert!(
            stderr.contains(&format!("{strategy} workload failed (exit 23)")),
            "{stderr}"
        );
        if strategy == "heap" {
            assert!(!stdout.contains("== data-stack"), "{stdout}");
        } else {
            assert_eq!(stdout.matches("[alloc] malloc=").count(), 2, "{stdout}");
        }
        assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 1);
    }
}
