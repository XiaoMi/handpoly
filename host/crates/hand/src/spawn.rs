//! Starting a daemon and waiting for it to answer.
//!
//! The child is the same binary running the foreground serve loop, detached the
//! way its platform does it. On Unix that is `process_group(0)`, so a closing
//! terminal's `SIGHUP` does not reach it. On Windows it is an own `CreateProcessW`
//! transaction (`detached`): std's `Command` spawns with `bInheritHandles =
//! TRUE` and no way on stable to narrow that to a set, so a detached daemon would
//! inherit the caller's captured stdout and keep it open for its whole life -
//! `$(hand daemon start)`, `Command::output()` and any test harness reading the
//! CLI's output would wait for the daemon to die. The transaction inherits exactly
//! two handles, `NUL` for stdin and stdout and the log for stderr, through a
//! `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`.
//!
//! Both platforms keep the same contract: stdin and stdout go nowhere, stderr is
//! appended to the daemon log, and the child has no console or terminal of its
//! own. The readiness wait is bounded, names both the endpoint and the log when it
//! expires, and never leaves the child it started behind: on any failure it is
//! killed and reaped. Ownership is decided by the daemon's lock, not by comparing
//! pids, so a start that loses a race against another start is simply answered by
//! the daemon that won.

use std::fs::File;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use hand_contracts::DaemonStatus;
use hand_daemon::Endpoint;

use crate::client::{self, Probe};
use crate::sys::{spawn_child, Child, ChildStatus};

/// The argv that turns this binary into a foreground daemon.
///
/// `sys/unix.rs` and `sys/windows.rs` each spawn the detached process themselves, so
/// the one argv both use lives here rather than in either backend.
pub(crate) const DAEMON_ARGS: [&str; 3] = ["daemon", "start", "--foreground"];

/// Total budget for a spawned daemon to answer.
pub const READY_BUDGET: Duration = Duration::from_secs(15);

/// Interval between readiness attempts.
const READY_POLL: Duration = Duration::from_millis(10);

/// Timeout for one readiness attempt, so the budget—not a hung peer—bounds the wait.
const READY_ATTEMPT_TIMEOUT: Duration = Duration::from_millis(250);

/// Window in which a daemon that won the lock may still start answering after
/// this CLI's own child exited.
const CHILD_EXIT_SETTLE: Duration = Duration::from_secs(2);

/// A spawned daemon the CLI still owns.
#[derive(Debug)]
pub struct Spawned {
    child: Child,
}

impl Spawned {
    /// Spawn the daemon detached, with its stderr appended to `log`.
    ///
    /// # Errors
    /// Fails when the log cannot be opened or the child cannot be spawned.
    pub fn spawn(exe: &Path, log: &Path) -> io::Result<Self> {
        if let Some(parent) = log.parent() {
            hand_daemon::prepare_private_dir(parent)?;
        }
        Ok(Self {
            child: spawn_child(exe, log)?,
        })
    }

    /// `Some` once the child has exited; reaps it.
    fn exit_status(&mut self) -> Option<ChildStatus> {
        self.child.try_wait().ok().flatten()
    }

    /// Terminate and reap, ignoring a child that is already gone.
    pub fn terminate(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The Windows detached-spawn transaction and the child handle it hands back.
///
/// This is one of the workspace's four audited `unsafe` allowances, beside `console`,
/// `tests/windows_console.rs` and the dev-only `hand-test-support` crate.
/// `CreateProcessW` cannot be called safely, and no stable safe API narrows inheritance
/// to exactly these handles. The support allowance observes capture-pipe readiness only;
/// it is not a product dependency and does not change daemon detachment or this
/// transaction. Everything outside the four audited sites keeps `unsafe_code` denied.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) mod detached {
    use std::ffi::{OsStr, OsString};
    use std::fs::OpenOptions;
    use std::io;
    use std::mem::{size_of, size_of_val};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::path::Path;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{
        SetHandleInformation, ERROR_ACCESS_DENIED, HANDLE, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0,
        WAIT_TIMEOUT,
    };
    use windows_sys::Win32::System::Threading::{
        CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
        InitializeProcThreadAttributeList, TerminateProcess, UpdateProcThreadAttribute,
        WaitForSingleObject, CREATE_BREAKAWAY_FROM_JOB, CREATE_UNICODE_ENVIRONMENT,
        DETACHED_PROCESS, EXTENDED_STARTUPINFO_PRESENT, INFINITE, PROCESS_INFORMATION,
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    };

    /// Create `exe args...` with stdin and stdout on `NUL`, stderr on `log`, no
    /// console, and outside the caller's job when the job allows it.
    ///
    /// # Errors
    /// Fails when a handle, the attribute list or the process cannot be created.
    pub(crate) fn spawn(exe: &Path, args: &[&str], log: &Path) -> io::Result<Child> {
        // The two handles the child may inherit: NUL for stdin and stdout, the log
        // for stderr. `hand_daemon::prepare_private_dir` has already made the log's
        // directory, so this is an ordinary append.
        let nul = OpenOptions::new().read(true).write(true).open("NUL")?;
        let log = OpenOptions::new().create(true).append(true).open(log)?;
        let handles: [HANDLE; 2] = [nul.as_raw_handle(), log.as_raw_handle()];

        // std opens files non-inheritable, so the two handles have to be marked
        // before the attribute list can name them.
        for handle in handles {
            // SAFETY: `handle` is one of the two handles opened above, both valid and
            // alive until after `CreateProcessW` returns; the call only sets a flag.
            if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) }
                == 0
            {
                return Err(io::Error::last_os_error());
            }
        }

