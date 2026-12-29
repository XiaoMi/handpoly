//! The Windows console path, driven through a pseudo console.
//!
//! The Unix suite proves the attachment on a pty; this is its Windows counterpart. A
//! pseudo console (`CreatePseudoConsole`) gives the child a real console as its stdin,
//! so the attachment holds a genuine console mode rather than a pipe, and the bytes the
//! console client receives are the bytes the channel must carry. The child is the built
//! `hand` binary, attached to a named-pipe stand-in that records what reached it.
//!
//! What is asserted end to end: the escape prefix and `Ctrl-C` never reach the channel as
//! themselves while the bytes they stand for do, the exit sequence ends the attachment with
//! status `0`, and a delivery the stand-in issued before that sequence was typed still
//! reaches the client's output - "escape exit finishes the delivery".
//! `a_pseudo_console_starts_a_client` is its own independent startup/output check, not a
//! prerequisite run by the interaction cases: it runs `cmd.exe` on a console with no
//! stand-in, so a host that cannot create a console client is reported by that test alone.
//! The interaction cases run unconditionally, and a failure is attributed by the test name
//! in the same run. Neither the check nor the interaction cases are skipped.
//!
//! Two creation details are load-bearing, and both are easy to get wrong:
//! `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE` carries the `HPCON` **value** (not a pointer to
//! it) with `size_of::<HPCON>()` as its size, and `STARTF_USESTDHANDLES` must be set with
//! all three handles left null. Without the second flag Windows duplicates this process's
//! standard handles into the console child even when inheritance is off, so the client
//! reads the *test's* console and the attachment sees end of stdin immediately.
//!
//! The console mode is not read back here: a pseudo console's input mode is only
//! observable from a client of that console, and this process would have to give up its
//! own console to become one. What the mode is worth shows in the bytes instead - a
//! console left in line-input mode delivers nothing until Enter, so the typed bytes
//! arriving at all is the proof raw mode was taken. These tests therefore do not directly
//! prove that the previous console mode is restored, and nothing here claims they do.
//!
//! No physical board and no console-mode environment variable are needed: the stand-in
//! speaks the daemon protocol over a named pipe, and a supported native Windows host
//! executes these cases with a plain `cargo test`.

// The pseudo console has no safe wrapper in this workspace, and a test cannot reuse the
// crate's module-scoped allowance: this file is its own crate. Every `unsafe` call below
// carries the ownership note that makes it sound.
#![cfg(windows)]
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

mod common;

use common::process::{lock_until, Registry, Writer};
use common::SERIAL0;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hand_contracts::{
    ChannelData, ChannelDataParams, ChannelInputParams, JSONRPC_VERSION, METHOD_CHANNEL_ATTACH,
    METHOD_DAEMON_STATUS, NOTIFICATION_CHANNEL_DATA, NOTIFICATION_CHANNEL_INPUT,
    NOTIFICATION_CHANNEL_INPUT_END,
};
use hand_daemon::Endpoint;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Console::{ClosePseudoConsole, CreatePseudoConsole, COORD, HPCON};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
    InitializeProcThreadAttributeList, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject, EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

/// `CREATE_UNICODE_ENVIRONMENT`: the environment block below is UTF-16.
const CREATE_UNICODE_ENVIRONMENT: u32 = 0x0000_0400;

/// What the console client types: the doubled escape prefix (which delivers one `0x01`),
/// `Ctrl-C` (data while the console is raw), and text.
const TYPED: &[u8] = b"\x01\x01\x03typed";

/// What the channel must receive from [`TYPED`]: one prefix byte, the control byte, and
/// the text unchanged.
const EXPECTED: &[u8] = b"\x01\x03typed";

/// The exit sequence, `Ctrl-A Ctrl-C`.
const EXIT: &[u8] = b"\x01\x03";

/// What the stand-in issues before [`EXIT`] is typed, so the escape exit has a delivery to
/// finish. It has to be printable: the child writes it to the console, which is where the
/// test reads it back.
const DELIVERED: &[u8] = b"queued-delivery\r\n";

/// How long the whole exchange may take before the test calls it a hang.
const DEADLINE: Duration = Duration::from_secs(30);

/// How long the client is given to take the console raw before the test types.
///
/// The attachment sets the mode after its acknowledgement and offers no other signal, so
/// typing earlier would be line-edited by a console that is still in line-input mode and
/// held until an Enter that never comes.
const SETTLE: Duration = Duration::from_millis(200);

/// A scratch root that removes itself, driving this user's one real daemon slot.
struct State {
    life: common::lifecycle::Lifecycle,
}

impl State {
    fn new(name: &str) -> Self {
        let path = common::scratch_root(&format!("console-{name}"));
        let lock = hand_daemon::lock_path().expect("the daemon lock path");
        let life = common::lifecycle::Lifecycle::new(path, lock);
        let mut stop = common::Command::new(env!("CARGO_BIN_EXE_hand"));
        stop.owned_by(life.owners.clone());
        stop.args(["daemon", "stop", "--json"]);
        let (guard, fresh) = life.take_slot();
        if fresh {
            common::lifecycle::takeover_stop(&mut stop);
        }
        life.hold_slot(guard);
        Self { life }
    }
}

impl State {
    fn shutdown(&self) -> std::io::Result<()> {
        let mut stop = common::Command::new(env!("CARGO_BIN_EXE_hand"));
        stop.owned_by(self.life.owners.clone())
            .args(["daemon", "stop", "--json"]);
        let mut status = common::Command::new(env!("CARGO_BIN_EXE_hand"));
        status
            .owned_by(self.life.owners.clone())
            .args(["daemon", "status", "--json"]);
        self.life.shutdown(stop, status)
    }
}

