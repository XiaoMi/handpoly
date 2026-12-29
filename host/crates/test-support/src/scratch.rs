//! Scratch roots shared by the integration suites.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A fresh scratch root for one test, exclusive to it.
///
/// `fits` decides whether a candidate root can carry what the caller puts under
/// it - a fixture that starts a daemon asks whether the platform's `sun_path`
/// limit leaves room for the socket path the root would name.
///
/// The environment's temp directory is tried first. On Unix the platform's own
/// `/tmp` is tried as well, because macOS puts the environment's temp directory
/// under a per-user `/var/folders/...` path long enough that no endpoint beneath
/// it fits. A base is canonicalized before any root is built under it: `/tmp` is
/// a symlink to `/private/tmp` on macOS, so an unresolved root would disagree
/// with every path the binary reports for the same file.
///
/// # Panics
/// Fails when no base can hold the root, naming what refused each one.
pub fn root(prefix: &str, name: &str, fits: impl Fn(&Path) -> bool) -> PathBuf {
    root_in(&bases(), prefix, name, fits)
}

/// [`root`] over the bases the caller names, so a test can supply its own order.
fn root_in(bases: &[PathBuf], prefix: &str, name: &str, fits: impl Fn(&Path) -> bool) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let mut refused: Vec<String> = Vec::new();
    for base in bases {
        let base = match std::fs::canonicalize(base) {
            Ok(canonical) => canonical,
            Err(error) => {
                refused.push(format!("{base:?} cannot be resolved: {error}"));
                continue;
            }
        };
        loop {
            let root = base.join(format!(
                "{prefix}-{}-{}-{name}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            if !fits(&root) {
                refused.push(format!(
                    "{root:?} leaves no room for the fixture's endpoint"
                ));
                break;
            }
            match create(&root) {
                Ok(()) => return root,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    refused.push(format!("{root:?} cannot be created: {error}"));
                    break;
                }
            }
        }
    }
    panic!(
        "no temp base holds a {prefix} root named {name}: {}",
        refused.join("; ")
    );
}

/// Create `root` readable by this user only.
///
/// These roots hold each test's `home`, `state` and retained diagnostics, and on
/// macOS they now sit in the shared `/tmp` rather than a per-user temp directory,
/// so the mode is set rather than inherited from the umask.
#[cfg(unix)]
fn create(root: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;
    let mut builder = std::fs::DirBuilder::new();
    builder.mode(0o700);
    builder.create(root)
}

#[cfg(not(unix))]
fn create(root: &Path) -> std::io::Result<()> {
    std::fs::DirBuilder::new().create(root)
}

/// The temp bases to try, in the order they are preferred.
#[cfg(unix)]
fn bases() -> Vec<PathBuf> {
    let mut bases = vec![std::env::temp_dir()];
    let short = PathBuf::from("/tmp");
    if bases.first() != Some(&short) {
        bases.push(short);
    }
    bases
}

#[cfg(not(unix))]
fn bases() -> Vec<PathBuf> {
    vec![std::env::temp_dir()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A base the fixture refuses yields to the next one, and the root that comes
    /// back is the spelling every path inside it is compared against.
    #[test]
    fn a_refused_base_yields_to_the_next_one() {
        let base = |suffix: &str| {
            let path =
                std::env::temp_dir().join(format!("hand-scratch-{}-{suffix}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("a scratch base");
            std::fs::canonicalize(&path).expect("a canonical base")
        };
        let refused = base("refused");
        let accepted = base("accepted");

        let root = root_in(
            &[refused.clone(), accepted.clone()],
            "probe",
            "case",
            |candidate| !candidate.starts_with(&refused),
        );

        assert!(
            root.starts_with(&accepted),
            "the root is built under the base that accepts it: {root:?}"
        );
        assert_eq!(
            root,
            std::fs::canonicalize(&root).expect("a canonical root"),
            "the root is resolved, so it matches the paths the binary reports"
        );
        let _ = std::fs::remove_dir_all(&refused);
        let _ = std::fs::remove_dir_all(&accepted);
    }

    /// A base that accepts the shape but cannot create it is named, not retried
    /// forever.
    #[test]
    fn a_base_that_refuses_every_candidate_is_named() {
        let base = std::env::temp_dir().join(format!("hand-scratch-{}-all", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("a scratch base");
        let failure = std::panic::catch_unwind(|| {
            root_in(std::slice::from_ref(&base), "probe", "case", |_| false)
        });
        let message = failure
            .err()
            .and_then(|payload| payload.downcast_ref::<String>().cloned())
            .expect("a refusal names the base");
        assert!(
            message.contains("leaves no room for the fixture's endpoint"),
            "{message}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