        let mut attributes = AttributeList::new(1)?;
        // SAFETY: the attribute is the handle list: `handles` is an array of two
        // valid handles and `size_of_val` is its size in bytes, and both the list and
        // the array outlive the `CreateProcessW` call below.
        let listed = unsafe {
            UpdateProcThreadAttribute(
                attributes.pointer(),
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handles.as_ptr().cast::<core::ffi::c_void>(),
                size_of_val(&handles),
                null_mut(),
                null(),
            )
        };
        if listed == 0 {
            return Err(io::Error::last_os_error());
        }

        let mut line = command_line(exe, args);
        let mut environment = environment_block(std::env::vars_os());

        // `cb` is the size of the extended structure, and the handle fields are the
        // same two handles the list names.
        // SAFETY: `STARTUPINFOEXW` is plain old data with no invalid bit pattern, so
        // zeroing it and then filling it in is sound.
        let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = handles[0];
        startup.StartupInfo.hStdOutput = handles[0];
        startup.StartupInfo.hStdError = handles[1];
        startup.lpAttributeList = attributes.pointer();

        // SAFETY: `PROCESS_INFORMATION` is plain old data; a zeroed value is a valid
        // out-parameter for the call below.
        let mut information: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        // `DETACHED_PROCESS` is what keeps the caller's console from reaching the
        // daemon; `CREATE_NEW_PROCESS_GROUP` is deliberately not set, because it
        // would turn Ctrl+C off for everything the daemon later starts.
        let flags = EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | DETACHED_PROCESS;
        let breakaway = flags | CREATE_BREAKAWAY_FROM_JOB;
        let created = create(
            &mut line,
            &mut environment,
            &startup,
            &mut information,
            breakaway,
        );
        if created == 0 {
            let error = io::Error::last_os_error();
            // A job that does not permit leaving is the one reason to try again
            // without the breakaway flag: the daemon then lives inside the job, which
            // is how a service or a CI launcher keeps it.
            if error.raw_os_error() != Some(ERROR_ACCESS_DENIED as i32) {
                return Err(error);
            }
            if create(
                &mut line,
                &mut environment,
                &startup,
                &mut information,
                flags,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }

        // SAFETY: `hThread` is a handle this call created and owns, and the daemon
        // never needs it, so taking it into `OwnedHandle` and dropping it closes it
        // exactly once.
        drop(unsafe { OwnedHandle::from_raw_handle(information.hThread) });
        // SAFETY: `hProcess` is a handle this call created and owns; it stays the
        // child's handle for as long as `Child` holds it, which is what lets
        // `terminate` act on this child and no other.
        let process = unsafe { OwnedHandle::from_raw_handle(information.hProcess) };
        Ok(Child {
            process: Some(process),
            status: None,
        })
    }