/// The environment the child is given: this process's, unchanged, so the CLI
/// reaches the same real daemon slot this process would.
fn environment() -> Vec<u16> {
    let mut block = Vec::new();
    for (key, value) in std::env::vars_os() {
        append_entry(&mut block, &key, &value);
    }
    block.push(0);
    block
}

/// Append one `key=value\0` entry to an environment block.
fn append_entry(block: &mut Vec<u16>, key: &std::ffi::OsStr, value: &std::ffi::OsStr) {
    block.extend(key.encode_wide());
    block.push(b'=' as u16);
    block.extend(value.encode_wide());
    block.push(0);
}

/// One UTF-16, nul-terminated copy of `text`.
fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    let mut encoded: Vec<u16> = text.as_ref().encode_wide().collect();
    encoded.push(0);
    encoded
}

/// Why a console client could not be given a console.
///
/// Each variant names the stage that failed so a probe failure is attributable to the
/// platform rather than to the application the test wanted to drive.
#[derive(Debug)]
struct SpawnFailure {
    stage: &'static str,
    error: std::io::Error,
}

impl SpawnFailure {
    fn new(stage: &'static str, error: std::io::Error) -> Self {
        Self { stage, error }
    }
}

impl std::fmt::Display for SpawnFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.stage, self.error)
    }
}

/// Retains partial native creation and failed cleanup for checked retry.
struct Console {
    core: Arc<Mutex<ConsoleCore>>,
    registry: Registry,
    execution: Instant,
}
struct ConsoleCore {
    console: Option<HPCON>,
    console_input: Option<OwnedHandle>,
    console_output: Option<OwnedHandle>,
    input: Option<Writer>,
    output: Option<std::fs::File>,
    root: Option<OwnedHandle>,
    primary_thread: Option<OwnedHandle>,
    closing: Option<(std::thread::JoinHandle<()>, std::sync::mpsc::Receiver<()>)>,
    rendered: Vec<u8>,
    eof: bool,
    closed: bool,
    failed: bool,
    forced: bool,
    status: Option<u32>,
    execution: Instant,
    total: Instant,
    last_cleanup: Option<Instant>,
}
impl ConsoleCore {
    fn root_exited(&self) -> std::io::Result<bool> {
        let Some(root) = &self.root else {
            return Ok(true);
        };
        match unsafe { WaitForSingleObject(root.as_raw_handle(), 0) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(last_error()),
        }
    }

    fn terminate_root(&mut self) -> std::io::Result<()> {
        if self.root_exited()? {
            return Ok(());
        }
        let root = self.root.as_ref().expect("an observed console root");
        if unsafe { TerminateProcess(root.as_raw_handle(), 1) } == 0 {
            let error = last_error();
            if !self.root_exited()? {
                return Err(error);
            }
        } else {
            self.forced = true;
        }
        Ok(())
    }

    fn reap_root(&mut self, deadline: Instant) -> std::io::Result<()> {
        while !self.root_exited()? {
            if Instant::now() >= deadline {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "console root exit deadline exhausted",
                ));
            }
            std::thread::sleep(
                Duration::from_millis(2).min(deadline.saturating_duration_since(Instant::now())),
            );
        }
        self.root.take();
        Ok(())
    }
    fn pump(&mut self, deadline: Instant) -> std::io::Result<()> {
        while let Some(output) = &mut self.output {
            if Instant::now() >= deadline {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "console capture deadline exhausted",
                ));
            }
            let mut buffer = [0; 4096];
            match hand_test_support::capture::read_available(output, &mut buffer)? {
                None => break,
                Some(0) => {
                    self.output.take();
                    self.eof = true;
                    break;
                }
                Some(read) => self.rendered.extend_from_slice(&buffer[..read]),
            }
        }
        Ok(())
    }
    fn shutdown_until(
        &mut self,
        deadline: Instant,
        capture: Option<Instant>,
    ) -> std::io::Result<()> {
        if self.closed {
            return Ok(());
        }
        self.last_cleanup = Some(deadline);
        self.terminate_root()?;
        self.reap_root(deadline)?;
        if let Some(input) = &mut self.input {
            input.finish_until(deadline)?;
        }
        if let Some(console) = self.console.take() {
            let input = self.console_input.take();
            let output = self.console_output.take();
            let (completed, completion) = std::sync::mpsc::channel();
            let worker = std::thread::spawn(move || {
                // SAFETY: exclusive HPCON and source-pipe ownership is transferred
                // here once; a retained reader continues draining while close runs.
                unsafe { ClosePseudoConsole(console) };
                drop((input, output));
                let _ = completed.send(());
            });
            self.closing = Some((worker, completion));
        }
        let capture = capture.unwrap_or(deadline).min(deadline);
        loop {
            self.pump(capture)?;
            if self
                .closing
                .as_ref()
                .is_some_and(|(worker, _)| worker.is_finished())
            {
                let (_, completion) = self.closing.as_ref().expect("retained close worker");
                completion.try_recv().map_err(|error| {
                    std::io::Error::other(format!("console close did not complete: {error}"))
                })?;
                // The worker has reported IO release and finished; this is not a
                // detached live close task or a blocking rendering-thread join.
                self.closing.take();
            }
            if self.closing.is_none() && self.eof {
                self.input.take();
                self.primary_thread.take();
                self.closed = true;
                return Ok(());
            }
            if Instant::now() >= capture {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "console close/capture incomplete; ownership retained",
                ));
            }
            std::thread::sleep(
                Duration::from_millis(2).min(capture.saturating_duration_since(Instant::now())),
            );
        }
    }
    fn wait(&mut self, budget: Duration) -> std::io::Result<u32> {
        if self.failed {
            return Err(std::io::Error::other("prior console attempt failed"));
        }
        if self.closed {
            return self
                .status
                .ok_or_else(|| std::io::Error::other("console has no completed client"));
        }
        let execution = self.execution.min(Instant::now() + budget);
        loop {
            self.pump(execution)?;
            let root = self
                .root
                .as_ref()
                .ok_or_else(|| std::io::Error::other("console client not created"))?;
            // SAFETY: the unreleased process handle belongs to this console instance;
            // zero-duration waits only observe it, never a PID/name lookup.
            if unsafe { WaitForSingleObject(root.as_raw_handle(), 0) } == WAIT_OBJECT_0 {
                let mut code = 0;
                // SAFETY: the same owned handle and a live exit-code slot.
                if unsafe { GetExitCodeProcess(root.as_raw_handle(), &mut code) } != 1 {
                    return Err(last_error());
                }
                if self.forced {
                    return Err(std::io::Error::other(
                        "forced console status is not completion",
                    ));
                }
                self.status = Some(code);
                self.shutdown_until(
                    self.total,
                    Some(execution.min(Instant::now() + common::process::CAPTURE)),
                )?;
                return Ok(code);
            }
            if Instant::now() >= execution {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "console execution deadline exhausted",
                ));
            }
            std::thread::sleep(
                Duration::from_millis(2).min(execution.saturating_duration_since(Instant::now())),
            );
        }
    }
}

