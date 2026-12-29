//! The Unix backend: a Unix domain socket, a `termios` raw terminal, a process group
//! per spawned daemon, and the wording Unix failures have.
//!
//! `sys/mod.rs` selects this file on Unix and `sys/windows.rs` on Windows. Everything
//! here is a Unix fact: a socket the kernel can half-close, the `termios` mode a raw
//! terminal is held in, signals delivered through `signal-hook`, a child placed in its
//! own process group, and a status word that can name the signal which ended a child.

use std::ffi::{OsStr, OsString};
use std::fs::{Metadata, OpenOptions};
use std::io;
use std::io::IsTerminal;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::Duration;

use nix::sys::termios::{self, SetArg, SpecialCharacterIndices, Termios};
use signal_hook::consts::signal::{SIGHUP, SIGINT, SIGQUIT, SIGTERM};
use signal_hook::iterator::Signals;

use crate::error::CliError;
use crate::spawn::DAEMON_ARGS;

/// Whether a program spelling is a path rather than a bare executable name.
///
/// Unix path separators bypass executable name lookup, including a trailing slash.
pub fn is_explicit_program(program: &OsStr) -> bool {
    let spelling = program.to_string_lossy();
    Path::new(program).is_absolute()
        || spelling.contains('/')
        || Path::new(program).components().any(|component| {
            matches!(
                component,
                std::path::Component::CurDir | std::path::Component::ParentDir
            )
        })
}

/// Unix keeps a bare executable filename exactly as requested.
pub fn executable_filename(program: &OsStr) -> OsString {
    program.to_os_string()
}

/// Whether metadata describes an executable regular file found through PATH.
pub fn is_path_executable(metadata: &Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;

    metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
}

/// The client's side of one IPC connection.
///
/// This is a Unix domain socket itself: its blocking reads, its half-close and its
/// duplicated descriptors are exactly what the client helpers need. Windows has a
/// pipe connection with the same surface, in `sys/windows.rs`.
pub type Connection = UnixStream;

/// Connect to the endpoint at `path`.
///
/// Unix needs no budget of its own: connecting a socket is decided by the kernel, so
/// the deadline a Windows pipe retries within is deliberately unused here.
///
/// # Errors
/// Fails when the socket cannot be connected.
pub fn connect(path: &Path, budget: Option<Duration>) -> io::Result<Connection> {
    let _ = budget;
    UnixStream::connect(path)
}

/// Whether a failed read is Windows' missing half-close rather than a real fault.
///
/// Unix half-closes the socket when stdin ends, and a read reports that as end-of-file,
/// so a Unix read error is always real and the answer is always `false`.
pub fn read_after_disconnect(_connection: &Connection) -> bool {
    false
}

/// How a failed programmer ended, in the words its platform has.
///
/// Unix can end a child with a signal, so a status that has no exit code is a
/// signal death there and says which signal. Windows reports an exit code for
/// every child it ends, so the signal branch does not exist there and nothing can
/// claim one.
pub fn status_message(program: &str, status: &ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt as _;

    match status.code() {
        Some(code) => format!("the programmer `{program}` exited with status {code}"),
        None => format!(
            "the programmer `{program}` was killed by signal {}",
            status.signal().unwrap_or_default()
        ),
    }
}

/// Give up the writing side once stdin ended: the daemon reads that as end of input.
pub fn finish_input(writer: &Connection) {
    let _ = writer.shutdown(Shutdown::Write);
}

/// The stdin terminal held in raw mode for the attachment.
///
/// The mode found at entry is kept verbatim and restored verbatim, so nothing
/// else about the terminal is reconstructed. Restoration is explicit on the
/// ordinary path so a failure can be reported as `internal`; the [`Drop`]
/// implementation is the best-effort fallback for a panic, where no error can
/// reach the caller.
pub struct RawTerminal {
    original: Termios,
    restored: bool,
}

