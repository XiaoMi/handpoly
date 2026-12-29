//! Endpoint location and the exclusive lock that decides ownership.
//!
//! Ownership is a lock, not a name: a daemon opens `<state dir>/daemon.lock` and
//! takes an exclusive non-blocking lock on it. A lock that cannot be taken means
//! this user already has a daemon, so the newcomer reports already-running without
//! touching a file. With the lock taken, the newcomer connects to the socket path
//! before it clears: a connection means something answers - a daemon or a stand-in -
//! so the newcomer releases the lock and reports already-running instead of removing
//! a live endpoint; a refused connection or a missing path is what a killed daemon
//! leaves, so it is removed and bound. On Windows a pipe name is not a filesystem
//! entry: the first-instance flag is what refuses a taken name, so nothing is probed
//! or cleared there.
//!
//! On Unix the socket is `<state dir>/daemon.sock`, created `0600` beside the `0700`
//! state directory and the `0600` lock, so the endpoint is this user's alone; no
//! ownership comparison gates it, and the path length is the platform's judgment -
//! a bind refused as a name too long is one `ipc-unavailable` message naming the
//! path. On Windows the endpoint is a local named pipe whose name is derived from
//! the state directory, so one state directory is one endpoint by construction, and
//! the pipe keeps the platform's default security descriptor.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use hand_contracts::{ErrorKind, ErrorPayload};

use crate::server::Listener;
use crate::sys::set_lock_file_mode;

pub use crate::sys::STATE_DIR_HINT;

/// Where this user's daemon listens, and the directory that holds it.
///
/// On Unix the socket is `<dir>/daemon.sock`; on Windows the socket is the pipe
/// name derived from `dir`. The fields carry no platform of their own so the type
/// itself needs no `cfg`; the methods that fill them live in `sys/unix.rs` and
/// `sys/windows.rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub(crate) dir: PathBuf,
    pub(crate) socket: PathBuf,
}

impl Endpoint {
    /// The endpoint path as the wire and the CLI print it.
    #[must_use]
    pub fn display(&self) -> String {
        self.socket.to_string_lossy().into_owned()
    }

    /// The endpoint a client connects to: a socket path or a pipe name.
    #[must_use]
    pub fn socket_path(&self) -> &Path {
        &self.socket
    }

    /// Resolve the endpoint from the daemon state directory this environment resolves.
    ///
    /// # Errors
    /// Fails when the state directory cannot be resolved; on Windows, also when
    /// the derived name would not fit a local pipe.
    pub fn resolve() -> Result<Self, EndpointError> {
        let state = crate::log::state_dir().map_err(|error| EndpointError::StateDir {
            reason: error.to_string(),
        })?;
        Self::in_dir(state)
    }

    /// Bind the endpoint, giving the serve loop its listener.
    ///
    /// The endpoint is bound here, so the calling thread must already be inside the
    /// runtime that will accept on it: the listener is registered with that
    /// runtime's driver.
    ///
    /// # Errors
    /// Fails when the socket cannot be bound or the first pipe instance cannot
    /// be created. A bind the platform refuses as a name too long is a
    /// [`EndpointError::NameTooLong`].
    fn bind(&self) -> Result<Listener, EndpointError> {
        Listener::bind(self.socket_path()).map_err(|source| {
            if crate::sys::is_name_too_long(&source) {
                EndpointError::NameTooLong {
                    path: self.socket_path().to_path_buf(),
                }
            } else {
                EndpointError::Bind {
                    path: self.socket_path().to_path_buf(),
                    source,
                }
            }
        })
    }
}

/// Outcome of asking for the endpoint.
#[derive(Debug)]
pub enum Claimed {
    /// This process now owns the endpoint and holds the listening socket.
    Acquired(EndpointGuard),
    /// Somebody else owns it; a daemon already answers.
    AlreadyRunning,
}

/// A claimed endpoint: the listener, the lock held for the daemon's lifetime, and
/// the endpoint entry it removes on release.
#[derive(Debug)]
pub struct EndpointGuard {
    endpoint: Endpoint,
    listener: Listener,
    _lock: File,
}

impl EndpointGuard {
    /// The claimed endpoint.
    #[must_use]
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// The listener the serve loop accepts on.
    ///
    /// It is borrowed rather than returned by value so this guard keeps the
    /// endpoint it releases: a listener moved out would leave release guessing
    /// which endpoint it belonged to.
    #[must_use]
    pub fn listener(&mut self) -> &mut Listener {
        &mut self.listener
    }