impl Console {
    /// Spawn `command_line` attached to a fresh pseudo console.
    ///
    /// Readiness capture keeps draining during bounded native console close. Partial
    /// creation belongs to the same registry as the client, including failed retries.
    fn spawn(
        command_line: &mut [u16],
        environment: Option<&[u16]>,
        registry: Registry,
        budget: Duration,
    ) -> Result<Self, SpawnFailure> {
        let execution = Instant::now() + budget;
        let (input_read, input_write) =
            pipe().map_err(|error| SpawnFailure::new("input pipe", error))?;
        let (output_read, output_write) = match pipe() {
            Ok(ends) => ends,
            Err(error) => {
                close(input_read);
                close(input_write);
                return Err(SpawnFailure::new("output pipe", error));
            }
        };
        let mut console: HPCON = 0;
        let size = COORD { X: 120, Y: 30 };
        // SAFETY: both ends are open pipes of this process, `size` is the console's
        // character grid, and `console` is a live `HPCON` slot.
        let created =
            unsafe { CreatePseudoConsole(size, input_read, output_write, 0, &mut console) };
        if created != 0 {
            let failure = SpawnFailure::new("pseudo console", last_error());
            close(input_read);
            close(input_write);
            close(output_read);
            close(output_write);
            return Err(failure);
        }

        // SAFETY: each successful CreatePipe handle is transferred once into an
        // owning standard-library wrapper; no raw-handle close follows this point.
        let (source_input, source_output, input, output) = unsafe {
            (
                OwnedHandle::from_raw_handle(input_read),
                OwnedHandle::from_raw_handle(output_write),
                OwnedHandle::from_raw_handle(input_write),
                OwnedHandle::from_raw_handle(output_read),
            )
        };
        let core = Arc::new(Mutex::new(ConsoleCore {
            console: Some(console),
            console_input: Some(source_input),
            console_output: Some(source_output),
            input: Some(Writer::from_pipe(std::fs::File::from(input), execution)),
            output: Some(std::fs::File::from(output)),
            root: None,
            primary_thread: None,
            closing: None,
            rendered: Vec::new(),
            eof: false,
            closed: false,
            failed: false,
            forced: false,
            status: None,
            execution,
            total: execution + common::process::CLEANUP,
            last_cleanup: None,
        }));
        let retained = Arc::clone(&core);
        registry.register(move |deadline| {
            lock_until(&retained, deadline)?.shutdown_until(deadline, None)
        });
        let owner = Self {
            core,
            registry,
            execution,
        };
        let mut list = attribute_list(console)
            .map_err(|error| SpawnFailure::new("console attribute list", error))?;
        let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
        startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        // Stand-in for "no handles at all": without this flag Windows duplicates this
        // process's standard handles into a console child even when inheritance is off,
        // so the client would read this process's console instead of its own. Left NULL,
        // the console the attribute names fills them in.
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.lpAttributeList = list.as_mut_ptr();
        let mut child: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        // A null environment inherits this process's; a block must be double-nul-terminated
        // UTF-16, and only with a block does `CREATE_UNICODE_ENVIRONMENT` mean anything.
        let (environment_ptr, environment_flag) = match environment {
            Some(block) => (block.as_ptr().cast::<c_void>(), CREATE_UNICODE_ENVIRONMENT),
            None => (std::ptr::null(), 0),
        };
        // SAFETY: `command_line` is a mutable nul-terminated buffer that outlives the
        // call, the startup block and its attribute list are live and correctly sized,
        // the environment pointer is null or a double-nul-terminated UTF-16 block, and
        // `child` receives handles this process closes.
        let spawned = unsafe {
            CreateProcessW(
                std::ptr::null(),
                command_line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT | environment_flag,
                environment_ptr,
                std::ptr::null(),
                &startup.StartupInfo,
                &mut child,
            )
        };
        let spawn_error = last_error();
        // The console has been copied into the child, so the list is released here rather
        // than living as long as the process.
        drop(list);
        if spawned != 1 {
            return Err(SpawnFailure::new("console client process", spawn_error));
        }
        {
            let mut core = lock_until(&owner.core, execution)
                .map_err(|error| SpawnFailure::new("console ownership", error))?;
            core.root = Some(unsafe { OwnedHandle::from_raw_handle(child.hProcess) });
            core.primary_thread = Some(unsafe { OwnedHandle::from_raw_handle(child.hThread) });
        }
        Ok(owner)
    }

