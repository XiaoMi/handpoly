//! The Windows backend: a named pipe bridged onto a blocking CLI, a console held raw,
//! a detached `CreateProcessW` child, and the wording Windows failures have.
//!
//! `sys/mod.rs` selects this file on Windows and `sys/unix.rs` on Unix. Everything here
//! is a Windows fact: a pipe client that is a tokio resource while the CLI is blocking,
//! a console with no half-close, a child created without a console, and an exit code
//! that always names how a programmer ended.

use std::ffi::{OsStr, OsString};
use std::fs::Metadata;
use std::io;
use std::io::Read;
use std::io::Write;
use std::net::Shutdown;
use std::path::Path;
use std::process::ExitStatus;
use std::time::{Duration, Instant};

use tokio::runtime::Runtime;

use crate::console;
use crate::console_mode;
use crate::error::CliError;
use crate::spawn::{detached, DAEMON_ARGS};

/// Whether a program spelling is a path rather than a bare executable name.
///
/// Native separators, roots and drive/device prefixes bypass executable name lookup.
pub fn is_explicit_program(program: &OsStr) -> bool {
    let spelling = program.to_string_lossy();
    Path::new(program).is_absolute()
        || spelling
            .chars()
            .any(|character| matches!(character, '/' | '\\'))
        || Path::new(program).components().any(|component| {
            matches!(
                component,
                std::path::Component::Prefix(_)
                    | std::path::Component::CurDir
                    | std::path::Component::ParentDir
            )
        })
}

/// Add `.exe` only to a Windows bare filename that has no extension.
pub fn executable_filename(program: &OsStr) -> OsString {
    if Path::new(program).extension().is_none() {
        let mut filename = program.to_os_string();
        filename.push(".exe");
        filename
    } else {
        program.to_os_string()
    }
}

/// Whether metadata describes a regular executable file found through PATH.
pub fn is_path_executable(metadata: &Metadata) -> bool {
    metadata.is_file()
}

/// A blocking named-pipe connection.
///
/// The CLI is blocking, while a pipe client is a tokio resource and a pipe has no
/// half-close, so this type bridges the two: `read` and `write` block on one
/// process-wide runtime, the configured timeouts become real timeouts instead of
/// hangs, a duplicated handle shares the one pipe for writing, and a shutdown
/// disconnects it - after which this side reports end-of-file rather than a
/// transport failure.
#[derive(Clone)]
pub struct Connection {
    shared: std::sync::Arc<Shared>,
    /// Only the connection the pipe was opened for reads it; a duplicate writes.
    reads: bool,
}

type ReadHalf = tokio::io::ReadHalf<tokio::net::windows::named_pipe::NamedPipeClient>;

type WriteHalf = tokio::io::WriteHalf<tokio::net::windows::named_pipe::NamedPipeClient>;

struct Shared {
    runtime: &'static Runtime,
    /// The read side, split off so a read is a pending operation.
    ///
    /// Windows reports a peer's close only to a *completed* read, so awaiting a
    /// readiness event instead - as this used to - never learned that the daemon was
    /// gone. The halves take separate locks, so a read that is waiting cannot hold a
    /// write out; the mutexes are tokio's because both halves are used from `&self`.
    reading: tokio::sync::Mutex<ReadHalf>,
    /// The write side: one writer at a time, so two short requests cannot interleave.
    writing: tokio::sync::Mutex<WriteHalf>,
    read_timeout: std::sync::Mutex<Option<Duration>>,
    write_timeout: std::sync::Mutex<Option<Duration>>,
    /// Set by this side's own shutdown, which stands in for the missing half-close.
    closed: std::sync::atomic::AtomicBool,
    /// Wakes a read that is waiting on a peer with nothing to say when this side
    /// shuts the connection down, because the pipe cannot deliver that as EOF.
    discarded: tokio::sync::Notify,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Connection")
    }
}

