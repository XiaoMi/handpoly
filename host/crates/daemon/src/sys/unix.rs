//! The Unix backend: a socket endpoint inside the state directory, private `0700`
//! directories, and the `HOME`-anchored state location Unix has.
//!
//! `sys/mod.rs` selects this file on Unix and `sys/windows.rs` on Windows. Everything
//! here is a Unix fact: a bound socket file with a mode, and the absence of a state
//! location of its own (on Unix `/tmp` and `/etc` are not per-user locations, so an
//! unset environment is an error rather than a fallback).

use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::endpoint::{remove_socket, Endpoint, EndpointError};
use crate::sys::STATE_SUBDIR;

/// One accepted client connection.
///
/// A Unix stream and a named pipe instance both read and write newline-delimited
/// bytes, so naming the transport here is what keeps the whole serve loop free of a
/// platform in its signature.
pub type Connection = tokio::net::UnixStream;

/// The listening endpoint the serve loop accepts from.
///
/// The two transports differ in what a listener *is*: a bound socket file on Unix,
/// and a pool of pipe instances on Windows, where one instance is always armed so a
/// client never finds the endpoint unserved while another connection is being
/// handled. Both hide behind [`Listener::accept`], which yields a [`Connection`].
#[derive(Debug)]
pub struct Listener {
    inner: tokio::net::UnixListener,
}

/// The socket file is private to this user.
const SOCKET_FILE_MODE: u32 = 0o600;

impl Listener {
    /// Bind `addr` and register it with the runtime the caller is in.
    ///
    /// The socket file is created `0600`, so the endpoint beside the `0700` state
    /// directory and the `0600` lock answers for this user alone.
    ///
    /// # Errors
    /// Fails when the socket cannot be bound, its mode cannot be set, or it cannot
    /// be registered with the runtime.
    pub fn bind(addr: &Path) -> io::Result<Self> {
        let bound = std::os::unix::net::UnixListener::bind(addr)?;
        fs::set_permissions(addr, Permissions::from_mode(SOCKET_FILE_MODE))?;
        bound.set_nonblocking(true)?;
        Ok(Self {
            inner: tokio::net::UnixListener::from_std(bound)?,
        })
    }

    /// Accept the next connection.
    ///
    /// # Errors
    /// Fails when the socket cannot accept.
    pub async fn accept(&mut self) -> io::Result<Connection> {
        let (stream, _peer) = self.inner.accept().await?;
        Ok(stream)
    }
}

/// The state directory of this OS user: `$HOME/.local/state/hand`.
///
/// Unix has no per-user state location of its own - `/tmp` would put the lock and
/// the log beside nobody's home - so an unset `HOME` leaves nothing to answer.
pub fn state_dir() -> Option<PathBuf> {
    non_empty_env("HOME").map(|home| home.join(".local").join("state").join(STATE_SUBDIR))
}

/// The state directory holds the lock and the log, so it is private to this user.
pub const STATE_DIR_MODE: u32 = 0o700;

/// Create `path` as a directory only this user can enter, tightening an existing one.
///
/// Isolation comes from the platform: the directory is created `0700` and an
/// existing one is tightened to it, so the log and the lock are unreachable by other
/// users. Nothing is deleted or truncated.
///
/// # Errors
/// Fails when the directory cannot be created, inspected or tightened.
pub fn prepare_private_dir_impl(path: &Path) -> io::Result<()> {
    if !path.exists() {
        DirBuilder::new()
            .recursive(true)
            .mode(STATE_DIR_MODE)
            .create(path)?;
    }
    let metadata = fs::metadata(path)?;
    if metadata.permissions().mode() & 0o777 != STATE_DIR_MODE {
        fs::set_permissions(path, Permissions::from_mode(STATE_DIR_MODE))?;
    }
    Ok(())
}

/// The one variable Unix reads for the daemon's files is missing.
pub const STATE_PATH_FAILURE: &str =
    "HOME is not set, so `$HOME/.local/state/hand/daemon.lock` has no location";

/// Render `rendered` for a diagnostic.
///
/// Unix has no verbatim spelling, and a backslash there is an ordinary file-name
/// byte, so a leading `\\?\` is part of the name rather than a prefix to remove.
pub fn render_readable_path(rendered: &str) -> String {
    rendered.to_owned()
}

/// Name of the socket inside the state directory.
pub const SOCKET_FILE_NAME: &str = "daemon.sock";

/// The instruction that reaches a state directory, named per platform.
///
/// The same directory failure can surface from the endpoint name, the lock file or
/// the log, so the text lives beside the failure instead of with one of its callers:
/// a hint that only the CLI knows is missing from every other report.
pub const STATE_DIR_HINT: &str = "set HOME so the lock and the log have a location";

/// The lock file is private to this user.
const LOCK_FILE_MODE: u32 = 0o600;

/// Make a newly created lock file private to this user.
pub(crate) fn set_lock_file_mode(options: &mut OpenOptions) {
    options.mode(LOCK_FILE_MODE);
}

impl Endpoint {
    /// The endpoint `dir` names: `dir/daemon.sock`.
    ///
    /// The path length is not judged here: a bind the platform refuses as a name too
    /// long is what reports it, naming the path.
    pub fn in_dir(dir: impl Into<PathBuf>) -> Result<Self, EndpointError> {
        let dir = dir.into();
        Ok(Self {
            socket: dir.join(SOCKET_FILE_NAME),
            dir,
        })
    }

    /// The directory holding the socket.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Remove whatever the endpoint left behind, so the next claim starts clean.
    pub(crate) fn clear(&self) -> Result<(), EndpointError> {
        remove_socket(self.socket_path()).map_err(|source| EndpointError::Clear {
            path: self.socket_path().to_path_buf(),
            source,
        })
    }
}

/// Whether something answers at `path`.
pub(crate) fn answers(path: &Path) -> bool {
    std::os::unix::net::UnixStream::connect(path).is_ok()
}

/// Whether a bind failure is the platform refusing the name as too long.
pub(crate) fn is_name_too_long(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::InvalidInput
}

fn non_empty_env(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}