    /// Type within the original execution budget, including writer completion.
    fn type_bytes(&self, bytes: &[u8]) {
        let mut core = lock_until(&self.core, self.execution).expect("console input ownership");
        core.pump(self.execution).expect("bounded console capture");
        let result = core
            .input
            .as_mut()
            .expect("owned console input")
            .write(bytes);
        let (ok, written): (i32, u32) = match result {
            Ok(count) => (1, count.try_into().expect("console input length")),
            Err(_) => (0, 0),
        };
        assert_eq!(ok, 1, "the console accepts input: {}", last_error());
        assert_eq!(written as usize, bytes.len(), "every byte was typed");
    }
    /// Completion includes close and rendering EOF; timeout never returns a killed code.
    fn wait(&mut self, budget: Duration) -> Option<u32> {
        let total = self.execution + common::process::CLEANUP;
        let mut core = lock_until(&self.core, total).ok()?;
        match core.wait(budget) {
            Ok(code) => Some(code),
            Err(_) => {
                core.failed = true;
                let total = core.total;
                let _ = core.shutdown_until(total, None);
                None
            }
        }
    }
    fn shutdown(&self) -> std::io::Result<()> {
        let deadline = Instant::now() + common::process::CLEANUP;
        lock_until(&self.core, deadline)?.shutdown_until(deadline, None)
    }
    /// Partial rendering remains available even after a failed attempt.
    fn rendered(&self) -> Vec<u8> {
        self.core
            .try_lock()
            .map(|core| core.rendered.clone())
            .unwrap_or_default()
    }
    fn rendered_until(&self, needle: &[u8], budget: Duration) -> String {
        let deadline = self.execution.min(Instant::now() + budget);
        loop {
            let rendered = self.rendered();
            if rendered
                .windows(needle.len())
                .any(|window| window == needle)
                || Instant::now() >= deadline
            {
                return String::from_utf8_lossy(&rendered).into_owned();
            }
            if let Ok(mut core) = lock_until(&self.core, deadline) {
                let _ = core.pump(deadline);
            }
            std::thread::sleep(
                Duration::from_millis(2).min(deadline.saturating_duration_since(Instant::now())),
            );
        }
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        let deadline = Instant::now() + Duration::from_millis(200);
        let result = lock_until(&self.core, deadline).and_then(|mut core| {
            let deadline = core
                .last_cleanup
                .map_or(deadline, |last| last.min(deadline));
            core.shutdown_until(deadline, None)
        });
        if let Err(error) = result {
            self.registry.emergency_failure(&error);
        }
    }
}

/// An attribute list that carries exactly one attribute: the pseudo console.
///
/// It is heap-allocated because the platform requires it to survive the `CreateProcessW`
/// call while keeping the pointers it was initialised with.
struct AttributeList(Vec<u64>);

impl AttributeList {
    fn as_mut_ptr(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.0.as_mut_ptr().cast()
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        // SAFETY: the buffer was initialised by `InitializeProcThreadAttributeList` and is
        // freed exactly once, after the attributes were used.
        unsafe { DeleteProcThreadAttributeList(self.as_mut_ptr()) };
    }
}

/// Build the one-attribute list that hands `console` to the child.
///
/// A failed measure allocates nothing; a failed update drops the initialised list, whose
/// destructor deletes it, so the caller only has to release the console and pipes.
fn attribute_list(console: HPCON) -> Result<AttributeList, std::io::Error> {
    let mut size = 0_usize;
    // SAFETY: the measuring call takes a null list and a live size slot, as documented.
    unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size) };
    if size == 0 {
        return Err(last_error());
    }
    let mut storage = vec![0_u64; size.div_ceil(8)];
    let list = storage.as_mut_ptr().cast::<c_void>();
    // SAFETY: the buffer is at least `size` bytes, and the returned owner keeps it alive
    // while the list is in use.
    if unsafe { InitializeProcThreadAttributeList(list, 1, 0, &mut size) } == 0 {
        return Err(last_error());
    }
    let mut list = AttributeList(storage);
    // SAFETY: the list is initialised for one attribute, and the value is the `HPCON`
    // itself - the console handle, not a pointer to it - which is what the attribute
    // carries: the platform copies `size_of::<HPCON>()` bytes out of that address.
    let value = console as usize as *const c_void;
    if unsafe {
        UpdateProcThreadAttribute(
            list.as_mut_ptr(),
            0,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
            value,
            std::mem::size_of::<HPCON>(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    } == 0
    {
        return Err(last_error());
    }
    Ok(list)
}

/// An anonymous pipe: the read end first, the write end second.
fn pipe() -> std::io::Result<(HANDLE, HANDLE)> {
    let mut read: HANDLE = std::ptr::null_mut();
    let mut write: HANDLE = std::ptr::null_mut();
    // SAFETY: both slots are live, the default attributes are what a pseudo console needs,
    // and a size of zero asks for the platform's buffer default. The handles are not
    // inheritable: the child receives the console, not these pipes.
    if unsafe { CreatePipe(&mut read, &mut write, std::ptr::null(), 0) } == 0 {
        return Err(last_error());
    }
    Ok((read, write))
}

fn close(handle: HANDLE) {
    // SAFETY: the caller gives up its ownership of this handle here, exactly once.
    unsafe { CloseHandle(handle) };
}

fn last_error() -> std::io::Error {
    // SAFETY: reads the calling thread's last-error slot, which takes no argument.
    std::io::Error::from_raw_os_error(unsafe { GetLastError() } as i32)
}

/// Answer the lazy-start probe so the CLI proceeds rather than spawning a daemon.
async fn answer_probe(probe: NamedPipeServer) -> std::io::Result<()> {
    probe.connect().await?;
    let (read, mut write) = tokio::io::split(probe);
    let mut lines = BufReader::new(read);
    let request = read_request(&mut lines).await?;
    assert_eq!(
        request["method"],
        json!(METHOD_DAEMON_STATUS),
        "the first request is the daemon probe: {request}"
    );
    write_json(
        &mut write,
        &json!({
            "jsonrpc": JSONRPC_VERSION,
            "id": request["id"],
            "result": {
                "running": true,
                "pid": 4242,
                "started_at": "2026-01-01T00:00:00Z",
                "endpoint": "\\\\.\\pipe\\hand-stand-in",
                "protocol": 1,
                "connections": 1
            }
        }),
    )
    .await
}

/// Accept the attachment and acknowledge `channel.attach`.
///
/// The write half is handed back so the connection stays open while the client types:
/// dropping it would close the attachment before there was anything to send.
async fn accept_attachment(
    attach: NamedPipeServer,
) -> std::io::Result<(
    BufReader<ReadHalf<NamedPipeServer>>,
    WriteHalf<NamedPipeServer>,
)> {
    attach.connect().await?;
    let (read, mut write) = tokio::io::split(attach);
    let mut lines = BufReader::new(read);
    let request = read_request(&mut lines).await?;
    assert_eq!(
        request["method"],
        json!(METHOD_CHANNEL_ATTACH),
        "the second connection is the attachment: {request}"
    );
    write_json(
        &mut write,
        &json!({
            "jsonrpc": JSONRPC_VERSION,
            "id": request["id"],
            "result": {"dut": "front-lock", "channel": "serial:0"}
        }),
    )
    .await?;
    Ok((lines, write))
}

/// One `channel.data` notification carrying `bytes`, as the daemon sends a delivery.
fn data_notification(bytes: &[u8]) -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "method": NOTIFICATION_CHANNEL_DATA,
        "params": ChannelDataParams {
            dut: "front-lock".to_owned(),
            channel: SERIAL0,
            data: ChannelData::from_bytes(bytes),
        },
    })
}

