//! Records the commit the compiler was built from, for `cave --version`
//! (ADR 0169 versioning). `CAVE_BUILD_COMMIT` overrides it, for a build from
//! an exported source tree; otherwise `git rev-parse` is asked, and
//! `unknown` is used when that fails or when the enclosing repository is not
//! Cave's own (a tree unpacked inside another repository). No dependency
//! and no network.

use std::path::{Path, PathBuf};
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// Ask cargo to rerun when `path` changes, if it exists: a missing file
/// would make cargo rebuild this crate on every run.
fn watch(path: PathBuf) {
    if path.exists() {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}

/// The commit of the repository this crate is tracked in, watching the files
/// that move when HEAD does: HEAD, the branch ref it names, and packed-refs
/// (in the common directory, which a linked worktree shares).
fn repository_commit(dir: &Path) -> Option<String> {
    // This crate's own build script must be tracked here; otherwise the
    // repository found is an unrelated one that contains this tree.
    git(dir, &["ls-files", "--error-unmatch", "build.rs"])?;
    let git_dir = PathBuf::from(git(dir, &["rev-parse", "--absolute-git-dir"])?);
    let common = git(dir, &["rev-parse", "--git-common-dir"])
        .map(|c| dir.join(c))
        .unwrap_or_else(|| git_dir.clone());
    watch(git_dir.join("HEAD"));
    watch(common.join("packed-refs"));
    if let Some(r) = git(dir, &["symbolic-ref", "-q", "HEAD"]) {
        // Watch the directory that holds the branch ref, not the ref file:
        // after `git pack-refs` the loose file is gone, and the next commit
        // creates it without touching HEAD or packed-refs. Cargo scans a
        // watched directory, so the new file is noticed (review of 9a6f8bc).
        // For `refs/heads/a/b`, `refs/heads/a` may be gone too: watch the
        // nearest directory that exists.
        // Never above `refs`, which would watch the whole git directory.
        let mut d = common.join(r);
        while d.pop() && d.starts_with(common.join("refs")) {
            if d.is_dir() {
                watch(d);
                break;
            }
        }
    }
    git(dir, &["rev-parse", "--short=12", "HEAD"])
}

fn main() {
    println!("cargo:rerun-if-env-changed=CAVE_BUILD_COMMIT");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let commit = match std::env::var("CAVE_BUILD_COMMIT") {
        Ok(c) if !c.trim().is_empty() => c.trim().to_string(),
        _ => repository_commit(dir).unwrap_or_else(|| "unknown".into()),
    };
    println!("cargo:rustc-env=CAVE_BUILD_COMMIT={commit}");
}