    /// One `CreateProcessW` call over buffers the caller keeps alive.
    ///
    /// # Errors
    /// No; the caller reports the OS error, because a retry needs it.
    fn create(
        line: &mut [u16],
        environment: &mut [u16],
        startup: &STARTUPINFOEXW,
        information: &mut PROCESS_INFORMATION,
        flags: u32,
    ) -> i32 {
        // SAFETY: every pointer is valid for the duration of this call: `line` and
        // `environment` are NUL-terminated wide buffers owned by the caller,
        // `startup` is a `STARTUPINFOEXW` whose `cb` matches its type and whose
        // attribute list is alive, and `information` is a live out-parameter.
        // `bInheritHandles` must be TRUE for a handle list to be honoured; the list
        // is exactly the two handles the caller marked inheritable.
        unsafe {
            CreateProcessW(
                null(),
                line.as_mut_ptr(),
                null(),
                null(),
                1,
                flags,
                environment.as_mut_ptr().cast::<core::ffi::c_void>(),
                null(),
                &startup.StartupInfo,
                information,
            )
        }
    }

    /// The attribute list `CreateProcessW` reads, deleted when it goes out of scope.
    struct AttributeList {
        /// `usize`-aligned storage: the API writes pointers into it.
        storage: Vec<usize>,
    }

    impl AttributeList {
        /// A list with room for `attributes` entries.
        ///
        /// # Errors
        /// Fails when the size cannot be learned or the list cannot be initialized.
        fn new(attributes: u32) -> io::Result<Self> {
            let mut size = 0usize;
            // SAFETY: a null list with a null reserved argument is the documented
            // sizing call; it writes only the required size into `size`.
            unsafe { InitializeProcThreadAttributeList(null_mut(), attributes, 0, &mut size) };
            if size == 0 {
                return Err(io::Error::last_os_error());
            }
            // The storage is local until the call succeeds: `Drop` deletes the list,
            // and deleting one that was never initialized is not what the API
            // documents, so no value that would delete it exists before there is a
            // list to own.
            let mut storage = vec![0; size.div_ceil(size_of::<usize>())];
            // SAFETY: `storage` holds at least the `size` bytes the sizing call
            // reported and is pointer-aligned; `size` is the same out-parameter.
            if unsafe {
                InitializeProcThreadAttributeList(
                    storage.as_mut_ptr().cast::<core::ffi::c_void>(),
                    attributes,
                    0,
                    &mut size,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { storage })
        }

        /// The initialized list, as the API takes it.
        fn pointer(&mut self) -> *mut core::ffi::c_void {
            self.storage.as_mut_ptr().cast::<core::ffi::c_void>()
        }
    }

    impl Drop for AttributeList {
        fn drop(&mut self) {
            // SAFETY: this list was initialized by `new` and its storage is still
            // allocated here, so deleting it once is exactly what the API requires.
            unsafe { DeleteProcThreadAttributeList(self.pointer()) };
        }
    }

    /// The process this CLI started.
    #[derive(Debug)]
    pub(crate) struct Child {
        /// The process handle, dropped once the child has been reaped.
        process: Option<OwnedHandle>,
        /// The exit code, once the child has ended.
        status: Option<ExitCode>,
    }

    /// How a child ended: Windows reports an exit code and nothing else.
    #[derive(Debug, Clone, Copy)]
    pub(crate) struct ExitCode {
        code: u32,
    }

    impl ExitCode {
        /// The exit code the platform reported.
        #[cfg(test)]
        pub(crate) fn code(&self) -> u32 {
            self.code
        }

        /// A status for the wait loop's tests, which never start a child.
        #[cfg(test)]
        pub(crate) fn for_test(code: u32) -> Self {
            Self { code }
        }
    }

    impl std::fmt::Display for ExitCode {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(formatter, "exit code: {}", self.code)
        }
    }

    impl Child {
        /// `Some` once the child has ended; reaps it.
        ///
        /// # Errors
        /// Fails when the process state cannot be read.
        pub(crate) fn try_wait(&mut self) -> io::Result<Option<ExitCode>> {
            if self.status.is_some() {
                return Ok(self.status);
            }
            let Some(process) = &self.process else {
                return Ok(self.status);
            };
            // SAFETY: `process` is a live process handle owned by this value, and a
            // zero timeout polls without blocking or consuming it.
            match unsafe { WaitForSingleObject(process.as_raw_handle(), 0) } {
                WAIT_OBJECT_0 => self.finish(),
                WAIT_TIMEOUT => Ok(None),
                _ => Err(io::Error::last_os_error()),
            }
        }