/// One `channel.lease` notice with exactly the members its phase carries.
fn lease_notification(phase: &str, holder: Option<&str>) -> Value {
    let mut params = json!({
        "dut": "front-lock",
        "channel": SERIAL0,
        "phase": phase,
    });
    if let Some(holder) = holder {
        params["holder"] = json!(holder);
    }
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "method": hand_contracts::NOTIFICATION_CHANNEL_LEASE,
        "params": params,
    })
}

/// Collect `channel.input` bytes until the client announces end of input.
async fn collect_input(
    lines: &mut BufReader<ReadHalf<NamedPipeServer>>,
) -> std::io::Result<Vec<u8>> {
    let mut received = Vec::new();
    loop {
        let value = read_request(lines).await?;
        match value["method"].as_str() {
            Some(NOTIFICATION_CHANNEL_INPUT) => {
                let params: ChannelInputParams = serde_json::from_value(value["params"].clone())
                    .unwrap_or_else(|error| panic!("channel.input parameters: {error}"));
                received.extend(
                    params.data.decode().unwrap_or_else(|| {
                        panic!("input data is base64: {}", params.data.as_str())
                    }),
                );
            }
            Some(NOTIFICATION_CHANNEL_INPUT_END) => return Ok(received),
            other => panic!("the client sent {other:?} on the attachment connection: {value}"),
        }
    }
}

/// Read one JSON-RPC line, failing when the connection ends first.
async fn read_request(lines: &mut BufReader<ReadHalf<NamedPipeServer>>) -> std::io::Result<Value> {
    let mut line = String::new();
    if lines.read_line(&mut line).await? == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "the connection ended before a request arrived",
        ));
    }
    serde_json::from_str(line.trim())
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

/// Write one JSON-RPC line and flush it.
async fn write_json(writer: &mut WriteHalf<NamedPipeServer>, value: &Value) -> std::io::Result<()> {
    let mut encoded = value.to_string();
    encoded.push('\n');
    writer.write_all(encoded.as_bytes()).await?;
    writer.flush().await
}

/// The text the independent console client prints.
const PROBE_MARKER: &str = "hand-console-probe";

/// How long the independent probe may take before it is called a hang.
const PROBE_BUDGET: Duration = Duration::from_secs(20);

/// Locate `cmd.exe` through the platform's own system directory.
///
/// The Windows installation directory is not assumed: `SystemRoot` is the platform's
/// answer, and a host without it fails the probe rather than reading a hard-coded path.
fn system_cmd() -> PathBuf {
    let root =
        std::env::var_os("SystemRoot").expect("SystemRoot names the Windows system directory");
    Path::new(&root).join("System32").join("cmd.exe")
}

/// Why the independent console client could not establish usable output.
///
/// This is a diagnostic classification only: no variant permits a skip, and every one
/// makes the Rust test fail with the stage that broke.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ProbeFailure {
    /// The console client process could not be created.
    Creation(String),
    /// The client exited with a status other than zero.
    UnexpectedStatus(u32),
    /// The client exited zero without rendering its marker.
    MissingOutput(String),
    /// The client did not finish inside its budget.
    Timeout,
    /// The probe's own checked teardown failed.
    Cleanup(String),
}

impl ProbeFailure {
    /// A message naming the failed stage, suitable for a test failure.
    fn describe(&self) -> String {
        match self {
            Self::Creation(detail) => {
                format!("the console probe could not be created: {detail}")
            }
            Self::UnexpectedStatus(code) => {
                format!("the console probe exited with unexpected status {code} (0x{code:08X})")
            }
            Self::MissingOutput(rendered) => {
                format!("the console probe exited without rendering its marker: {rendered:?}")
            }
            Self::Timeout => "the console probe did not finish within its budget".to_owned(),
            Self::Cleanup(detail) => {
                format!("the console probe could not be cleaned up: {detail}")
            }
        }
    }
}

/// One completed run of the independent console client.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ProbeRun {
    status: u32,
    rendered: String,
}

