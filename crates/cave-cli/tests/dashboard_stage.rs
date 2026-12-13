#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn staged_launcher_diagnoses_certificate_generation_failure() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let scratch = std::env::temp_dir().join(format!(
        "cave-stage-cert-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    // A stand-in stage layout: the launcher fails before any real binary is needed.
    for dir in ["", "bin", "assets", "fake", "tmp"] {
        fs::create_dir(scratch.join(dir)).unwrap();
    }
    fs::copy(
        root.join("examples/dashboard-demo/staged-run.sh"),
        scratch.join("run.sh"),
    )
    .unwrap();
    fs::write(scratch.join("assets/sample-maillog.log"), "").unwrap();
    for (file, body) in [
        ("bin/maillog", "exit 0"),
        ("bin/dashboard", "echo \"$1\" >>\"$DASHBOARD_LOG\""),
        ("bin/counts-tui", "exit 0"),
        ("fake/ldd", "exit 0"),
        // Leave a partial key behind and write to both streams before failing.
        (
            "fake/openssl",
            "while [ \"$1\" != -keyout ]; do shift; done\n\
             echo PRIVATE-KEY-CONTENTS | tee \"$2\"\n\
             echo PRIVATE-KEY-CONTENTS >&2\n\
             echo \"$2\" >\"$KEY_PATH_LOG\"\n\
             exit 1",
        ),
    ] {
        let path = scratch.join(file);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let dashboard_log = scratch.join("dashboard-log");
    let key_path_log = scratch.join("key-path-log");
    let output = Command::new("bash")
        .arg(scratch.join("run.sh"))
        .env(
            "PATH",
            format!(
                "{}:{}",
                scratch.join("fake").display(),
                std::env::var("PATH").unwrap()
            ),
        )
        .env("TMPDIR", scratch.join("tmp"))
        .env("DASHBOARD_LOG", &dashboard_log)
        .env("KEY_PATH_LOG", &key_path_log)
        .current_dir(&scratch)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(
            "stage: certificate generation failed; \
             check the OpenSSL installation and that it supports req -addext"
        ),
        "{stderr}"
    );
    assert!(!stdout.contains("OK:"), "{stdout}");
    assert!(!stdout.contains("PRIVATE-KEY-CONTENTS"), "{stdout}");
    assert!(!stderr.contains("PRIVATE-KEY-CONTENTS"), "{stderr}");
    // `end2end` precedes certificate generation; `serve` must never follow it.
    assert_eq!(fs::read_to_string(&dashboard_log).unwrap(), "end2end\n");
    let key_path = fs::read_to_string(&key_path_log).unwrap();
    assert!(Path::new(key_path.trim()).starts_with(scratch.join("tmp")));
    assert_eq!(fs::read_dir(scratch.join("tmp")).unwrap().count(), 0);
    fs::remove_dir_all(scratch).unwrap();
}