        /// Ask the platform to end the child.
        ///
        /// # Errors
        /// Fails when the child already ended or cannot be terminated.
        pub(crate) fn kill(&mut self) -> io::Result<()> {
            let Some(process) = &self.process else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the child has already been reaped",
                ));
            };
            // SAFETY: `process` is a live process handle owned by this value; the
            // exit code is this CLI's choice and carries no meaning of its own.
            if unsafe { TerminateProcess(process.as_raw_handle(), 1) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        /// Block until the child ends, and reap it.
        ///
        /// # Errors
        /// Fails when the child cannot be waited for.
        pub(crate) fn wait(&mut self) -> io::Result<ExitCode> {
            if let Some(status) = self.status {
                return Ok(status);
            }
            let Some(process) = &self.process else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the child has already been reaped",
                ));
            };
            // SAFETY: `process` is a live process handle owned by this value, and
            // `INFINITE` waits for it to end.
            if unsafe { WaitForSingleObject(process.as_raw_handle(), INFINITE) } != WAIT_OBJECT_0 {
                return Err(io::Error::last_os_error());
            }
            self.finish()?
                .ok_or_else(|| io::Error::other("the child ended without an exit code"))
        }

        /// Read the exit code and release the handle: closing it is how Windows
        /// lets go of a child that has ended.
        fn finish(&mut self) -> io::Result<Option<ExitCode>> {
            let Some(process) = self.process.take() else {
                return Ok(self.status);
            };
            let mut code = 0u32;
            // SAFETY: `process` is a live process handle and `code` is a live
            // out-parameter; the handle is put back on failure so the child is not
            // forgotten.
            if unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut code) } == 0 {
                let error = io::Error::last_os_error();
                self.process = Some(process);
                return Err(error);
            }
            self.status = Some(ExitCode { code });
            // `process` closes here, which is the reap.
            Ok(self.status)
        }
    }

    /// `exe args...` as one Windows command line, NUL-terminated.
    pub(super) fn command_line(exe: &Path, args: &[&str]) -> Vec<u16> {
        let mut parts: Vec<String> = Vec::with_capacity(args.len() + 1);
        parts.push(quote(exe.as_os_str()));
        parts.extend(args.iter().map(|arg| quote(OsStr::new(arg))));
        let mut line: Vec<u16> = parts.join(" ").encode_utf16().collect();
        line.push(0);
        line
    }

    /// One argument as Windows' command-line parsing reads it back.
    ///
    /// The rule set is the CRT's: an argument with no space, tab or quote stands as
    /// it is, and everything else is quoted with backslashes doubled before a quote
    /// and at the end, so `argv` on the far side is what was meant.
    pub(super) fn quote(arg: &OsStr) -> String {
        let text = arg.to_string_lossy();
        if !text.is_empty() && !text.contains([' ', '\t', '"']) {
            return text.into_owned();
        }
        let mut quoted = String::from("\"");
        let mut slashes = 0usize;
        for character in text.chars() {
            match character {
                '\\' => slashes += 1,
                '"' => {
                    quoted.push_str(&"\\".repeat(slashes * 2 + 1));
                    quoted.push('"');
                    slashes = 0;
                }
                character => {
                    quoted.push_str(&"\\".repeat(slashes));
                    quoted.push(character);
                    slashes = 0;
                }
            }
        }
        quoted.push_str(&"\\".repeat(slashes * 2));
        quoted.push('"');
        quoted
    }

    /// The environment as `CREATE_UNICODE_ENVIRONMENT` reads it: `key=value`
    /// pairs, each NUL-terminated, with a final NUL.
    ///
    /// Sorted so the block is the same for the same environment, which is what makes
    /// it testable; Windows itself does not care about the order.
    pub(super) fn environment_block<E>(variables: E) -> Vec<u16>
    where
        E: IntoIterator<Item = (OsString, OsString)>,
    {
        let mut sorted: Vec<(OsString, OsString)> = variables.into_iter().collect();
        sorted.sort();
        let mut block: Vec<u16> = Vec::new();
        for (key, value) in sorted {
            block.extend(key.encode_wide());
            block.push(u16::from(b'='));
            block.extend(value.encode_wide());
            block.push(0);
        }
        block.push(0);
        block
    }
}

/// Why a spawn did not become ready; the detail names the endpoint and the log.
#[derive(Debug)]
pub struct ReadinessFailure {
    /// Operator-facing explanation, carrying both paths.
    pub detail: String,
}

/// Why the wait loop stopped without an answer.
#[derive(Debug)]
enum WaitError {
    /// The child exited before answering.
    Exited(ChildStatus),
    /// The budget ran out while the child was still alive.
    Expired,
}

