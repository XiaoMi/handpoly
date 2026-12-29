//! The Windows backend: a named-pipe endpoint derived from the state directory, the
//! `%LOCALAPPDATA%` state location, and the verbatim path spelling Windows produces.
//!
//! `sys/mod.rs` selects this file on Windows and `sys/unix.rs` on Unix. Everything
//! here is a Windows fact: a pipe name rather than a socket file, `%LOCALAPPDATA%`
//! as the state location no other variable overrides, ACLs instead of mode bits,
//! and a `\\?\` prefix that a person reading a message should not see.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use crate::endpoint::{Endpoint, EndpointError};
use crate::sys::STATE_SUBDIR;

/// One accepted client connection.
///
/// A Unix stream and a named pipe instance both read and write newline-delimited
/// bytes, so naming the transport here is what keeps the whole serve loop free of a
/// platform in its signature.
pub type Connection = tokio::net::windows::named_pipe::NamedPipeServer;

/// The listening endpoint the serve loop accepts from.
///
/// The two transports differ in what a listener *is*: a bound socket file on Unix,
/// and a pool of pipe instances on Windows, where one instance is always armed so a
/// client never finds the endpoint unserved while another connection is being
/// handled. Both hide behind [`Listener::accept`], which yields a [`Connection`].
#[derive(Debug)]
pub struct Listener {
    name: PathBuf,
    /// The instance the next [`Listener::accept`] waits on.
    armed: Option<tokio::net::windows::named_pipe::NamedPipeServer>,
}

impl Listener {
    /// Create the first pipe instance of `name`.
    ///
    /// The first instance carries `FILE_FLAG_FIRST_PIPE_INSTANCE`, so a second process
    /// binding the same name fails loudly instead of interleaving two daemons on one
    /// endpoint. Every later instance omits the flag, because the flag is only legal
    /// while no other instance exists.
    ///
    /// # Errors
    /// Fails when the instance cannot be created, which includes another process
    /// already owning the name.
    pub fn bind(name: &Path) -> io::Result<Self> {
        Ok(Self {
            name: name.to_path_buf(),
            armed: Some(pipe_instance(name, true)?),
        })
    }

    /// Wait for a client on the armed instance and arm the next one.
    ///
    /// The instance stays in this struct while the wait is pending. `connect` is
    /// cancel safe, but dropping the instance is not: a serve loop that cancels this
    /// future after a client connected closes that client's pipe before its request is
    /// ever read - measured at 17 of 30 `device list` requests, the answer-less close
    /// design D14's read alone does not explain.
    ///
    /// # Errors
    /// Fails when an instance cannot be created or a client cannot connect.
    pub async fn accept(&mut self) -> io::Result<Connection> {
        if self.armed.is_none() {
            self.armed = Some(pipe_instance(&self.name, false)?);
        }
        let armed = self
            .armed
            .as_ref()
            .ok_or_else(|| io::Error::other("no pipe instance is armed"))?;
        armed.connect().await?;
        // Nothing below awaits, so the connected instance cannot be dropped by a
        // cancellation between taking it and handing it out.
        let connected = self.armed.take();
        // The next instance is created before the accepted connection is handed out,
        // so the gap a client can meet is one instance creation wide, not a whole
        // request: a connect inside that gap waits out `ERROR_PIPE_BUSY` under its own
        // budget (250 ms for a readiness attempt, 5 s for a request) and finds the
        // instance this line created.
        self.armed = Some(pipe_instance(&self.name, false)?);
        connected.ok_or_else(|| io::Error::other("the connected instance disappeared"))
    }
}

/// One byte-mode, local-only instance of `name`.
fn pipe_instance(
    name: &Path,
    first: bool,
) -> io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
    use tokio::net::windows::named_pipe::{PipeMode, ServerOptions};

    ServerOptions::new()
        .pipe_mode(PipeMode::Byte)
        .reject_remote_clients(true)
        .first_pipe_instance(first)
        .create(name)
}

/// The state directory of this OS user: `%LOCALAPPDATA%\hand`.
///
/// Windows does not consult `HOME`: Git Bash sets it and PowerShell does not, so one
/// user would get two state directories from two shells.
pub fn state_dir() -> Option<PathBuf> {
    env_path("LOCALAPPDATA").map(|base| base.join(STATE_SUBDIR))
}