#[test]
fn stage_build_launch_and_reproduce() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let scratch = std::env::temp_dir().join(format!(
        "cave-stage-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&scratch).unwrap();
    let script = root.join("examples/dashboard-demo/stage.sh");
    for name in ["one", "two"] {
        let output = Command::new("bash")
            .arg(&script)
            .arg(scratch.join(name))
            .current_dir(&scratch)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    for file in [
        "bin/maillog",
        "bin/dashboard",
        "bin/counts-tui",
        "assets/sample-maillog.log",
        "run.sh",
        "runtime-dependencies.txt",
    ] {
        assert_eq!(
            fs::read(scratch.join("one").join(file)).unwrap(),
            fs::read(scratch.join("two").join(file)).unwrap(),
            "{file}"
        );
    }
    if std::net::TcpListener::bind("127.0.0.1:0").is_ok() {
        let output = Command::new(scratch.join("one/run.sh"))
            .current_dir(&scratch)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout)
            .contains("OK: displayed counts match the fixture"));
    } else {
        eprintln!("skipping staged loopback launch: sockets unavailable");
    }
    let fake = scratch.join("fake");
    fs::create_dir(&fake).unwrap();
    let ldd = fake.join("ldd");
    fs::write(&ldd, "#!/bin/sh\necho 'libmissing.so => not found'\n").unwrap();
    fs::set_permissions(&ldd, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", fake.display(), std::env::var("PATH").unwrap());
    let marker = scratch.join("dashboard-invoked");
    let inspection_marker = scratch.join("ldd-invoked");
    fs::write(&ldd, "#!/bin/sh\ntouch \"$LDD_MARKER\"\nexit 0\n").unwrap();
    let dashboard = scratch.join("one/bin/dashboard");
    let original_dashboard = fs::read(&dashboard).unwrap();
    fs::write(&dashboard, "#!/bin/sh\ntouch \"$STAGE_MARKER\"\n").unwrap();
    fs::set_permissions(&dashboard, fs::Permissions::from_mode(0o755)).unwrap();
    for exe in ["maillog", "dashboard", "counts-tui"] {
        let binary = scratch.join("one/bin").join(exe);
        let contents = fs::read(&binary).unwrap();
        for missing in [false, true] {
            if missing {
                fs::remove_file(&binary).unwrap();
            } else {
                fs::set_permissions(&binary, fs::Permissions::from_mode(0o644)).unwrap();
            }
            let output = Command::new(scratch.join("one/run.sh"))
                .env("PATH", &path)
                .env("STAGE_MARKER", &marker)
                .env("LDD_MARKER", &inspection_marker)
                .current_dir(&scratch)
                .output()
                .unwrap();
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr)
                .contains(&format!("missing or non-executable binary: bin/{exe}")));
            assert!(!marker.exists(), "dashboard pipeline was invoked");
            assert!(!inspection_marker.exists(), "ldd was invoked");
            fs::write(&binary, &contents).unwrap();
            fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    fs::write(&dashboard, &original_dashboard).unwrap();
    fs::write(&ldd, "#!/bin/sh\necho 'libmissing.so => not found'\n").unwrap();
    let output = Command::new(scratch.join("one/run.sh"))
        .env("PATH", path)
        .current_dir(&scratch)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("missing runtime dependency"));
    fs::remove_file(scratch.join("one/assets/sample-maillog.log")).unwrap();
    fs::write(&dashboard, "#!/bin/sh\ntouch \"$STAGE_MARKER\"\n").unwrap();
    fs::set_permissions(&dashboard, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(&ldd, "#!/bin/sh\nexit 0\n").unwrap();
    let output = Command::new(scratch.join("one/run.sh"))
        .env(
            "PATH",
            format!("{}:{}", fake.display(), std::env::var("PATH").unwrap()),
        )
        .env("STAGE_MARKER", &marker)
        .current_dir(&scratch)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr)
        .contains("missing or unreadable asset: assets/sample-maillog.log"));
    assert!(!marker.exists(), "dashboard pipeline was invoked");
    let output = Command::new("bash")
        .arg(&script)
        .arg(scratch.join("one"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    // Relocation: the earlier cases left the stage mutated, so restore the real
    // dashboard binary and the fixture, then move the whole stage away from `one`.
    fs::write(&dashboard, &original_dashboard).unwrap();
    fs::copy(
        root.join("examples/dashboard-demo/sample-maillog.log"),
        scratch.join("one/assets/sample-maillog.log"),
    )
    .unwrap();
    let moved = scratch.join("moved");
    fs::rename(scratch.join("one"), &moved).unwrap();
    assert!(!scratch.join("one").exists());
    let unrelated = scratch.join("unrelated");
    fs::create_dir(&unrelated).unwrap();
    // Build-tool stand-ins record an attempted invocation and fail. Runtime tools
    // (ldd, openssl, mktemp, ...) still come from the host PATH.
    let intercept = scratch.join("intercept");
    fs::create_dir(&intercept).unwrap();
    let build_marker = scratch.join("build-tool-invoked");
    for tool in [
        "cargo", "rustc", "cc", "gcc", "clang", "make", "ld", "cave", "quarry",
    ] {
        let path = intercept.join(tool);
        fs::write(&path, "#!/bin/sh\ntouch \"$BUILD_MARKER\"\nexit 1\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    if std::net::TcpListener::bind("127.0.0.1:0").is_ok() {
        let output = Command::new(moved.join("run.sh"))
            .env(
                "PATH",
                format!("{}:{}", intercept.display(), std::env::var("PATH").unwrap()),
            )
            .env("BUILD_MARKER", &build_marker)
            .current_dir(&unrelated)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout)
            .contains("OK: displayed counts match the fixture"));
        assert!(!build_marker.exists(), "build tool was invoked");
    } else {
        eprintln!("skipping relocated staged launch: sockets unavailable");
    }
    fs::remove_dir_all(scratch).unwrap();
}