/// Spawn-independent wait loop: probe until an answer, an exit, or the budget.
fn await_answer<A, E>(
    budget: Duration,
    poll: Duration,
    mut attempt: A,
    mut exited: E,
) -> Result<DaemonStatus, WaitError>
where
    A: FnMut() -> Option<DaemonStatus>,
    E: FnMut() -> Option<ChildStatus>,
{
    let started = Instant::now();
    loop {
        if let Some(status) = attempt() {
            return Ok(status);
        }
        if let Some(status) = exited() {
            return Err(WaitError::Exited(status));
        }
        if started.elapsed() >= budget {
            return Err(WaitError::Expired);
        }
        std::thread::sleep(poll);
    }
}

/// What the pre-spawn lock probe found.
#[derive(Debug)]
pub enum LockProbe {
    /// A process holds the lock: a daemon answers or is starting.
    Held,
    /// Nobody holds the lock: a daemon may be spawned.
    Free,
}

/// Probe the daemon lock without creating it.
///
/// The lock is opened read-only, so probing creates nothing in the state
/// directory, and dropping the handle releases a lock this probe took.
///
/// # Errors
/// Fails when the lock file exists but cannot be opened or probed.
pub fn probe_lock(lock: &Path) -> io::Result<LockProbe> {
    let file = match File::open(lock) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(LockProbe::Free),
        Err(error) => return Err(error),
    };
    match file.try_lock() {
        Ok(()) => Ok(LockProbe::Free),
        Err(std::fs::TryLockError::WouldBlock) => Ok(LockProbe::Held),
        Err(std::fs::TryLockError::Error(error)) => Err(error),
    }
}

/// Wait for the daemon that holds the lock to answer, within the startup budget.
///
/// # Errors
/// Fails naming the lock and the log when nothing answers within the budget.
pub fn wait_for_holder(
    endpoint: &Endpoint,
    lock: &Path,
    log: &Path,
) -> Result<DaemonStatus, ReadinessFailure> {
    match await_answer(READY_BUDGET, READY_POLL, probe_endpoint(endpoint), || None) {
        Ok(status) => Ok(status),
        Err(_) => Err(ReadinessFailure {
            detail: format!(
                "the daemon lock {} is held by a process that never answered {} within {} s; \
                 see {}",
                lock.display(),
                endpoint.display(),
                READY_BUDGET.as_secs(),
                log.display()
            ),
        }),
    }
}

/// Poll the endpoint until the spawned daemon answers or the budget runs out.
///
/// On every failure the child is terminated and reaped, so a late daemon cannot
/// outlive a failed `start`.
///
/// # Errors
/// Fails with a detail naming the endpoint and the log when the child exits or
/// the budget expires.
pub fn wait_ready(
    endpoint: &Endpoint,
    log: &Path,
    spawned: &mut Spawned,
) -> Result<DaemonStatus, ReadinessFailure> {
    let answered = await_answer(READY_BUDGET, READY_POLL, probe_endpoint(endpoint), || {
        spawned.exit_status()
    });
    match answered {
        Ok(status) => Ok(status),
        Err(WaitError::Exited(status)) => {
            // A concurrent start may have won the lock, which makes this child
            // exit before it binds. Keep probing for a short settle window: if the
            // winner comes up, report it instead of a timeout.
            let settled = await_answer(
                CHILD_EXIT_SETTLE,
                READY_POLL,
                probe_endpoint(endpoint),
                || None,
            );
            spawned.terminate();
            match settled {
                Ok(status) => Ok(status),
                Err(_) => Err(ReadinessFailure {
                    detail: format!(
                        "the daemon for {} exited ({status}) before answering and nothing answered \
                         within {} s; see {}",
                        endpoint.display(),
                        CHILD_EXIT_SETTLE.as_secs(),
                        log.display()
                    ),
                }),
            }
        }
        Err(error) => {
            spawned.terminate();
            Err(ReadinessFailure {
                detail: describe(&error, endpoint, log),
            })
        }
    }
}

/// One readiness attempt: the daemon's state when it answers, otherwise nothing.
fn probe_endpoint(endpoint: &Endpoint) -> impl FnMut() -> Option<DaemonStatus> + '_ {
    move || match client::probe_with_timeout(endpoint, READY_ATTEMPT_TIMEOUT) {
        Probe::Answered(status) => Some(status),
        Probe::NotRunning | Probe::Unavailable(_) => None,
    }
}

