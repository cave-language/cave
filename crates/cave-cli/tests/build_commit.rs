//! `build.rs` names the commit `cave --version` reports (ADR 0169). These
//! tests run the same build script in a tiny crate inside a scratch git
//! repository, so they need `git` and `cargo` but not a compiler rebuild.

use std::path::{Path, PathBuf};
use std::process::Command;

fn have(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("run git");
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

struct Probe {
    root: PathBuf,
    krate: PathBuf,
    target: PathBuf,
}

impl Probe {
    /// A repository with a crate at `sub/` whose build script is Cave's.
    fn new(tag: &str) -> Probe {
        let root =
            std::env::temp_dir().join(format!("cave-build-commit-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let krate = root.join("repo/sub");
        std::fs::create_dir_all(krate.join("src")).unwrap();
        std::fs::write(
            krate.join("Cargo.toml"),
            "[package]\nname = \"probe\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[workspace]\n",
        )
        .unwrap();
        std::fs::write(
            krate.join("src/main.rs"),
            "fn main() { println!(\"{}\", env!(\"CAVE_BUILD_COMMIT\")); }\n",
        )
        .unwrap();
        std::fs::copy(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("build.rs"),
            krate.join("build.rs"),
        )
        .unwrap();
        let target = root.join("target");
        Probe {
            root,
            krate,
            target,
        }
    }

    fn repo(&self) -> PathBuf {
        self.root.join("repo")
    }

    /// Build (incrementally) and run the probe: the commit it reports.
    fn commit(&self) -> String {
        let o = Command::new(env!("CARGO"))
            .args(["run", "-q", "--offline"])
            .current_dir(&self.krate)
            .env("CARGO_TARGET_DIR", &self.target)
            .env_remove("CAVE_BUILD_COMMIT")
            .output()
            .expect("cargo run probe");
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn version_commit_follows_head_after_refs_are_packed() {
    if !have("git") {
        eprintln!("skipping: no git");
        return;
    }
    let p = Probe::new("packed");
    let repo = p.repo();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "one"]);
    let short = |r: &Path| git(r, &["rev-parse", "--short=12", "HEAD"]);
    assert_eq!(p.commit(), short(&repo));
    // Pack the refs: the loose branch file is gone, and the next commit
    // recreates it without touching HEAD or packed-refs (review of 9a6f8bc).
    // Build while the branch exists only in packed-refs, then commit.
    git(&repo, &["pack-refs", "--all"]);
    assert_eq!(p.commit(), short(&repo));
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "two"]);
    assert_eq!(p.commit(), short(&repo));
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "three"]);
    assert_eq!(p.commit(), short(&repo));
    // A nested branch name whose directory is gone after packing.
    git(&repo, &["checkout", "-q", "-b", "feat/x"]);
    git(&repo, &["pack-refs", "--all"]);
    assert_eq!(p.commit(), short(&repo));
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "four"]);
    assert_eq!(p.commit(), short(&repo));
}

#[test]
fn version_commit_is_unknown_inside_an_unrelated_repository() {
    if !have("git") {
        eprintln!("skipping: no git");
        return;
    }
    let p = Probe::new("foreign");
    // The repository tracks nothing of the crate: an exported tree that
    // was unpacked inside someone else's checkout.
    let repo = p.repo();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "outer"]);
    assert_eq!(p.commit(), "unknown");
}
