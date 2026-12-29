//! Where a daemon's lifecycle lines go.
//!
//! One line per event, prefixed with an RFC 3339 UTC timestamp and a level:
//! `2026-11-09T08:12:31Z INFO daemon.started pid=1234 endpoint=<state dir>/daemon.sock`.
//! A foreground daemon writes to stderr; a detached daemon writes the same
//! lines to stderr, which the spawning CLI redirects into the log file, so the
//! daemon itself keeps no state besides its endpoint.
//!
//! The state directory is `$HOME/.local/state/hand` on Unix and
//! `%LOCALAPPDATA%\hand` on Windows, private to this user: through the `0700`
//! mode on Unix, and through the per-user directory it is created under on
//! Windows.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::sys::{prepare_private_dir_impl, STATE_PATH_FAILURE};
use crate::time::now_rfc3339;

/// File name of the daemon log.
const LOG_FILE_NAME: &str = "daemon.log";

/// File name of the lock that decides who owns the daemon.
const LOCK_FILE_NAME: &str = "daemon.lock";

/// A cloneable sink for lifecycle lines.
#[derive(Clone)]
pub struct Diagnostics {
    out: Arc<Mutex<Box<dyn Write + Send>>>,
}

impl Diagnostics {
    /// Lines to this process's stderr.
    #[must_use]
    pub fn stderr() -> Self {
        Self::from_writer(Box::new(io::stderr()))
    }

    /// Lines appended to `path`, creating the parent directory `0700` when needed.
    ///
    /// # Errors
    /// Fails when the parent cannot be prepared or the file cannot be opened for
    /// appending.
    pub fn file(path: &Path) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            prepare_private_dir(parent)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Self::from_writer(Box::new(file)))
    }

    fn from_writer(writer: Box<dyn Write + Send>) -> Self {
        Self {
            out: Arc::new(Mutex::new(writer)),
        }
    }

    /// Write one line: `<timestamp> <LEVEL> <message>`.
    pub fn line(&self, level: &str, message: &str) {
        let mut guard = self
            .out
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _ = writeln!(guard, "{} {level} {message}", now_rfc3339());
        let _ = guard.flush();
    }
}

impl std::fmt::Debug for Diagnostics {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Diagnostics")
    }
}

/// The state directory of this OS user: `$HOME/.local/state/hand` on Unix and
/// `%LOCALAPPDATA%\hand` on Windows.
///
/// # Errors
/// Fails when the one variable of this platform is unset: `HOME` on Unix,
/// `LOCALAPPDATA` on Windows.
pub fn state_dir() -> Result<PathBuf, LogPathError> {
    crate::sys::state_dir().ok_or(LogPathError)
}

/// `<state dir>/daemon.log`.
///
/// # Errors
/// Fails when the one variable of this platform is unset: `HOME` on Unix,
/// `LOCALAPPDATA` on Windows.
pub fn log_path() -> Result<PathBuf, LogPathError> {
    Ok(state_dir()?.join(LOG_FILE_NAME))
}

/// Create `path` as a directory only this user can enter.
///
/// Isolation comes from the platform: on Unix the directory is created `0700`
/// and an existing one is tightened to it, so the log and the lock are
/// unreachable by other users. Windows has no mode bits to set, so the directory
/// is created only when it is missing and then inherits the ACL of the per-user
/// directory it sits under (`%LOCALAPPDATA%`); the endpoint's own default
/// security descriptor carries the isolation there. Nothing is deleted or
/// truncated on either platform.
///
/// # Errors
/// Fails when the directory cannot be created, and on Unix when it cannot be
/// inspected or tightened.
pub fn prepare_private_dir(path: &Path) -> io::Result<()> {
    prepare_private_dir_impl(path)
}

/// `<state dir>/daemon.lock`: the file whose exclusive lock decides ownership.
///
/// It sits beside the log, in the same state directory that holds the endpoint.
///
/// # Errors
/// Fails when the one variable of this platform is unset: `HOME` on Unix,
/// `LOCALAPPDATA` on Windows.
pub fn lock_path() -> Result<PathBuf, LogPathError> {
    Ok(state_dir()?.join(LOCK_FILE_NAME))
}

/// No variable of this platform names a location for the daemon's files.
///
/// The message names the one variable the failing platform reads: `HOME` on Unix
/// and `LOCALAPPDATA` on Windows.
#[derive(Debug)]
pub struct LogPathError;

impl std::fmt::Display for LogPathError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(STATE_PATH_FAILURE)
    }
}

impl std::error::Error for LogPathError {}

#[cfg(test)]
mod tests {
    use super::{prepare_private_dir, state_dir, Diagnostics, LogPathError};
    use crate::test_support::{case, env_restore, env_snapshot, lock_env};
    use std::ffi::OsString;
    use std::fs;
    #[cfg(unix)]
    use std::path::Path;
    use std::path::PathBuf;

    /// Every variable either platform could ever have carried a state location in.
    const STATE_VARIABLES: &[&str] = &["XDG_STATE_HOME", "HOME", "LOCALAPPDATA"];