impl RawTerminal {
    /// Take stdin's terminal, or return `None` when stdin is not a terminal.
    ///
    /// The signal handlers are installed after the mode is read and before it is
    /// changed, so a signal that arrives in between still finds a thread that
    /// restores the terminal it found.
    ///
    /// # Errors
    /// Fails as `internal` when the terminal mode cannot be read or set.
    pub fn begin() -> Result<Option<Self>, CliError> {
        if !std::io::stdin().is_terminal() {
            return Ok(None);
        }
        let original = termios::tcgetattr(std::io::stdin()).map_err(|error| {
            CliError::internal(format!("cannot read the terminal mode: {error}"))
        })?;
        spawn_signal_restore(original.clone());
        Self::enter(original).map(Some)
    }

    /// Hold the terminal in raw mode, keeping `original` for restoration.
    fn enter(original: Termios) -> Result<Self, CliError> {
        let mut raw = original.clone();
        termios::cfmakeraw(&mut raw);
        // One byte per read and no inter-byte timer: an attachment forwards what
        // is typed instead of waiting for a line.
        raw.control_chars[SpecialCharacterIndices::VMIN as usize] = 1;
        raw.control_chars[SpecialCharacterIndices::VTIME as usize] = 0;
        termios::tcsetattr(std::io::stdin(), SetArg::TCSANOW, &raw).map_err(|error| {
            CliError::internal(format!("cannot put the terminal into raw mode: {error}"))
        })?;
        Ok(Self {
            original,
            restored: false,
        })
    }

    /// Restore the mode found at entry.
    ///
    /// # Errors
    /// Fails as `internal` when the terminal mode cannot be set back.
    pub fn restore(&mut self) -> Result<(), CliError> {
        if self.restored {
            return Ok(());
        }
        self.set_original().map_err(|error| {
            CliError::internal(format!("cannot restore the terminal: {error}"))
                .with_hint("run `stty sane` on the terminal")
        })
    }

    fn set_original(&mut self) -> nix::Result<()> {
        termios::tcsetattr(std::io::stdin(), SetArg::TCSANOW, &self.original)?;
        self.restored = true;
        Ok(())
    }
}

impl Drop for RawTerminal {
    /// Restore best-effort while unwinding; the ordinary path restores first and
    /// reports a failure there instead.
    fn drop(&mut self) {
        if !self.restored {
            let _ = self.set_original();
        }
    }
}

/// Restore the terminal and exit when the attachment is signalled.
///
/// `signal-hook` installs the handlers and delivers signal numbers over a
/// self-pipe, so no signal-handler work happens in this crate. The process exits
/// with `128 + the signal number`: re-raising would only re-enter the handler,
/// so death by signal is deliberately not claimed. A thread that cannot start
/// leaves the default signal behaviour in place, which is why the failure is not
/// reported. [`RawTerminal::begin`] calls this before the mode changes, so the
/// whole interval in which the terminal is raw is covered.
fn spawn_signal_restore(original: Termios) {
    let Ok(mut signals) = Signals::new([SIGINT, SIGTERM, SIGHUP, SIGQUIT]) else {
        return;
    };
    let _ = thread::Builder::new()
        .name("hand-attach-signal".to_owned())
        .spawn(move || {
            if let Some(signal) = signals.forever().next() {
                let _ = termios::tcsetattr(std::io::stdin(), SetArg::TCSANOW, &original);
                std::process::exit(128 + signal);
            }
        });
}

/// How a child the CLI started ended, in the words its platform has.
pub type ChildStatus = std::process::ExitStatus;

/// The process handle of a child the CLI started and still owns.
pub type Child = std::process::Child;

/// Spawn the daemon on Unix, detached from this terminal.
///
/// Its stdin and stdout go to the null device, its stderr is appended to `log` (which
/// the caller has already given a private directory), and it gets a process group of
/// its own so a signal aimed at this CLI's group does not reach the daemon.
///
/// # Errors
/// Fails when the log cannot be opened or the child cannot be spawned.
pub fn spawn_child(exe: &Path, log: &Path) -> io::Result<Child> {
    let stderr = OpenOptions::new().create(true).append(true).open(log)?;
    Command::new(exe)
        .args(DAEMON_ARGS)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(stderr))
        .process_group(0)
        .spawn()
}

/// A status for the startup wait's tests, which never start a child.
#[cfg(test)]
pub fn exited_status(code: i32) -> ChildStatus {
    use std::os::unix::process::ExitStatusExt as _;

    // The raw form a child that exited with `code` reports (see wait(2)).
    ChildStatus::from_raw(code << 8)
}