    /// Remove the endpoint entry and release the lock.
    ///
    /// The removal comes first, while the lock is still held, so a start that takes
    /// the freed lock later cannot bind a path this daemon then removes. Closing the
    /// listener is part of releasing too: it is what stops answering, and on Windows
    /// it is the only thing that removes the pipe name.
    ///
    /// # Errors
    /// Fails when the entry cannot be removed; the caller reports it. Windows has
    /// no entry to remove, so it never fails there.
    pub fn release(self) -> io::Result<()> {
        let cleared = self.endpoint.clear();
        drop(self.listener);
        drop(self._lock);
        cleared.map_err(|error| io::Error::other(error.to_string()))
    }
}

/// Claim `endpoint` for this process, with the lock file where the environment puts it.
///
/// The endpoint is bound here, so the calling thread must already be inside the
/// runtime that will accept on it: the listener is registered with that runtime's
/// driver.
///
/// # Errors
/// Fails when the state directory is unavailable or the lock cannot be taken for a
/// reason other than being held.
pub fn claim(endpoint: &Endpoint) -> Result<Claimed, EndpointError> {
    claim_from(endpoint, crate::log::lock_path())
}

/// Claim `endpoint` with the lock path resolved by the caller, so an
/// unresolvable state directory is testable without touching the environment.
fn claim_from(
    endpoint: &Endpoint,
    lock: Result<PathBuf, crate::log::LogPathError>,
) -> Result<Claimed, EndpointError> {
    let lock_path = lock.map_err(|error| EndpointError::StateDir {
        reason: error.to_string(),
    })?;
    claim_with(endpoint, &lock_path)
}

/// Claim `endpoint` with the lock file at `lock_path`.
///
/// With the lock taken, a socket path that answers is left in place and the claim
/// reports already-running with the lock released; a refused connection or a
/// missing path is cleared and bound.
///
/// The endpoint is bound here, so the calling thread must be inside the runtime
/// that will accept on it: the listener is registered with that runtime's driver.
///
/// # Errors
/// Fails when the lock cannot be taken for a reason other than being held, or the
/// endpoint cannot be cleared and bound.
pub fn claim_with(endpoint: &Endpoint, lock_path: &Path) -> Result<Claimed, EndpointError> {
    let lock = open_lock(lock_path)?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Ok(Claimed::AlreadyRunning),
        Err(std::fs::TryLockError::Error(source)) => {
            return Err(EndpointError::Lock {
                path: lock_path.to_path_buf(),
                source,
            });
        }
    }
    #[cfg(unix)]
    if crate::sys::answers(endpoint.socket_path()) {
        drop(lock);
        return Ok(Claimed::AlreadyRunning);
    }
    endpoint.clear()?;
    let listener = endpoint.bind()?;
    Ok(Claimed::Acquired(EndpointGuard {
        endpoint: endpoint.clone(),
        listener,
        _lock: lock,
    }))
}