    /// Restores the captured variables when it drops, so a failing case cannot
    /// leave the process environment changed for the cases that follow it.
    struct Restores(Vec<(String, Option<OsString>)>);

    impl Drop for Restores {
        fn drop(&mut self) {
            env_restore(std::mem::take(&mut self.0));
        }
    }

    /// Capture every state variable for the guard.
    fn guard() -> Restores {
        Restores(env_snapshot(STATE_VARIABLES))
    }

    /// Clear every state variable, then resolve.
    fn resolve_without_environment() -> Result<PathBuf, LogPathError> {
        for key in STATE_VARIABLES {
            std::env::remove_var(key);
        }
        state_dir()
    }

    /// `XDG_STATE_HOME` is not read: set to another directory it leaves the answer
    /// at the platform's own location, and alone it is no location at all.
    #[cfg(unix)]
    #[test]
    fn state_dir_ignores_xdg_state_home() {
        let _locked = lock_env();
        let _guard = guard();

        case("`XDG_STATE_HOME` does not move the state directory", || {
            std::env::set_var("XDG_STATE_HOME", "/tmp/xdg-state");
            std::env::set_var("HOME", "/tmp/home");
            assert_eq!(
                state_dir().expect("a state directory"),
                Path::new("/tmp/home")
                    .join(".local")
                    .join("state")
                    .join("hand"),
                "`XDG_STATE_HOME` must be ignored in favour of HOME"
            );
        });

        case("`XDG_STATE_HOME` alone is no location at all", || {
            std::env::remove_var("HOME");
            std::env::set_var("XDG_STATE_HOME", "/tmp/xdg-state");
            assert!(
                state_dir().is_err(),
                "`XDG_STATE_HOME` must not stand in for a missing HOME"
            );
        });
    }

    /// No variable of this platform means an error naming it and the lock file it
    /// would have used.
    #[test]
    fn a_missing_variable_is_reported_by_name() {
        let _locked = lock_env();
        let _guard = guard();

        #[cfg(unix)]
        case("no HOME on Unix", || {
            assert!(resolve_without_environment().is_err());
            let message = LogPathError.to_string();
            assert!(message.contains("HOME"), "{message}");
            assert!(!message.contains("XDG_STATE_HOME"), "{message}");
            assert!(message.contains("daemon.lock"), "{message}");
        });

        #[cfg(windows)]
        case("no LOCALAPPDATA on Windows", || {
            assert!(resolve_without_environment().is_err());
            let message = LogPathError.to_string();
            assert!(message.contains("LOCALAPPDATA"), "{message}");
            assert!(!message.contains("HOME"), "{message}");
            assert!(message.contains("daemon.lock"), "{message}");
        });
    }

    /// A state directory is private: a Unix one is `0700` and an existing one is
    /// tightened, while a Windows one is created once and reused afterwards.
    #[test]
    fn prepare_private_dir_creates_a_private_directory() {
        let root = std::env::temp_dir().join(format!("hand-log-{}-private", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let leaf = root.join("hand");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            prepare_private_dir(&leaf).expect("a private directory");
            let mode = fs::metadata(&leaf)
                .expect("the directory")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o700, "directory mode is {mode:o}");

            fs::set_permissions(&leaf, fs::Permissions::from_mode(0o755)).expect("a loose mode");
            prepare_private_dir(&leaf).expect("a tightened directory");
            let mode = fs::metadata(&leaf)
                .expect("the directory")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o700, "directory mode is {mode:o}");
        }

        #[cfg(windows)]
        {
            prepare_private_dir(&leaf).expect("a private directory");
            assert!(leaf.is_dir(), "the directory must exist");
            // A file already inside it is what proves the second call reused it.
            let marker = leaf.join("daemon.log");
            fs::write(&marker, b"kept").expect("a marker file");
            prepare_private_dir(&leaf).expect("the existing directory is reused");
            assert_eq!(
                fs::read(&marker).expect("the marker file"),
                b"kept",
                "preparing an existing directory must not recreate or empty it"
            );
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn file_sink_appends_one_prefixed_line_per_event() {
        let root = std::env::temp_dir().join(format!("hand-log-{}-sink", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let path = root.join("nested").join("daemon.log");
        let diagnostics = Diagnostics::file(&path).expect("a log file");
        diagnostics.line("INFO", "daemon.started pid=1");
        diagnostics.line("INFO", "daemon.stopped pid=1");
        let contents = fs::read_to_string(&path).expect("the log file");
        let lines: Vec<&str> = contents.lines().collect();
        assert_eq!(lines.len(), 2, "{contents}");
        for line in &lines {
            assert!(line.ends_with('Z') || line.contains("Z INFO "), "{line}");
            assert!(line.contains(" INFO "), "{line}");
        }
        assert!(
            lines[0].ends_with("INFO daemon.started pid=1"),
            "{}",
            lines[0]
        );
        assert!(
            lines[1].ends_with("INFO daemon.stopped pid=1"),
            "{}",
            lines[1]
        );
        let _ = fs::remove_dir_all(&root);
    }
}