fn describe(error: &WaitError, endpoint: &Endpoint, log: &Path) -> String {
    match error {
        WaitError::Exited(status) => format!(
            "the daemon for {} exited ({status}) before answering; see {}",
            endpoint.display(),
            log.display()
        ),
        WaitError::Expired => format!(
            "the daemon for {} did not answer within {} s; see {}",
            endpoint.display(),
            READY_BUDGET.as_secs(),
            log.display()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{await_answer, WaitError};
    use crate::sys::exited_status;
    use std::time::Duration;

    /// Holds an endpoint's only instance, connected, so every other connect meets
    /// `ERROR_PIPE_BUSY` for as long as it lives.
    #[cfg(windows)]
    struct Busy {
        _instance: tokio::net::windows::named_pipe::NamedPipeServer,
        _occupant: tokio::net::windows::named_pipe::NamedPipeClient,
        _runtime: tokio::runtime::Runtime,
    }

    #[cfg(windows)]
    impl Busy {
        fn hold(name: &std::path::Path) -> Self {
            use tokio::net::windows::named_pipe::{ClientOptions, PipeMode, ServerOptions};

            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime for the holder");
            let instance = {
                let _entered = runtime.enter();
                ServerOptions::new()
                    .pipe_mode(PipeMode::Byte)
                    .first_pipe_instance(true)
                    .create(name)
                    .expect("the endpoint's only instance")
            };
            let occupant = {
                let _entered = runtime.enter();
                ClientOptions::new()
                    .open(name)
                    .expect("a client that consumes the instance")
            };
            runtime
                .block_on(instance.connect())
                .expect("the instance serves");
            Self {
                _instance: instance,
                _occupant: occupant,
                _runtime: runtime,
            }
        }
    }

    /// A status the fake answer fabricates still ends the wait on the first round,
    /// which is the rule `await_answer` owns; it runs on both hosts. A readiness
    /// attempt against an endpoint whose only instance is in use, on the other
    /// hand, ends at its own budget and reports *no answer*, which is what keeps
    /// the startup wait probing instead of failing the start.
    #[test]
    fn the_startup_wait_ends_on_an_exit_or_its_own_budget() {
        // A fabricated status ends the wait on the first round.
        let mut attempts = 0_u8;
        let answer = await_answer(
            Duration::from_secs(5),
            Duration::from_millis(5),
            || {
                attempts += 1;
                None
            },
            || Some(exited_status(1)),
        );
        assert!(
            matches!(answer, Err(WaitError::Exited(_))),
            "a fabricated exit ends the wait: {answer:?}"
        );
        assert_eq!(attempts, 1, "an exit must end the wait on the first round");

        // A busy pipe is "no answer yet", not a failed attempt.
        #[cfg(windows)]
        {
            use hand_daemon::Endpoint;
            use std::time::Instant;

            let base = std::env::temp_dir().join(format!("hand-readiness-{}", std::process::id()));
            let endpoint = Endpoint::in_dir(&base).expect("a pipe name from a scratch base");
            let busy = Busy::hold(endpoint.socket_path());

            let mut attempt = super::probe_endpoint(&endpoint);
            let started = Instant::now();
            let answer = attempt();
            let elapsed = started.elapsed();
            drop(busy);

            assert!(
                answer.is_none(),
                "a busy attempt reports no answer so the startup wait keeps probing"
            );
            assert!(
                elapsed >= Duration::from_millis(200),
                "the attempt waits out its own budget before giving up: {elapsed:?}"
            );
            assert!(
                elapsed < Duration::from_secs(2),
                "one attempt cannot borrow the startup wait's whole bound: {elapsed:?}"
            );
        }
    }

    /// A real child's exit reaches the wait loop, so the rule above is also proven
    /// against a status the operating system produced rather than one this test
    /// wrote. Unix only: the case needs a program that exits at once and proves
    /// nothing the fabricated status does not, so it would be a Windows `/bin/true`
    /// dependency for no extra coverage.
    #[cfg(unix)]
    #[test]
    fn a_real_child_that_exits_is_reported_as_an_exit() {
        let mut attempts = 0_u8;
        let answer = await_answer(
            Duration::from_secs(5),
            Duration::from_millis(5),
            || {
                attempts += 1;
                None
            },
            || std::process::Command::new("true").status().ok(),
        );
        assert!(
            matches!(answer, Err(WaitError::Exited(_))),
            "got {answer:?}"
        );
        assert_eq!(attempts, 1, "an exit must end the wait on the first round");
    }
}

/// The Windows transaction's own contracts: its quotter, its environment block, and
/// that it can kill and reap a child it started.
#[cfg(all(test, windows))]
mod windows_tests {
    use super::detached;
    use std::ffi::OsStr;
    use std::path::PathBuf;

    /// A log path that no other test shares.
    fn scratch_log(test: &str) -> PathBuf {
        std::env::temp_dir().join(format!("hand-spawn-{}-{test}.log", std::process::id()))
    }

    /// An argument that needs no quoting keeps its spelling; a space is the reason
    /// to quote at all; an embedded quote is escaped with backslashes, with a
    /// trailing backslash doubled so the closing quote still closes; and the two
    /// shapes it feeds - the quoted argv line and the environment block - are the
    /// transaction's own facts.
    #[test]
    fn the_transaction_builds_its_command_line_from_quoted_arguments() {
        let cases: [(&str, &str, &str); 9] = [
            (
                "an argument without whitespace or quotes",
                "front-lock",
                "front-lock",
            ),
            (
                "a Windows path without whitespace",
                r"C:\work\hand.exe",
                r"C:\work\hand.exe",
            ),
            ("a lone trailing backslash", "trailing\\", "trailing\\"),
            (
                "a path with a space",
                r"C:\Program Files\hand.exe",
                r#""C:\Program Files\hand.exe""#,
            ),
            (
                "a command with a space",
                "daemon start",
                r#""daemon start""#,
            ),
            ("an embedded quote", r#"say "hi""#, r#""say \"hi\"""#),
            (
                "a trailing backslash with a space",
                r"with space\",
                r#""with space\\""#,
            ),
            ("a quote after a backslash", r#"a\"b"#, r#""a\\\"b""#),
            ("an empty argument", "", r#""""#),
        ];
        for (case, argument, expected) in cases {
            assert_eq!(
                detached::quote(OsStr::new(argument)),
                expected,
                "{case}: {argument:?}"
            );
        }

        the_command_line_is_the_quoted_argv("the command line");
        the_environment_block_is_key_value_pairs("the environment block");
    }

    /// The command line is the quoted argv, NUL-terminated.
    fn the_command_line_is_the_quoted_argv(case: &str) {
        let line = detached::command_line(
            std::path::Path::new(r"C:\Program Files\hand.exe"),
            &["daemon", "start", "a b"],
        );
        let rendered = String::from_utf16(&line[..line.len() - 1]).expect("valid text");
        assert_eq!(
            rendered, r#""C:\Program Files\hand.exe" daemon start "a b""#,
            "{case}: the command line is the quoted argv"
        );
        assert_eq!(line.last(), Some(&0), "{case}: the line is NUL-terminated");
    }

    /// The environment block is `key=value` pairs, sorted, doubly NUL-terminated.
    fn the_environment_block_is_key_value_pairs(case: &str) {
        let block =
            detached::environment_block([("B".into(), "2".into()), ("A".into(), "1".into())]);
        let text = String::from_utf16(&block).expect("valid text");
        assert_eq!(
            text, "A=1\0B=2\0\0",
            "{case}: sorted key=value pairs, doubly NUL-terminated"
        );
    }

    /// The transaction starts a child outside the caller's handle table, and the
    /// handle it keeps kills and reaps exactly that child.
    #[test]
    fn terminate_kills_and_reaps_a_running_child() {
        let log = scratch_log("terminate");
        // A child that stays alive on its own for about a minute and writes to the
        // stdout it was given, which is NUL here.
        let mut child = detached::spawn(
            std::path::Path::new("ping.exe"),
            &["-n", "60", "127.0.0.1"],
            &log,
        )
        .expect("a running child");
        assert!(
            child.try_wait().expect("a poll").is_none(),
            "the child must still be running"
        );

        child.kill().expect("the child can be terminated");
        let status = child.wait().expect("the child is reaped");
        assert_ne!(
            status.code(),
            0,
            "a terminated child does not report success: {status}"
        );
        assert!(
            status.to_string().starts_with("exit code: "),
            "a Windows status is one exit code: {status}"
        );
        assert!(
            child.try_wait().expect("a poll after the reap").is_some(),
            "a reaped child keeps its exit code"
        );
        let _ = std::fs::remove_file(&log);
    }
}