/// One row of the probe table: the case name, the run it classifies and the check.
type ProbeCase = (
    &'static str,
    Result<ProbeRun, ProbeFailure>,
    fn(&str, Result<ProbeRun, ProbeFailure>),
);

/// Validate the console probe's outcome.
///
/// This is the one result path `probe_console` uses, so removing a rejection makes the
/// regressions below fail. `Err` is propagated unchanged: a creation, wait or cleanup
/// failure is never converted into a probe success.
fn classify_probe_run(run: Result<ProbeRun, ProbeFailure>) -> Result<String, ProbeFailure> {
    let ProbeRun { status, rendered } = run?;
    if status != 0 {
        return Err(ProbeFailure::UnexpectedStatus(status));
    }
    if !rendered.contains(PROBE_MARKER) {
        return Err(ProbeFailure::MissingOutput(rendered));
    }
    Ok(rendered)
}

/// Run the independent console client and require it to start and render its marker.
///
/// Creation failure, missing output, an unexpected exit status, a timeout or a failed
/// checked teardown is a test failure with the underlying stage named. None of those
/// outcomes is inferred from the application under test, so the check distinguishes a
/// broken console environment from a broken attachment.
fn probe_console() -> Result<String, ProbeFailure> {
    classify_probe_run(run_console_probe())
}

fn run_console_probe() -> Result<ProbeRun, ProbeFailure> {
    let cmd = system_cmd();
    let mut command_line = wide(format!("\"{}\" /d /c echo {PROBE_MARKER}", cmd.display()));
    let mut console = Console::spawn(&mut command_line, None, Registry::default(), PROBE_BUDGET)
        .map_err(|failure| ProbeFailure::Creation(failure.to_string()))?;
    let status = console.wait(PROBE_BUDGET).ok_or(ProbeFailure::Timeout)?;
    let rendered = console.rendered_until(PROBE_MARKER.as_bytes(), Duration::from_secs(2));
    console
        .shutdown()
        .map_err(|error| ProbeFailure::Cleanup(error.to_string()))?;
    Ok(ProbeRun { status, rendered })
}

/// The independent console client starts and shows what it printed.
///
/// It runs `cmd.exe` with no stand-in, no console mode and no environment of ours. A host
/// that cannot create it fails this Rust test; there is no skip path.
#[test]
fn a_pseudo_console_starts_a_client() {
    let rendered = probe_console().unwrap_or_else(|failure| {
        panic!("independent console client check: {}", failure.describe())
    });
    assert!(
        rendered.contains(PROBE_MARKER),
        "the independent console client renders its marker: {rendered:?}"
    );
}

/// A completed run with a zero status and the marker is accepted.
fn a_completed_probe_run_with_the_marker_succeeds(case: &str, run: Result<ProbeRun, ProbeFailure>) {
    let rendered = classify_probe_run(run)
        .unwrap_or_else(|error| panic!("{case}: a completed run is accepted: {error:?}"));
    assert!(
        rendered.contains(PROBE_MARKER),
        "{case}: the marker survives classification: {rendered:?}"
    );
}

/// A creation failure fails the console check without being accepted.
fn a_probe_creation_failure_propagates_and_fails_the_console_check(
    case: &str,
    run: Result<ProbeRun, ProbeFailure>,
) {
    let failure = ProbeFailure::Creation("CreatePseudoConsole failed".to_owned());
    assert_eq!(
        run,
        Err(failure.clone()),
        "{case}: the run carries the creation failure"
    );
    let error = classify_probe_run(Err(failure.clone()))
        .expect_err("a creation failure cannot become probe success");
    assert_eq!(error, failure, "{case}: the failure propagates unchanged");
    assert!(
        error.describe().contains("could not be created"),
        "{case}: the failure names creation: {}",
        error.describe()
    );
}

/// A non-zero client exit fails the check even when the marker was rendered.
fn a_probe_status_failure_is_rejected(case: &str, run: Result<ProbeRun, ProbeFailure>) {
    let code = 0xC000_0142;
    assert_eq!(
        run,
        Err(ProbeFailure::UnexpectedStatus(code)),
        "{case}: the run carries the status"
    );
    let error = classify_probe_run(Ok(ProbeRun {
        status: code,
        rendered: PROBE_MARKER.to_owned(),
    }))
    .expect_err("a non-zero status cannot become probe success");
    assert_eq!(
        error,
        ProbeFailure::UnexpectedStatus(code),
        "{case}: the status is the rejection"
    );
    let message = error.describe();
    assert!(
        message.contains("3221225794") && message.contains("0xC0000142"),
        "{case}: the failure names the status: {message}"
    );
}

/// A zero-status run without the marker is rejected, not accepted as empty output.
fn a_probe_missing_output_failure_is_rejected(case: &str, run: Result<ProbeRun, ProbeFailure>) {
    assert_eq!(
        run,
        Err(ProbeFailure::MissingOutput("no marker here".to_owned())),
        "{case}: the run carries what it rendered"
    );
    let error = classify_probe_run(Ok(ProbeRun {
        status: 0,
        rendered: "no marker here".to_owned(),
    }))
    .expect_err("a run without the marker cannot become probe success");
    assert_eq!(
        error,
        ProbeFailure::MissingOutput("no marker here".to_owned()),
        "{case}: the output is the rejection"
    );
    assert!(
        error.describe().contains("without rendering"),
        "{case}: the failure names missing output: {}",
        error.describe()
    );
}

/// A wait timeout propagates unchanged and fails the console check.
fn a_probe_timeout_failure_propagates_and_fails_the_console_check(
    case: &str,
    run: Result<ProbeRun, ProbeFailure>,
) {
    assert_eq!(
        run,
        Err(ProbeFailure::Timeout),
        "{case}: the run carries the timeout"
    );
    let error = classify_probe_run(Err(ProbeFailure::Timeout))
        .expect_err("a timeout cannot become probe success");
    assert_eq!(
        error,
        ProbeFailure::Timeout,
        "{case}: the timeout propagates"
    );
    assert!(
        error
            .describe()
            .contains("did not finish within its budget"),
        "{case}: the failure names the timeout: {}",
        error.describe()
    );
}

