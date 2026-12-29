//! The Windows endpoint as its callers see it: the name a state home resolves,
//! and what claiming it reports to a second claimant.
//!
//! Only the public API is exercised here - `Endpoint::resolve`, `claim` and
//! `Claimed` - because this target exists to prove the surface the CLI and the
//! daemon share, not the derivation logic a unit test beside the code already
//! covers.

#![cfg(windows)]

use hand_daemon::{claim, Claimed, Endpoint};
use std::fs;
use std::path::{Path, PathBuf};

/// A scratch state home that removes itself.
///
/// The state home is a directory, not the state directory itself: `state_dir()`
/// appends `hand`, so a test that wrote into the home directly would pass for the
/// wrong reason.
struct StateHome {
    path: PathBuf,
}

impl StateHome {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("hand-endpoint-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("a scratch state home");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn state_dir(&self) -> PathBuf {
        self.path.join("hand")
    }
}

impl Drop for StateHome {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// A current-thread runtime, because a claim creates the first pipe instance and
/// registers it with the runtime that will accept on it.
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
}

/// A state home resolves a pipe endpoint, the first claim owns it, a second claim
/// reports the daemon already running, and releasing lets the next claim succeed.
///
/// One test rather than four, because `Endpoint::resolve` and `claim` read the
/// process environment and the environment is process-wide: splitting this test
/// would let two of its parts race on `LOCALAPPDATA`.
#[test]
fn a_claim_owns_the_endpoint_until_it_is_released() {
    let home = StateHome::new("claim");
    std::env::set_var("LOCALAPPDATA", home.path());

    let endpoint = Endpoint::resolve().expect("an endpoint from the scratch state home");
    assert_eq!(
        endpoint.dir(),
        home.state_dir(),
        "the endpoint is derived from `<LOCALAPPDATA>\\hand`"
    );
    let rendered = endpoint.display();
    let digest = rendered
        .strip_prefix(r"\\.\pipe\hand-")
        .unwrap_or_else(|| panic!("the resolved endpoint must be a pipe path, got {rendered}"));
    assert_eq!(digest.len(), 32, "{rendered}");
    assert!(
        digest
            .chars()
            .all(|digit| digit.is_ascii_digit() || ('a'..='f').contains(&digit)),
        "the digest must be 32 lower-case hex digits: {rendered}"
    );

    runtime().block_on(async {
        let guard = match claim(&endpoint).expect("a first claim") {
            Claimed::Acquired(guard) => guard,
            Claimed::AlreadyRunning => panic!("a fresh endpoint must not be claimed already"),
        };
        assert_eq!(
            guard.endpoint().socket_path(),
            endpoint.socket_path(),
            "the guard owns the endpoint that was asked for"
        );

        match claim(&endpoint).expect("a second claim") {
            Claimed::AlreadyRunning => {}
            Claimed::Acquired(guard) => {
                let owned = guard.endpoint().display();
                panic!("a second claim must report already-running, it acquired {owned}");
            }
        }

        guard.release().expect("the endpoint is releasable");

        let again = match claim(&endpoint).expect("a claim after release") {
            Claimed::Acquired(guard) => guard,
            Claimed::AlreadyRunning => panic!("a released endpoint must be claimable again"),
        };
        again.release().expect("the endpoint is releasable");
    });
}