impl Connection {
    /// Open the pipe `path` names, waiting out a busy endpoint for `budget`.
    fn open(path: &Path, budget: Option<Duration>) -> std::io::Result<Self> {
        use tokio::net::windows::named_pipe::ClientOptions;

        let runtime = runtime()?;
        let started = Instant::now();
        loop {
            let pipe = {
                // Creating the client registers it with this runtime's driver, so
                // the call has to happen inside it.
                let _entered = runtime.enter();
                ClientOptions::new().open(path)
            };
            match pipe {
                Ok(pipe) => {
                    let (reading, writing) = tokio::io::split(pipe);
                    return Ok(Self {
                        shared: std::sync::Arc::new(Shared {
                            runtime,
                            reading: tokio::sync::Mutex::new(reading),
                            writing: tokio::sync::Mutex::new(writing),
                            read_timeout: std::sync::Mutex::new(None),
                            write_timeout: std::sync::Mutex::new(None),
                            closed: std::sync::atomic::AtomicBool::new(false),
                            discarded: tokio::sync::Notify::new(),
                        }),
                        reads: true,
                    });
                }
                Err(error) if is_busy(&error) => match budget {
                    Some(budget) if started.elapsed() < budget => {
                        std::thread::sleep(BUSY_RETRY);
                    }
                    Some(budget) => {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::WouldBlock,
                            format!(
                                "every instance of {} is in use after {} ms",
                                path.display(),
                                budget.as_millis()
                            ),
                        ));
                    }
                    None => return Err(error),
                },
                Err(error) => return Err(error),
            }
        }
    }

    /// The budget this connection gives one read, when it has one.
    fn read_budget(&self) -> Option<Duration> {
        *self
            .shared
            .read_timeout
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The budget this connection gives one write, when it has one.
    fn write_budget(&self) -> Option<Duration> {
        *self
            .shared
            .write_timeout
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Give each read `timeout`, or none when it is `None`.
    ///
    /// # Errors
    /// Never fails; the signature matches the socket the callers abstract over.
    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> std::io::Result<()> {
        *self
            .shared
            .read_timeout
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = timeout;
        Ok(())
    }

    /// Give each write `timeout`, or none when it is `None`.
    ///
    /// # Errors
    /// Never fails; the signature matches the socket the callers abstract over.
    pub fn set_write_timeout(&self, timeout: Option<Duration>) -> std::io::Result<()> {
        *self
            .shared
            .write_timeout
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = timeout;
        Ok(())
    }

    /// Another handle on the same connection, for a writer thread.
    ///
    /// The duplicate shares the pipe and its timeouts, exactly as duplicating a
    /// socket does, and deliberately refuses to read: one pipe has one reader, and
    /// a second would steal notifications.
    ///
    /// # Errors
    /// Never fails; the signature matches the socket the callers abstract over.
    pub fn try_clone(&self) -> std::io::Result<Self> {
        Ok(Self {
            shared: std::sync::Arc::clone(&self.shared),
            reads: false,
        })
    }

    /// End this side's use of the pipe.
    ///
    /// A pipe has no half-close, so the writing interest cannot be given up
    /// separately: shutting the connection down marks it closed, wakes a read that
    /// is waiting for a peer with nothing to say, and leaves that read reporting
    /// end-of-file. The pipe itself closes when the last handle to it is dropped,
    /// which is what ends the conversation on the daemon side.
    ///
    /// # Errors
    /// Never fails; the signature matches the socket the callers abstract over.
    pub fn shutdown(&self, how: Shutdown) -> std::io::Result<()> {
        if how == Shutdown::Read {
            return Ok(());
        }
        self.shared
            .closed
            .store(true, std::sync::atomic::Ordering::SeqCst);
        // A permit rather than a broadcast: a read that is not waiting yet still
        // finds this shutdown, so end of stdin cannot be lost to the race between
        // arming the wait and checking the flag.
        self.shared.discarded.notify_one();
        Ok(())
    }
}

impl Read for Connection {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if !self.reads {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "a duplicated pipe handle may only be written",
            ));
        }
        if self.shared.closed.load(std::sync::atomic::Ordering::SeqCst) {
            return Ok(0);
        }
        let budget = self.read_budget();
        let shared = &self.shared;
        let reading = async {
            // A pending read, not a readiness wait: only a completed read reports a
            // peer's close on a pipe. Cancelling it is safe because mio reads into its
            // own buffer and hands the completion to the next read.
            let mut reader = shared.reading.lock().await;
            tokio::select! {
                // This side's own shutdown stands in for the half-close a pipe does
                // not have: the read ends as end-of-file instead of hanging on a peer
                // that has nothing more to send.
                () = shared.discarded.notified() => Ok(0),
                read = tokio::io::AsyncReadExt::read(&mut *reader, buf) => match read {
                    Ok(read) => Ok(read),
                    Err(error) if pipe_is_closed(&error) => Ok(0),
                    Err(error) => Err(error),
                },
            }
        };
        match budget {
            // The timer is armed inside the runtime, so `timeout` finds the driver
            // that will wake it.
            Some(budget) => self.shared.runtime.block_on(async move {
                match tokio::time::timeout(budget, reading).await {
                    Ok(read) => read,
                    Err(_elapsed) => Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        format!("the read timed out after {} ms", budget.as_millis()),
                    )),
                }
            }),
            None => self.shared.runtime.block_on(reading),
        }
    }
}

