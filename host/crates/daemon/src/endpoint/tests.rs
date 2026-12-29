use super::{claim_from, claim_with, Claimed, Endpoint};
use std::fs;
use std::path::{Path, PathBuf};

use crate::test_support::case;

/// A scratch directory that removes itself, so a failing test leaves nothing.
pub(crate) struct Scratch {
    path: PathBuf,
}

impl Scratch {
    pub(crate) fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("hand-endpoint-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("a scratch directory");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn lock(&self) -> PathBuf {
        self.path.join("daemon.lock")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// A current-thread runtime, because a claim binds the endpoint and registers
/// it with the runtime that will accept on it.
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
}

/// A live claim refuses a second one, and giving it up hands ownership to the
/// next claim rather than leaving the endpoint claimed forever.
#[test]
fn a_claim_is_acquired_once_and_released() {
    case("a second claim reports already running", || {
        let base = Scratch::new("second");
        let endpoint = Endpoint::in_dir(base.path()).expect("an endpoint");
        let (first, second) = runtime().block_on(async {
            let first = claim_with(&endpoint, &base.lock()).expect("a fresh claim");
            let second = claim_with(&endpoint, &base.lock()).expect("a second claim");
            (first, second)
        });
        assert!(matches!(first, Claimed::Acquired(_)));
        assert!(
            matches!(second, Claimed::AlreadyRunning),
            "second claim was {second:?}"
        );
        if let Claimed::Acquired(guard) = first {
            guard.release().expect("the endpoint is releasable");
        }
    });

    case("a released claim can be taken again", || {
        let base = Scratch::new("released");
        let endpoint = Endpoint::in_dir(base.path()).expect("an endpoint");
        runtime().block_on(async {
            let guard = match claim_with(&endpoint, &base.lock()).expect("a first claim") {
                Claimed::Acquired(guard) => guard,
                Claimed::AlreadyRunning => {
                    panic!("a fresh endpoint must not be claimed already")
                }
            };
            guard.release().expect("the endpoint is releasable");
            let again = match claim_with(&endpoint, &base.lock()).expect("a claim after release") {
                Claimed::Acquired(guard) => guard,
                Claimed::AlreadyRunning => {
                    panic!("a released endpoint must be claimable again")
                }
            };
            again.release().expect("the endpoint is releasable");
        });
    });
}

#[test]
fn an_unresolvable_state_directory_is_reported_as_ipc_unavailable() {
    let base = Scratch::new("state-dir");
    let endpoint = Endpoint::in_dir(base.path()).expect("an endpoint");
    let error = claim_from(&endpoint, Err(crate::log::LogPathError))
        .expect_err("an unresolvable state directory is refused");
    assert_eq!(error.kind(), hand_contracts::ErrorKind::IpcUnavailable);
    let message = error.payload().message;
    assert!(
        message.contains("daemon.lock"),
        "the message must name the intended lock file: {message}"
    );
    if cfg!(windows) {
        assert!(message.contains("LOCALAPPDATA"), "{message}");
    } else {
        assert!(message.contains("HOME"), "{message}");
    }
    assert!(
        !message.contains(" is unusable: No such file"),
        "no fabricated io error may be reported: {message}"
    );
}

/// A socket that answers with the lock free is left in place, and the claim
/// answers already-running with the lock released.
#[cfg(unix)]
#[test]
fn a_live_socket_is_left_alone() {
    let base = Scratch::new("live");
    let endpoint = Endpoint::in_dir(base.path()).expect("an endpoint");
    let listener =
        std::os::unix::net::UnixListener::bind(endpoint.socket_path()).expect("a listener");
    let claimed = runtime()
        .block_on(async { claim_with(&endpoint, &base.lock()) })
        .expect("a claim against a live socket");
    assert!(
        matches!(claimed, Claimed::AlreadyRunning),
        "a live socket must not be claimed, it was {claimed:?}"
    );
    assert!(
        std::os::unix::net::UnixStream::connect(endpoint.socket_path()).is_ok(),
        "the live listener must still answer after the refused claim"
    );
    drop(listener);
}

/// A socket file a killed listener left behind is replaced by the next claim.
#[cfg(unix)]
#[test]
fn a_stale_socket_is_replaced() {
    let base = Scratch::new("stale");
    let endpoint = Endpoint::in_dir(base.path()).expect("an endpoint");
    let killed =
        std::os::unix::net::UnixListener::bind(endpoint.socket_path()).expect("a listener to kill");
    drop(killed);
    assert!(
        endpoint.socket_path().exists(),
        "a killed listener leaves its socket file behind"
    );
    let claimed = runtime()
        .block_on(async { claim_with(&endpoint, &base.lock()) })
        .expect("a claim against a stale socket");
    assert!(
        matches!(claimed, Claimed::Acquired(_)),
        "a stale socket must be replaced, it was {claimed:?}"
    );
}

/// A bind the platform refuses as a name too long is one refusal naming the
/// path and the state directory, not a socket error from deep inside.
#[cfg(unix)]
#[test]
fn an_overlong_socket_path_names_the_state_directory() {
    let base = Scratch::new(&"long".repeat(40));
    let endpoint = Endpoint::in_dir(base.path()).expect("an endpoint");
    assert!(
        endpoint.socket_path().as_os_str().len() > 107,
        "{} must exceed the platform's socket path",
        endpoint.socket_path().display()
    );
    let error = runtime()
        .block_on(async { claim_with(&endpoint, &base.lock()) })
        .expect_err("an overlong socket path is refused");
    assert_eq!(error.kind(), hand_contracts::ErrorKind::IpcUnavailable);
    let message = error.payload().message;
    assert!(
        message.contains(&endpoint.socket_path().to_string_lossy().into_owned()),
        "the message must name the path: {message}"
    );
    assert!(
        message.contains("the state directory must be shorter"),
        "the message must say what to shorten: {message}"
    );
}

/// The endpoint sits in the state directory and is private to its user: the
/// directory is `0700`, the lock and the socket are `0600`, and the socket is
/// `<state dir>/daemon.sock`.
#[cfg(unix)]
#[test]
fn the_endpoint_is_private_to_its_user() {
    use std::os::unix::fs::PermissionsExt;

    let base = Scratch::new("private");
    let endpoint = Endpoint::in_dir(base.path()).expect("an endpoint");
    assert_eq!(
        endpoint.socket_path(),
        base.path().join("daemon.sock"),
        "the socket is <state dir>/daemon.sock"
    );
    fs::set_permissions(base.path(), fs::Permissions::from_mode(0o755)).expect("a loose mode");
    let claimed = runtime()
        .block_on(async { claim_with(&endpoint, &base.lock()) })
        .expect("a fresh claim");
    assert!(matches!(claimed, Claimed::Acquired(_)));
    let mode = |path: &Path| fs::metadata(path).expect("the file").permissions().mode() & 0o777;
    assert_eq!(
        mode(base.path()),
        0o700,
        "directory mode is {:o}",
        mode(base.path())
    );
    assert_eq!(
        mode(&base.lock()),
        0o600,
        "lock mode is {:o}",
        mode(&base.lock())
    );
    assert_eq!(
        mode(endpoint.socket_path()),
        0o600,
        "socket mode is {:o}",
        mode(endpoint.socket_path())
    );
    if let Claimed::Acquired(guard) = claimed {
        guard.release().expect("the socket is removable");
    }
}
