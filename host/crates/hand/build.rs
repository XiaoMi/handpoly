//! Bakes the commit the binary is built from into `hand --version`.
//!
//! `git rev-parse --short HEAD` is read from the manifest directory, so git
//! resolves the repository itself whether the tree is a plain checkout or a
//! linked worktree. A tree with no checkout - a source tarball, a crate package -
//! has no commit to name, so the script emits nothing for `HAND_COMMIT` and the
//! version line omits the parenthesised part instead of printing a placeholder.

use std::path::Path;
use std::process::Command;

fn main() {
    set_commit();
    set_rerun();
}

/// Print the abbreviated `HEAD` hash as `HAND_COMMIT`, or say once why not.
///
/// The build must not fail for want of a commit: a tarball build is a legitimate
/// build, and ripgrep and rust-analyzer both let `git` be absent.
fn set_commit() {
    let output = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output();
    let rev = match output {
        Ok(output) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        }
        Ok(output) => {
            println!(
                "cargo:warning=`git rev-parse --short HEAD` failed ({}), so this build's \
                 --version names no commit: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            );
            return;
        }
        Err(e) => {
            println!(
                "cargo:warning=could not run `git rev-parse --short HEAD` ({e}), so this \
                 build's --version names no commit"
            );
            return;
        }
    };
    if rev.is_empty() {
        println!(
            "cargo:warning=`git rev-parse --short HEAD` printed nothing, so this build's \
             --version names no commit"
        );
        return;
    }
    println!("cargo:rustc-env=HAND_COMMIT={rev}");
}

/// Re-run this script when the commit moves, which is the only input whose
/// change alters what it prints.
///
/// Walks up from the manifest directory because the package sits below the
/// repository root. A new commit does not touch `.git/HEAD`, which holds the
/// branch name, so the ref it points at is watched too; that is the file a
/// commit, a checkout or a rebase rewrites. A linked worktree's `.git` is a file
/// that points elsewhere, so there is no `HEAD` on this walk to watch: the commit
/// is still right whenever the script runs, and the next edit to this crate picks
/// up a new one. That is a stale-fingerprint risk, not a missing commit, so it is
/// left silent; `set_commit` already speaks when there is no commit at all.
fn set_rerun() {
    let Some(manifest_dir) = std::env::var_os("CARGO_MANIFEST_DIR") else {
        return;
    };
    for dir in Path::new(&manifest_dir).ancestors() {
        let git_dir = dir.join(".git");
        let head = git_dir.join("HEAD");
        if !head.is_file() {
            continue;
        }
        println!("cargo:rerun-if-changed={}", head.display());
        if let Ok(head) = std::fs::read_to_string(&head) {
            // `HEAD` is either `ref: refs/heads/<branch>` or a bare hash (detached);
            // only the former names a second file to watch.
            if let Some(reference) = head.strip_prefix("ref: ").map(str::trim) {
                println!(
                    "cargo:rerun-if-changed={}",
                    git_dir.join(reference).display()
                );
            }
        }
        return;
    }
}