impl Write for Connection {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.shared.closed.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "the connection was shut down",
            ));
        }
        let budget = self.write_budget();
        let shared = &self.shared;
        let writing = async {
            let mut writer = shared.writing.lock().await;
            tokio::io::AsyncWriteExt::write(&mut *writer, buf).await
        };
        match budget {
            // The timer is armed inside the runtime, so `timeout` finds the driver
            // that will wake it.
            Some(budget) => shared.runtime.block_on(async move {
                match tokio::time::timeout(budget, writing).await {
                    Ok(written) => written,
                    Err(_elapsed) => Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        format!("the write timed out after {} ms", budget.as_millis()),
                    )),
                }
            }),
            None => shared.runtime.block_on(writing),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        // A pipe write is handed to the platform: there is nothing buffered here.
        Ok(())
    }
}

/// How long a connect waits before trying a busy pipe again.
const BUSY_RETRY: Duration = Duration::from_millis(10);

/// `ERROR_PIPE_BUSY`: the name exists but every instance is serving.
const ERROR_PIPE_BUSY: i32 = 231;

/// `ERROR_BROKEN_PIPE`, `ERROR_NO_DATA` and `ERROR_PIPE_NOT_CONNECTED`: the other end
/// is gone.
const CLOSED_PIPE_ERRORS: [i32; 3] = [109, 232, 233];

/// Whether `error` is the platform saying that every pipe instance is in use.
fn is_busy(error: &std::io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_PIPE_BUSY)
}

/// Whether `error` is the platform saying the other end closed the pipe.
fn pipe_is_closed(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::NotConnected
    ) || error
        .raw_os_error()
        .is_some_and(|code| CLOSED_PIPE_ERRORS.contains(&code))
}

/// The process-wide runtime every pipe connection blocks on.
///
/// Two workers keep a waiting read and a waiting write from starving each other,
/// and one runtime for the whole process keeps a command from paying for a new
/// reactor whenever it needs a connection.
fn runtime() -> std::io::Result<&'static Runtime> {
    static RUNTIME: std::sync::OnceLock<Runtime> = std::sync::OnceLock::new();
    if let Some(runtime) = RUNTIME.get() {
        return Ok(runtime);
    }
    let built = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("hand-ipc")
        .enable_all()
        .build()?;
    Ok(RUNTIME.get_or_init(|| built))
}

/// Connect to the endpoint at `path`, waiting out a busy pipe for `budget`.
///
/// A connect can meet a name whose instances are all serving and must retry, because a
/// busy pipe is not a missing daemon.
///
/// # Errors
/// Fails when the pipe cannot be opened within `budget`, or for any other reason.
pub fn connect(path: &Path, budget: Option<Duration>) -> io::Result<Connection> {
    Connection::open(path, budget)
}

/// Whether a failed read is this side's own disconnect rather than a peer fault.
///
/// Windows has no half-close: ending stdin disconnects the pipe, and the platform may
/// then report the read that was waiting as a failure (a broken pipe rather than
/// end-of-file). That failure is the attachment's ordinary end, so the flag this side
/// set when stdin ended is the whole answer here.
pub fn read_after_disconnect(connection: &Connection) -> bool {
    connection
        .shared
        .closed
        .load(std::sync::atomic::Ordering::SeqCst)
}