/// Create `path` when it is missing, inheriting the ACL of its parent.
///
/// Windows has no mode bits to set, so the directory is created only when it is
/// missing and then inherits the ACL of the per-user directory it sits under
/// (`%LOCALAPPDATA%`); the endpoint's own default security descriptor carries the
/// isolation there. Nothing is deleted or truncated.
///
/// # Errors
/// Fails when the directory cannot be created.
pub fn prepare_private_dir_impl(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

/// The one variable Windows reads for the daemon's files is missing.
pub const STATE_PATH_FAILURE: &str =
    "LOCALAPPDATA is not set, so `%LOCALAPPDATA%\\hand\\daemon.lock` has no location";

/// Render `rendered` for a diagnostic, dropping the verbatim prefix.
///
/// On Windows `fs::canonicalize` answers a verbatim path, `\\?\C:\...` (or
/// `\\?\UNC\server\share\...`). A stored value keeps that spelling on purpose: it is
/// what buys long-path support, and a recorded binding must name the very file it was
/// built from. A person reading a message is not a path parser, so the prefix is
/// dropped where the path is only printed.
pub fn render_readable_path(rendered: &str) -> String {
    // The prefix is matched on the rendered string rather than on components: Windows
    // `Path` treats `\\?\` as part of the root, so there is no component to remove.
    if let Some(rest) = rendered.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        rendered
            .strip_prefix(r"\\?\")
            .unwrap_or(rendered)
            .to_owned()
    }
}

/// The prefix of every endpoint named pipe.
const PIPE_PREFIX: &str = r"\\.\pipe\hand-";

/// Longest local pipe name Windows accepts, in characters.
///
/// The derived name is a fixed 46 characters - `\\.\pipe\hand-` plus two 16-digit
/// folds - so the limit cannot be reached from user input; it stays as a guard on
/// the derivation rather than as a message a user is expected to see.
pub const PIPE_NAME_MAX: usize = 256;

/// The first basis the 128-bit digest is folded from.
const DIGEST_BASIS_HIGH: u64 = 0xcbf2_9ce4_8422_2325;

/// The second basis, so the two halves of the digest are not one value twice.
const DIGEST_BASIS_LOW: u64 = 0x8422_2325_cbf2_9ce4;

/// The FNV-1a multiplier.
const DIGEST_PRIME: u64 = 0x0000_0100_0000_01b3;

/// The instruction that reaches a state directory, named per platform.
///
/// The same directory failure can surface from the endpoint name, the lock file or the
/// log, so the text lives beside the failure instead of with one of its callers: a hint
/// that only the CLI knows is missing from every other report.
pub const STATE_DIR_HINT: &str = "set `%LOCALAPPDATA%` so the lock and the log have a location";

/// Windows refuses no mode bits on a new lock file, so there is nothing to set.
pub(crate) fn set_lock_file_mode(_options: &mut OpenOptions) {}

impl Endpoint {
    /// The endpoint `dir` names: the pipe derived from the state directory.
    ///
    /// # Errors
    /// Fails when the derived name would not fit a local pipe.
    pub fn in_dir(dir: impl Into<PathBuf>) -> Result<Self, EndpointError> {
        let dir = dir.into();
        let socket = pipe_name(&dir)?;
        Ok(Self { dir, socket })
    }

    /// The closest harmless answer for a platform with no endpoint directory: the state
    /// directory the name was derived from.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// A pipe name is not a filesystem entry, so a claim leaves nothing to clear.
    pub(crate) fn clear(&self) -> Result<(), EndpointError> {
        Ok(())
    }
}

/// The endpoint name a state directory names: `\\.\pipe\hand-<32 hex>`.
///
/// The digest is folded from the directory's lower-cased rendering, because Windows
/// compares paths case-insensitively and two spellings of one directory must not name
/// two endpoints. Distinct state directories get distinct names in practice, and the
/// value is deterministic, so a shell that resolves the same directory twice reaches
/// the same daemon.
fn pipe_name(state: &Path) -> Result<PathBuf, EndpointError> {
    let text = state.to_string_lossy();
    let normalised = text.trim_end_matches(['\\', '/']).to_lowercase();
    let bytes = normalised.as_bytes();
    let name = format!(
        "{PIPE_PREFIX}{:016x}{:016x}",
        fold(bytes, DIGEST_BASIS_HIGH),
        fold(bytes, DIGEST_BASIS_LOW)
    );
    if name.len() > PIPE_NAME_MAX {
        return Err(EndpointError::NameTooLong {
            path: PathBuf::from(name),
        });
    }
    Ok(PathBuf::from(name))
}

/// One 64-bit FNV-1a fold of `bytes` from `basis`.
fn fold(bytes: &[u8], basis: u64) -> u64 {
    let mut hash = basis;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(DIGEST_PRIME);
    }
    hash
}

/// Whether a bind failure is the platform refusing the name as too long.
///
/// A name too long is refused by [`pipe_name`] before any bind runs, so a bind
/// failure is never a length refusal on Windows.
pub(crate) fn is_name_too_long(_error: &io::Error) -> bool {
    false
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}