/// Every outcome of the independent console client is classified the one way the
/// probe uses: a completed run with the marker is accepted, and a creation failure,
/// a non-zero status, a missing marker and a timeout each stay a failure naming its
/// own stage.
#[test]
fn every_probe_outcome_is_classified() {
    let cases: [ProbeCase; 5] = [
        (
            "a completed run with the marker",
            Ok(ProbeRun {
                status: 0,
                rendered: format!("{PROBE_MARKER}\r\n"),
            }),
            a_completed_probe_run_with_the_marker_succeeds,
        ),
        (
            "a creation failure",
            Err(ProbeFailure::Creation(
                "CreatePseudoConsole failed".to_owned(),
            )),
            a_probe_creation_failure_propagates_and_fails_the_console_check,
        ),
        (
            "a non-zero status",
            Err(ProbeFailure::UnexpectedStatus(0xC000_0142)),
            a_probe_status_failure_is_rejected,
        ),
        (
            "a run without the marker",
            Err(ProbeFailure::MissingOutput("no marker here".to_owned())),
            a_probe_missing_output_failure_is_rejected,
        ),
        (
            "a timeout",
            Err(ProbeFailure::Timeout),
            a_probe_timeout_failure_propagates_and_fails_the_console_check,
        ),
    ];
    for (case, run, check) in cases {
        check(case, run);
    }
}