/// How a failed programmer ended, in the words this platform has.
///
/// Every child Windows ends reports an exit code, so there is no signal branch here and
/// nothing can claim one; a status with no code is reported as exactly that.
pub fn status_message(program: &str, status: &ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("the programmer `{program}` exited with status {code}"),
        None => format!("the programmer `{program}` ended without an exit code"),
    }
}

/// A pipe has no half-close, so there is nothing to end here.
///
/// Disconnecting instead would cut short the delivery the daemon already holds after
/// `channel.inputEnd`; the client's own shutdown is deliberately kept for the end of
/// the whole conversation.
pub fn finish_input(_writer: &Connection) {}

/// The stdin console held raw for the attachment.
///
/// The mode found at entry is kept verbatim and restored verbatim, so nothing else
/// about the console is reconstructed. Restoration is explicit on the ordinary path
/// so a failure can be reported as `internal`; the [`Drop`] implementation is the
/// best-effort fallback for a panic, where no error can reach the caller - the same
/// division of labour as the Unix terminal's.
pub struct RawTerminal {
    original: u32,
    restored: bool,
}

impl RawTerminal {
    /// Take stdin's console, or return `None` when stdin is not a console.
    ///
    /// A failed `GetConsoleMode` is that answer: a pipe, a file or an inherited handle
    /// is not a console, so no mode is read, changed or restored. The mode is stored
    /// and the control-event handler installed after it is read and before it is
    /// changed, so an event that arrives in between still finds what the attachment
    /// found.
    ///
    /// # Errors
    /// Fails as `internal` when the control-event handler cannot be registered, before
    /// the mode changes, and when the console refuses the mode, with or without the
    /// virtual-terminal-input request some consoles and redirections reject.
    pub fn begin() -> Result<Option<Self>, CliError> {
        let Some(original) = console::mode() else {
            return Ok(None);
        };
        console::save_mode(original);
        // The handler is half of the console contract: it is what gives the mode back
        // when the platform, rather than the attachment, ends the process. A host that
        // refuses the registration therefore leaves the console untouched and the
        // attachment fails, instead of running handlerless and silently breaking the
        // promise that a platform-raised exit restores the mode. The Unix signal thread
        // keeps its own choice - there the process still dies by the signal.
        console::install_handler().map_err(|error| {
            CliError::internal(format!(
                "cannot install the console control-event handler: {error}"
            ))
        })?;
        if console::set_mode(console_mode::raw_mode(original)).is_err() {
            // Keys then arrive as scancode pairs instead of escape sequences, which is
            // a capability lost rather than an attachment refused.
            console::set_mode(console_mode::raw_mode_without_virtual_terminal_input(
                original,
            ))
            .map_err(|error| {
                CliError::internal(format!("cannot put the console into raw mode: {error}"))
            })?;
        }
        Ok(Some(Self {
            original,
            restored: false,
        }))
    }

    /// Restore the mode found at entry and stop the handler that restores it.
    ///
    /// # Errors
    /// Fails as `internal` when the console refuses the mode back or the handler
    /// cannot be removed.
    pub fn restore(&mut self) -> Result<(), CliError> {
        if self.restored {
            return Ok(());
        }
        self.set_original()
            .map_err(|error| CliError::internal(format!("cannot restore the console: {error}")))?;
        self.restored = true;
        Ok(())
    }

    /// Write the stored mode back and remove the handler.
    ///
    /// The mode goes back before the handler goes away, so an event that arrives in
    /// between writes the mode the console already has.
    fn set_original(&mut self) -> std::io::Result<()> {
        console::set_mode(self.original)?;
        console::remove_handler()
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

/// How a child the CLI started ended, in the words its platform has.
pub type ChildStatus = detached::ExitCode;

/// The process handle of a child the CLI started and still owns.
pub type Child = detached::Child;

/// Spawn the daemon on Windows through `spawn::detached`'s handle-list transaction,
/// which lets the child inherit only the null device and the log, and gives it no
/// console at all.
///
/// # Errors
/// Fails when the log cannot be opened or the process cannot be created.
pub fn spawn_child(exe: &Path, log: &Path) -> io::Result<Child> {
    detached::spawn(exe, &DAEMON_ARGS, log)
}

/// A status for the startup wait's tests, which never start a child.
#[cfg(test)]
pub fn exited_status(code: u32) -> ChildStatus {
    detached::ExitCode::for_test(code)
}
