use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "cave-rss-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    /// A script run through `/bin/sh`, so no freshly written file is exec'd
    /// directly. Each invocation appends one line to the returned log.
    fn fixture(&self, body: &str) -> (PathBuf, PathBuf) {
        let script = self.0.join("fixture.sh");
        let log = self.0.join("log");
        fs::write(&script, format!("echo run >> \"$1\"\n{body}\n")).unwrap();
        (script, log)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn run_rss(runs: Option<&str>, args: &[&Path]) -> Output {
    let runner = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/run_rss.py");
    let mut command = Command::new("python3");
    // `-I` ignores PYTHON* variables; the script still sees RUNS.
    command.arg("-I").arg(runner).args(args).env_remove("RUNS");
    if let Some(runs) = runs {
        command.env("RUNS", runs);
    }
    command.output().unwrap()
}

fn run_fixture(runs: Option<&str>, script: &Path, log: &Path) -> Output {
    run_rss(runs, &[Path::new("/bin/sh"), script, log])
}

fn stderr_of(output: &Output) -> String {
    let stderr = String::from_utf8(output.stderr.clone()).unwrap();
    assert!(!stderr.contains("Traceback"), "{stderr}");
    stderr
}

fn invocations(log: &Path) -> usize {
    fs::read_to_string(log).map_or(0, |text| text.lines().count())
}

#[test]
fn missing_command_is_rejected() {
    let output = run_rss(None, &[]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = stderr_of(&output);
    assert!(stderr.starts_with("run_rss: missing command"), "{stderr}");
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
}

#[test]
fn invalid_runs_are_rejected_before_the_command_starts() {
    for runs in ["", "abc", "1.5", "0", "-3"] {
        let scratch = Scratch::new();
        let (script, log) = scratch.fixture("exit 0");
        let output = run_fixture(Some(runs), &script, &log);
        assert_eq!(output.status.code(), Some(2), "{runs:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{runs:?}: {output:?}");
        let stderr = stderr_of(&output);
        assert!(
            stderr.starts_with("run_rss: RUNS must be a positive integer"),
            "{runs:?}: {stderr}"
        );
        assert_eq!(stderr.lines().count(), 1, "{runs:?}: {stderr}");
        assert_eq!(invocations(&log), 0, "{runs:?}");
    }
}

#[test]
fn unexecutable_commands_fail_concisely() {
    let scratch = Scratch::new();
    let absent = scratch.0.join("absent");
    let not_executable = scratch.0.join("plain-file");
    fs::write(&not_executable, "data\n").unwrap();
    for command in [absent.as_path(), &not_executable, Path::new("")] {
        let output = run_rss(Some("3"), &[command]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let stderr = stderr_of(&output);
        assert!(stderr.starts_with("run_rss: cannot execute "), "{stderr}");
        assert!(stderr.contains("command failed status="), "{stderr}");
        assert_eq!(stderr.lines().count(), 2, "{stderr}");
    }
}

#[test]
fn successful_command_reports_requested_runs_and_statistics() {
    for (runs, expected) in [(None, 5), (Some("1"), 1), (Some("3"), 3)] {
        let scratch = Scratch::new();
        let (script, log) = scratch.fixture("echo child-output");
        let output = run_fixture(runs, &script, &log);
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        assert_eq!(invocations(&log), expected);

        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(stdout.lines().count(), 1, "{stdout}");
        let fields: Vec<_> = stdout
            .split_whitespace()
            .map(|field| field.split_once('=').unwrap())
            .collect();
        let names: Vec<_> = fields.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names,
            [
                "runs",
                "time_ms_min",
                "time_ms_median",
                "time_ms_max",
                "rss_kb_min",
                "rss_kb_median",
                "rss_kb_max",
            ]
        );
        assert_eq!(fields[0].1, expected.to_string());
        let values: Vec<f64> = fields[1..]
            .iter()
            .map(|(_, value)| value.parse().unwrap())
            .collect();
        for spread in values.chunks(3) {
            assert!(spread[0] <= spread[1] && spread[1] <= spread[2], "{stdout}");
        }
        assert!(values[3] > 0.0, "{stdout}");
    }
}

#[test]
fn failing_child_is_nonzero_and_reports_no_statistics() {
    // Fail immediately, and fail only after one successful run.
    for (body, expected) in [
        ("exit 23", 1),
        ("[ \"$(wc -l < \"$1\")\" -lt 2 ] || exit 23", 2),
    ] {
        let scratch = Scratch::new();
        let (script, log) = scratch.fixture(body);
        let output = run_fixture(Some("4"), &script, &log);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert_eq!(stderr_of(&output), "command failed status=5888\n");
        assert_eq!(invocations(&log), expected);
    }
}