/// Open the lock file, creating it private to this user.
fn open_lock(path: &Path) -> Result<File, EndpointError> {
    if let Some(parent) = path.parent() {
        crate::log::prepare_private_dir(parent).map_err(|source| EndpointError::Dir {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    set_lock_file_mode(&mut options);
    options.open(path).map_err(|source| EndpointError::Lock {
        path: path.to_path_buf(),
        source,
    })
}

/// Remove a socket path; a missing file is not a failure.
///
/// # Errors
/// Fails when the path exists and cannot be removed.
pub fn remove_socket(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Everything that can go wrong while locating, claiming or releasing the endpoint.
#[derive(Debug, thiserror::Error)]
pub enum EndpointError {
    /// A directory cannot be created or inspected.
    #[error("the directory {path} is unusable: {source}")]
    Dir {
        /// The directory in question.
        path: PathBuf,
        /// The underlying failure.
        source: io::Error,
    },
    /// The endpoint name is longer than the platform accepts.
    #[error(
        "the endpoint {path} is longer than the platform accepts: the state directory must be \
         shorter"
    )]
    NameTooLong {
        /// The rejected endpoint name.
        path: PathBuf,
    },
    /// The state directory that holds the lock file could not be resolved.
    #[error("the daemon state directory is unusable: {reason}")]
    StateDir {
        /// Why it could not be resolved.
        reason: String,
    },
    /// The lock file could not be opened or locked.
    #[error("the daemon lock {path} is unusable: {source}")]
    Lock {
        /// The lock file in question.
        path: PathBuf,
        /// The underlying failure.
        source: io::Error,
    },
    /// A leftover entry at the socket path could not be removed.
    #[cfg(unix)]
    #[error("cannot clear the endpoint path {path}: {source}")]
    Clear {
        /// The socket path in question.
        path: PathBuf,
        /// The underlying failure.
        source: io::Error,
    },
    /// The endpoint could not be bound.
    #[error("cannot bind a listening endpoint at {path}: {source}")]
    Bind {
        /// The endpoint in question.
        path: PathBuf,
        /// The underlying failure.
        source: io::Error,
    },
}

impl EndpointError {
    /// The stable kind this failure is reported as.
    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        match self {
            EndpointError::Dir { .. }
            | EndpointError::NameTooLong { .. }
            | EndpointError::StateDir { .. }
            | EndpointError::Lock { .. }
            | EndpointError::Bind { .. } => ErrorKind::IpcUnavailable,
            #[cfg(unix)]
            EndpointError::Clear { .. } => ErrorKind::IpcUnavailable,
        }
    }

    /// The structured payload this failure is reported as.
    #[must_use]
    pub fn payload(&self) -> ErrorPayload {
        let payload = ErrorPayload::new(self.kind(), self.to_string());
        match self {
            EndpointError::StateDir { .. } => payload.with_hint(STATE_DIR_HINT),
            _ => payload,
        }
    }
}

#[cfg(test)]
mod tests;

/// The endpoint name only Windows has: it is derived, not resolved from a path.
#[cfg(all(test, windows))]
mod windows {
    use super::{claim_with, Claimed, Endpoint};
    use std::fs;
    use std::path::{Path, PathBuf};

    use crate::test_support::case;

    /// A scratch state directory that removes itself.
    struct Scratch {
        path: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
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

    /// A current-thread runtime, because a claim creates the first pipe instance
    /// and registers it with the runtime that will accept on it.
    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime")
    }

    /// The name is derived from the state directory alone: one directory names one
    /// pipe whatever its spelling, two directories never share one, and there is no
    /// runtime directory to report or to create.
    #[test]
    fn the_endpoint_name_is_derived_from_the_state_directory() {
        case("the same directory names the same pipe", || {
            let state = Path::new(r"C:\Users\bench\AppData\Local\hand");
            let first = Endpoint::in_dir(state).expect("an endpoint");
            let second = Endpoint::in_dir(state).expect("an endpoint");
            assert_eq!(first.socket_path(), second.socket_path());
            assert_eq!(first, second);
        });

        case("the name renders a pipe path", || {
            let endpoint =
                Endpoint::in_dir(r"C:\Users\bench\AppData\Local\hand").expect("an endpoint");
            let rendered = endpoint.display();
            let hex = rendered
                .strip_prefix(r"\\.\pipe\hand-")
                .unwrap_or_else(|| panic!("the endpoint must be a pipe path, got {rendered}"));
            assert_eq!(hex.len(), 32, "{rendered}");
            assert!(
                hex.chars()
                    .all(|digit| digit.is_ascii_digit() || ('a'..='f').contains(&digit)),
                "the digest must be 32 lower-case hex digits: {rendered}"
            );
        });

        case("two directories name two endpoints", || {
            let first = Endpoint::in_dir(r"C:\Users\bench\state-a").expect("an endpoint");
            let second = Endpoint::in_dir(r"C:\Users\bench\state-b").expect("an endpoint");
            assert_ne!(
                first.socket_path(),
                second.socket_path(),
                "different state directories must not share a pipe"
            );

            let upper = Endpoint::in_dir(r"C:\USERS\bench\STATE-A").expect("an endpoint");
            assert_eq!(
                first.socket_path(),
                upper.socket_path(),
                "casing must not name a second endpoint"
            );
        });

        case("the endpoint reports the state directory", || {
            let state = Path::new(r"C:\Users\bench\AppData\Local\hand");
            let endpoint = Endpoint::in_dir(state).expect("an endpoint");
            assert_eq!(endpoint.dir(), state);
        });
    }

    /// A first claim succeeds, a second reports already-running, and releasing the
    /// first lets the next one succeed.
    #[test]
    fn claim_ownership_moves_only_when_the_holder_releases() {
        runtime().block_on(async {
            let scratch = Scratch::new("claim");
            let endpoint = Endpoint::in_dir(scratch.path()).expect("an endpoint");

            let guard = match claim_with(&endpoint, &scratch.lock()).expect("a first claim") {
                Claimed::Acquired(guard) => guard,
                Claimed::AlreadyRunning => panic!("a fresh endpoint must not be claimed already"),
            };
            match claim_with(&endpoint, &scratch.lock()).expect("a second claim") {
                Claimed::AlreadyRunning => {}
                Claimed::Acquired(_) => panic!("a second claim must report already-running"),
            }
            guard.release().expect("the endpoint is releasable");

            let again = match claim_with(&endpoint, &scratch.lock()).expect("a claim after release")
            {
                Claimed::Acquired(guard) => guard,
                Claimed::AlreadyRunning => panic!("a released endpoint must be claimable again"),
            };
            again.release().expect("the endpoint is releasable");
        });
    }
}
