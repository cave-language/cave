//! The preview probe can report failures from an empty working directory.
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn missing_compiler_is_reported_without_writing_to_working_directory() {
    let dir = std::env::temp_dir().join(format!(
        "cave-preview-probe-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/dashboard-demo/check-prerequisites.sh");
    let output = Command::new("bash")
        .arg(script)
        .current_dir(&dir)
        .env("CC", dir.join("absent-cc"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stdout).contains("MISSING: C compiler unavailable"));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    std::fs::remove_dir(dir).unwrap();
}