/// A console attachment carries what the console client typed, byte for byte, ends on
/// the exit sequence with status `0`, and finishes the delivery the daemon already
/// issued.
///
/// Each case owns one state directory, one pseudo console and their checked cleanup,
/// so a merged test still tears each one down before the next begins.
#[test]
fn a_console_attachment_carries_typed_bytes_and_finishes_its_delivery() {
    // The typed bytes reach the channel unchanged, and the exit sequence ends the
    // attachment cleanly.
    {
        let case = "the typed bytes";
        let state = State::new("typed");
        let endpoint = Endpoint::resolve().expect("the endpoint of the daemon slot");
        let pipe_name = endpoint.socket_path().to_string_lossy().into_owned();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime for the stand-in");
        // Both instances exist before the CLI starts: its probe must find a daemon rather
        // than spawn one.
        let (probe, attach) = {
            let _entered = runtime.enter();
            let probe = ServerOptions::new()
                .first_pipe_instance(true)
                .create(&pipe_name)
                .expect("the first pipe instance");
            let attach = ServerOptions::new()
                .create(&pipe_name)
                .expect("the second pipe instance");
            (probe, attach)
        };

        let mut command_line = wide(format!(
            "\"{}\" channel attach serial:0",
            env!("CARGO_BIN_EXE_hand")
        ));
        let child_environment = environment();
        let mut console = Console::spawn(
            &mut command_line,
            Some(&child_environment),
            state.life.owners.clone(),
            DEADLINE,
        )
        .unwrap_or_else(|failure| panic!("{case}: the console client is created: {failure}"));

        let started = Instant::now();
        let collected = runtime.block_on({
            let console = &console;
            async move {
                let deadline = tokio::time::Instant::from_std(console.execution);
                let served = async move {
                    answer_probe(probe).await?;
                    let (mut lines, _writing) = accept_attachment(attach).await?;
                    // The acknowledgement is out, so the attachment is taking the console
                    // raw: what is typed from here is read as bytes, not as a line.
                    tokio::time::sleep(SETTLE).await;
                    console.type_bytes(TYPED);
                    console.type_bytes(EXIT);
                    collect_input(&mut lines).await
                };
                tokio::time::timeout_at(deadline, served).await
            }
        });

        let status = console.wait(DEADLINE);
        let elapsed = started.elapsed();
        let rendered = String::from_utf8_lossy(&console.rendered()).into_owned();
        let received = match collected {
            Ok(Ok(received)) => received,
            Ok(Err(error)) => {
                panic!("{case}: the stand-in failed: {error}; console rendered: {rendered}")
            }
            Err(_) => {
                panic!(
                    "{case}: the stand-in did not finish within {DEADLINE:?}; console rendered: {rendered}"
                )
            }
        };

        assert_eq!(
            received, EXPECTED,
            "{case}: the channel received the typed bytes, not the escape prefix; console rendered: {rendered}"
        );
        assert_eq!(
            status,
            Some(0),
            "{case}: the exit sequence ends the attachment cleanly; console rendered: {rendered}"
        );
        assert!(
            elapsed < DEADLINE,
            "{case}: the console attachment ends by itself: {elapsed:?}"
        );
        common::end_stand_in(runtime);
        console.shutdown().expect("checked console cleanup");
        state.shutdown().expect("checked console state cleanup");
    }

    // The escape exit finishes the delivery the daemon already issued: bytes the
    // stand-in sent before `Ctrl-A Ctrl-C` was typed reach the client's output, and the
    // child exits `0`.
    {
        let case = "a delivery the daemon already issued";
        let state = State::new("delivery");
        let endpoint = Endpoint::resolve().expect("the endpoint of the daemon slot");
        let pipe_name = endpoint.socket_path().to_string_lossy().into_owned();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime for the stand-in");
        // Both instances exist before the CLI starts: its probe must find a daemon rather
        // than spawn one.
        let (probe, attach) = {
            let _entered = runtime.enter();
            let probe = ServerOptions::new()
                .first_pipe_instance(true)
                .create(&pipe_name)
                .expect("the first pipe instance");
            let attach = ServerOptions::new()
                .create(&pipe_name)
                .expect("the second pipe instance");
            (probe, attach)
        };

        let mut command_line = wide(format!(
            "\"{}\" channel attach serial:0",
            env!("CARGO_BIN_EXE_hand")
        ));
        let child_environment = environment();
        let mut console = Console::spawn(
            &mut command_line,
            Some(&child_environment),
            state.life.owners.clone(),
            DEADLINE,
        )
        .unwrap_or_else(|failure| panic!("{case}: the console client is created: {failure}"));

        let started = Instant::now();
        let collected = runtime.block_on({
            let console = &console;
            async move {
                let deadline = tokio::time::Instant::from_std(console.execution);
                let served = async move {
                    answer_probe(probe).await?;
                    let (mut lines, mut writing) = accept_attachment(attach).await?;
                    tokio::time::sleep(SETTLE).await;
                    // The daemon issues a delivery the client has not answered yet, and the
                    // user leaves without waiting for it. The write is flushed before the
                    // keys are typed, so the delivery is already on its way.
                    write_json(&mut writing, &data_notification(DELIVERED)).await?;
                    console.type_bytes(EXIT);
                    let received = collect_input(&mut lines).await?;
                    // The announcement is in, so the stand-in closes the way the daemon does
                    // once its drain is empty.
                    drop(lines);
                    drop(writing);
                    Ok::<_, std::io::Error>(received)
                };
                tokio::time::timeout_at(deadline, served).await
            }
        });

        let status = console.wait(DEADLINE);
        let elapsed = started.elapsed();
        let rendered = String::from_utf8_lossy(&console.rendered()).into_owned();
        let received = match collected {
            Ok(Ok(received)) => received,
            Ok(Err(error)) => {
                panic!("{case}: the stand-in failed: {error}; console rendered: {rendered}")
            }
            Err(_) => {
                panic!(
                    "{case}: the stand-in did not finish within {DEADLINE:?}; console rendered: {rendered}"
                )
            }
        };

        assert!(
            received.is_empty(),
            "{case}: the exit sequence sends no input of its own: {received:?}; console rendered: {rendered}"
        );
        let delivered_text = String::from_utf8_lossy(DELIVERED).into_owned();
        assert!(
            rendered.contains(&delivered_text),
            "{case}: the delivery reaches the client's output before it exits; console rendered: {rendered}"
        );
        assert_eq!(
            status,
            Some(0),
            "{case}: the exit sequence ends the attachment cleanly; console rendered: {rendered}"
        );
        assert!(
            elapsed < DEADLINE,
            "{case}: the console attachment ends by itself: {elapsed:?}"
        );
        common::end_stand_in(runtime);
        console.shutdown().expect("checked console cleanup");
        state.shutdown().expect("checked console state cleanup");
    }

    {
        let case = "the exit sequence during a pause";
        let state = State::new("pause");
        let endpoint = Endpoint::resolve().expect("the endpoint of the daemon slot");
        let pipe_name = endpoint.socket_path().to_string_lossy().into_owned();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime for the stand-in");
        let (probe, attach) = {
            let _entered = runtime.enter();
            let probe = ServerOptions::new()
                .first_pipe_instance(true)
                .create(&pipe_name)
                .expect("the first pipe instance");
            let attach = ServerOptions::new()
                .create(&pipe_name)
                .expect("the second pipe instance");
            (probe, attach)
        };

        let mut command_line = wide(format!(
            "\"{}\" channel attach serial:0",
            env!("CARGO_BIN_EXE_hand")
        ));
        let child_environment = environment();
        let mut console = Console::spawn(
            &mut command_line,
            Some(&child_environment),
            state.life.owners.clone(),
            DEADLINE,
        )
        .unwrap_or_else(|failure| panic!("{case}: the console client is created: {failure}"));

        let started = Instant::now();
        let collected = runtime.block_on({
            let console = &console;
            async move {
                let deadline = tokio::time::Instant::from_std(console.execution);
                let served = async move {
                    answer_probe(probe).await?;
                    let (mut lines, mut writing) = accept_attachment(attach).await?;
                    write_json(&mut writing, &lease_notification("lent", Some("download"))).await?;
                    tokio::time::sleep(SETTLE).await;
                    console.type_bytes(EXIT);
                    let received = collect_input(&mut lines).await?;
                    drop(lines);
                    drop(writing);
                    Ok::<_, std::io::Error>(received)
                };
                tokio::time::timeout_at(deadline, served).await
            }
        });

        let status = console.wait(DEADLINE);
        let elapsed = started.elapsed();
        let rendered = String::from_utf8_lossy(&console.rendered()).into_owned();
        let received = match collected {
            Ok(Ok(received)) => received,
            Ok(Err(error)) => {
                panic!("{case}: the stand-in failed: {error}; console rendered: {rendered}")
            }
            Err(_) => {
                panic!(
                    "{case}: the stand-in did not finish within {DEADLINE:?}; console rendered: {rendered}"
                )
            }
        };

        assert!(
            received.is_empty(),
            "{case}: the escape during a pause sends no input: {received:?}; console rendered: {rendered}"
        );
        assert!(
            rendered.contains(
                "serial:0 lent to download; waiting for the lease to end (Ctrl-A Ctrl-C detaches)"
            ),
            "{case}: the pause is rendered as progress; console rendered: {rendered}"
        );
        assert_eq!(
            status,
            Some(0),
            "{case}: the exit sequence ends a paused attachment cleanly; console rendered: {rendered}"
        );
        assert!(
            elapsed < DEADLINE,
            "{case}: the console attachment ends by itself: {elapsed:?}"
        );
        common::end_stand_in(runtime);
        console.shutdown().expect("checked console cleanup");
        state.shutdown().expect("checked console state cleanup");
    }
}
