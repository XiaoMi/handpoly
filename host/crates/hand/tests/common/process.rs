//! Absolute-budget commands over one directly created child and its captured IO.

use std::ffi::OsStr;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{
    Child as StdChild, ChildStderr, ChildStdout, Command as StdCommand, ExitStatus, Output, Stdio,
};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, Weak};
use std::thread;
use std::time::{Duration, Instant};

pub const EXECUTION: Duration = Duration::from_secs(30);
pub const CAPTURE: Duration = Duration::from_secs(2);
pub const CLEANUP: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(5);

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
pub fn lock_until<T>(value: &Mutex<T>, deadline: Instant) -> io::Result<MutexGuard<'_, T>> {
    loop {
        match value.try_lock() {
            Ok(guard) => return Ok(guard),
            Err(std::sync::TryLockError::Poisoned(error)) => return Ok(error.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => {
                check(deadline)?;
                pause(deadline);
            }
        }
    }
}
fn timeout(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, message.into())
}
fn check(deadline: Instant) -> io::Result<()> {
    if Instant::now() >= deadline {
        Err(timeout("absolute process deadline exhausted"))
    } else {
        Ok(())
    }
}
fn pause(deadline: Instant) {
    thread::sleep(POLL.min(deadline.saturating_duration_since(Instant::now())));
}

/// Reserve cleanup inside, never after, the enclosing attempt's finite budget.
pub fn cleanup_reserve(attempt: Duration) -> Duration {
    CLEANUP.min(attempt / 4)
}

type Owner = Arc<Mutex<Owned>>;
type Resource = Box<dyn FnMut(Instant) -> io::Result<()> + Send>;
type Resources = Arc<Mutex<Vec<Arc<Mutex<Resource>>>>>;

#[derive(Clone, Default)]
pub struct Registry(
    Arc<Mutex<Vec<Owner>>>,
    Arc<Mutex<Option<PathBuf>>>,
    Resources,
);
impl Registry {
    pub fn with_artifacts(root: &Path) -> Self {
        let registry = Self::default();
        *lock(&registry.1) = Some(root.to_owned());
        registry
    }
    /// Retain non-command resources until their bounded cleanup succeeds.
    /// Callbacks must use readiness/completion polling and respect their deadline;
    /// a blocking OS close belongs on a retained worker, not in the callback.
    pub fn register(&self, cleanup: impl FnMut(Instant) -> io::Result<()> + Send + 'static) {
        lock(&self.2).push(Arc::new(Mutex::new(Box::new(cleanup))));
    }
    /// Checked cleanup leaves failed owners in the registry for a later retry.
    pub fn shutdown(&self, deadline: Instant) -> io::Result<()> {
        let owners = lock_until(&self.0, deadline)?.clone();
        for owner in owners {
            lock_until(&owner, deadline)?.cleanup(deadline)?;
        }
        // Stopping a listener also stops registration. Visit its late accepted
        // connections after that stop instead of silently missing a snapshot race.
        let mut index = 0;
        loop {
            let resource = lock_until(&self.2, deadline)?.get(index).cloned();
            let Some(resource) = resource else { break };
            lock_until(&resource, deadline)?(deadline)?;
            index += 1;
        }
        Ok(())
    }
    /// Preserve failed emergency ownership even when the test scope unwinds.
    pub fn emergency_failure(&self, error: &io::Error) {
        static FAILED: Mutex<Vec<Registry>> = Mutex::new(Vec::new());
        if let Ok(mut failed) = FAILED.try_lock() {
            failed.push(self.clone());
        } else {
            // A failed Drop must not block on bookkeeping or dispose live owners.
            std::mem::forget(self.clone());
        }
        let root = self.1.try_lock().ok().and_then(|root| root.clone());
        // An ordinary diagnostic, not an externally parsed acceptance marker: the
        // owning test fails through its checked shutdown result instead.
        let text = format!("cleanup failed: root={root:?} error={error}");
        let (completed, completion) = mpsc::channel();
        let handle = thread::spawn(move || {
            if let Some(root) = root {
                let _ = std::fs::write(root.join("resource-failure.txt"), &text);
            }
            eprintln!("{text}");
            let _ = completed.send(());
        });
        let resource = super::threads::ThreadResource::retain(self, handle, completion, || {});
        let _ = resource.shutdown_until(Instant::now() + Duration::from_millis(50));
        resource.into_registry();
    }
    pub fn resource_count(&self, deadline: Instant) -> io::Result<usize> {
        Ok(lock_until(&self.2, deadline)?.len())
    }
    pub fn retained_instances(&self, deadline: Instant) -> io::Result<Vec<u32>> {
        let owners = lock_until(&self.0, deadline)?.clone();
        let mut result = Vec::new();
        for owner in owners {
            result.push(lock_until(&owner, deadline)?.child.id());
        }
        Ok(result)
    }
    pub fn live_roots(&self) -> io::Result<usize> {
        self.live_roots_until(Instant::now() + EXECUTION)
    }
    pub fn live_roots_until(&self, deadline: Instant) -> io::Result<usize> {
        self.live(deadline, |_| true)
    }
    /// Live children this registry created as the sandbox's daemon.
    pub fn live_daemon_roots(&self, deadline: Instant) -> io::Result<usize> {
        self.live(deadline, |owner| owner.daemon)
    }
    fn live(&self, deadline: Instant, accept: impl Fn(&Owned) -> bool) -> io::Result<usize> {
        let owners = lock_until(&self.0, deadline)?.clone();
        let mut count = 0;
        for owner in owners {
            let mut owner = lock_until(&owner, deadline)?;
            if owner.child.try_wait()?.is_none() && accept(&owner) {
                count += 1;
            }
        }
        Ok(count)
    }
    pub fn root_exit_codes(&self) -> io::Result<Vec<Option<i32>>> {
        let owners = lock(&self.0).clone();
        owners
            .iter()
            .map(|owner| {
                lock(owner)
                    .child
                    .try_wait()
                    .map(|status| status.and_then(|status| status.code()))
            })
            .collect()
    }
    pub fn diagnostics(&self) -> String {
        let Ok(owners) = self.0.try_lock() else {
            return "registry busy; ownership retained".into();
        };
        owners
            .iter()
            .map(|owner| {
                let Ok(owner) = owner.try_lock() else {
                    return "process owner busy; retained".into();
                };
                format!(
                    "root={} command={:?} stdout={:?} stderr={:?}",
                    owner.child.id(),
                    owner.description,
                    String::from_utf8_lossy(&lock(&owner.out).bytes),
                    String::from_utf8_lossy(&lock(&owner.err).bytes)
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

enum Pipe {
    Out(ChildStdout),
    Err(ChildStderr),
}
struct Stream {
    pipe: Option<Pipe>,
    bytes: Vec<u8>,
    eof: bool,
}
impl Stream {
    fn new(pipe: Option<Pipe>) -> Arc<Mutex<Self>> {
        Arc::new(Mutex::new(Self {
            eof: pipe.is_none(),
            pipe,
            bytes: Vec::new(),
        }))
    }
    fn poll(&mut self) -> io::Result<()> {
        let mut bytes = [0; 4096];
        let read = match self.pipe.as_mut() {
            Some(Pipe::Out(pipe)) => hand_test_support::capture::read_available(pipe, &mut bytes)?,
            Some(Pipe::Err(pipe)) => hand_test_support::capture::read_available(pipe, &mut bytes)?,
            None => return Ok(()),
        };
        match read {
            Some(0) => {
                self.pipe.take();
                self.eof = true;
            }
            Some(count) => self.bytes.extend_from_slice(&bytes[..count]),
            None => {}
        }
        Ok(())
    }
}

/// A sole pipe reader whose Read calls share the command's execution deadline.
pub struct Reader {
    stream: Arc<Mutex<Stream>>,
    owner: Weak<Mutex<Owned>>,
    position: usize,
}
impl Read for Reader {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        loop {
            let owner = self
                .owner
                .upgrade()
                .ok_or_else(|| io::Error::other("capture owner released"))?;
            let mut owner = lock(&owner);
            let deadline = owner.capture.unwrap_or(owner.execution);
            check(deadline)?;
            owner.poll()?;
            let deadline = owner.capture.unwrap_or(owner.execution);
            check(deadline)?;
            drop(owner);
            let mut stream = lock(&self.stream);
            stream.poll()?;
            let count = bytes
                .len()
                .min(stream.bytes.len().saturating_sub(self.position));
            if count != 0 {
                bytes[..count].copy_from_slice(&stream.bytes[self.position..self.position + count]);
                self.position += count;
                return Ok(count);
            }
            if stream.eof {
                return Ok(0);
            }
            drop(stream);
            pause(deadline);
        }
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        // Explicitly dropping a taken stdout must preserve the broken-pipe test.
        let mut stream = lock(&self.stream);
        stream.pipe.take();
        stream.eof = true;
    }
}

enum Input {
    Bytes(Vec<u8>, mpsc::Sender<io::Result<usize>>),
    Close,
}
struct InputState {
    sender: Option<mpsc::Sender<Input>>,
    worker: Option<thread::JoinHandle<()>>,
}
impl InputState {
    fn close(&mut self) {
        if let Some(sender) = self.sender.take() {
            let _ = sender.send(Input::Close);
        }
    }
    fn finish(&mut self, deadline: Instant) -> io::Result<()> {
        self.close();
        while self
            .worker
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
        {
            check(deadline)?;
            pause(deadline);
        }
        // No join: the worker has returned and dropped its stdin. If it is still
        // blocked, retain its handle/state and report bounded failure above.
        self.worker.take();
        Ok(())
    }
}
/// A retained stdin writer; blocked writes return a bounded error, not a hung test.
pub struct Writer {
    input: Arc<Mutex<InputState>>,
    deadline: Instant,
}
impl Writer {
    pub fn from_pipe<W: Write + Send + 'static>(mut stdin: W, deadline: Instant) -> Self {
        let (sender, receiver) = mpsc::channel();
        let worker = thread::spawn(move || {
            while let Ok(message) = receiver.recv() {
                match message {
                    Input::Bytes(bytes, answer) => {
                        let result = stdin.write_all(&bytes).map(|()| bytes.len());
                        let _ = answer.send(result);
                    }
                    Input::Close => break,
                }
            }
            drop(stdin);
        });
        Self {
            input: Arc::new(Mutex::new(InputState {
                sender: Some(sender),
                worker: Some(worker),
            })),
            deadline,
        }
    }
    pub fn owned_by(self, registry: &Registry) -> Self {
        let retained = Arc::clone(&self.input);
        registry.register(move |deadline| lock_until(&retained, deadline)?.finish(deadline));
        self
    }
    pub fn finish_until(&mut self, deadline: Instant) -> io::Result<()> {
        lock_until(&self.input, deadline)?.finish(deadline)
    }
}
impl Write for Writer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        check(self.deadline)?;
        let (answer, replied) = mpsc::channel();
        let sender = lock(&self.input)
            .sender
            .clone()
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "stdin closed"))?;
        sender
            .send(Input::Bytes(bytes.to_vec(), answer))
            .map_err(io::Error::other)?;
        replied
            .recv_timeout(self.deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| timeout("stdin writer deadline exhausted"))?
    }
    fn flush(&mut self) -> io::Result<()> {
        check(self.deadline)
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        lock(&self.input).close();
    }
}

struct Owned {
    child: StdChild,
    daemon: bool,
    out: Arc<Mutex<Stream>>,
    err: Arc<Mutex<Stream>>,
    input: Option<Arc<Mutex<InputState>>>,
    execution: Instant,
    total: Instant,
    capture: Option<Instant>,
    status: Option<ExitStatus>,
    forced: bool,
    expired: bool,
    cleaned: bool,
    complete: bool,
    description: String,
    artifacts: Option<PathBuf>,
}
impl Owned {
    fn record_error(&self, error: &io::Error) {
        if let Some(root) = &self.artifacts {
            let text = format!(
                "{error}\nstdout={:?}\nstderr={:?}",
                String::from_utf8_lossy(&lock(&self.out).bytes),
                String::from_utf8_lossy(&lock(&self.err).bytes)
            );
            let _ = std::fs::write(
                root.join(format!("command-failure-{}.txt", self.child.id())),
                text,
            );
        }
    }
    fn poll(&mut self) -> io::Result<()> {
        lock(&self.out).poll()?;
        lock(&self.err).poll()?;
        if self.status.is_none() {
            self.status = self.child.try_wait()?;
            if self.status.is_some() {
                self.capture = Some(self.execution.min(Instant::now() + CAPTURE));
            }
        }
        Ok(())
    }
    fn cleanup(&mut self, deadline: Instant) -> io::Result<()> {
        if self.cleaned {
            return Ok(());
        }
        check(deadline)?;
        self.stop_direct_child(deadline)?;
        if let Some(input) = &self.input {
            lock(input).close();
        }
        self.collect_available(deadline)?;
        self.close_readers();
        if let Some(input) = &self.input {
            lock(input).finish(deadline)?;
        }
        self.cleaned = true;
        Ok(())
    }
    fn stop_direct_child(&mut self, deadline: Instant) -> io::Result<()> {
        if self.status.is_none() {
            self.status = self.child.try_wait()?;
        }
        if self.status.is_none() {
            self.forced = true;
            if let Err(error) = self.child.kill() {
                if self.child.try_wait()?.is_none() {
                    return Err(error);
                }
            }
        }
        while self.status.is_none() {
            check(deadline)?;
            self.poll()?;
            if self.status.is_none() {
                pause(deadline);
            }
        }
        Ok(())
    }
    fn collect_available(&mut self, deadline: Instant) -> io::Result<()> {
        loop {
            check(deadline)?;
            let before = lock(&self.out).bytes.len() + lock(&self.err).bytes.len();
            self.poll()?;
            let after = lock(&self.out).bytes.len() + lock(&self.err).bytes.len();
            if after == before {
                return Ok(());
            }
        }
    }
    fn close_readers(&self) {
        for stream in [&self.out, &self.err] {
            let mut stream = lock(stream);
            stream.pipe.take();
            stream.eof = true;
        }
    }
    fn finish(&mut self, allow_forced: bool) -> io::Result<Output> {
        loop {
            let deadline = self.capture.unwrap_or(self.execution);
            if Instant::now() >= deadline {
                self.expired = true;
                let cleanup = self.cleanup(self.total);
                return Err(timeout(format!("command/capture timed out; cleanup={cleanup:?}; partial stdout={:?}; partial stderr={:?}",
                    String::from_utf8_lossy(&lock(&self.out).bytes), String::from_utf8_lossy(&lock(&self.err).bytes))));
            }
            if let Err(error) = self.poll() {
                if error.kind() == io::ErrorKind::TimedOut {
                    self.expired = true;
                }
                let cleanup = self.cleanup(self.total);
                return Err(io::Error::new(
                    error.kind(),
                    format!("process observation failed: {error}; cleanup={cleanup:?}; partial stdout={:?}; partial stderr={:?}",
                        String::from_utf8_lossy(&lock(&self.out).bytes), String::from_utf8_lossy(&lock(&self.err).bytes)),
                ));
            }
            if let Some(status) = self.status {
                if lock(&self.out).eof && lock(&self.err).eof {
                    if let Some(input) = &self.input {
                        lock(input).finish(self.total)?;
                    }
                    if self.expired || (self.forced && !allow_forced) {
                        return Err(io::Error::new(
                            io::ErrorKind::Interrupted,
                            "forced command is not completed Output",
                        ));
                    }
                    self.complete = true;
                    return Ok(Output {
                        status,
                        stdout: lock(&self.out).bytes.clone(),
                        stderr: lock(&self.err).bytes.clone(),
                    });
                }
            }
            pause(deadline);
        }
    }
}

/// A child remains registered after attempt failure or starter exit.
pub struct Child {
    owner: Arc<Mutex<Owned>>,
    pub stdin: Option<Writer>,
    pub stdout: Option<Reader>,
    pub stderr: Option<Reader>,
}
impl Child {
    pub fn id(&self) -> u32 {
        lock(&self.owner).child.id()
    }
    pub fn execution_deadline(&self) -> Instant {
        lock(&self.owner).execution
    }
    pub fn partial_capture(&self) -> io::Result<(Vec<u8>, Vec<u8>)> {
        let owner = self
            .owner
            .try_lock()
            .map_err(|_| io::Error::other("capture owner busy"))?;
        let out = owner
            .out
            .try_lock()
            .map_err(|_| io::Error::other("stdout capture busy"))?
            .bytes
            .clone();
        let err = owner
            .err
            .try_lock()
            .map_err(|_| io::Error::other("stderr capture busy"))?
            .bytes
            .clone();
        Ok((out, err))
    }
    #[cfg(unix)]
    pub fn signal(&mut self, signal: nix::sys::signal::Signal) -> io::Result<()> {
        let mut owner = lock(&self.owner);
        if owner.child.try_wait()?.is_some() {
            return Err(io::Error::other("direct child already exited"));
        }
        // A still-unreaped direct child pins this PID even if it exits between
        // try_wait and kill; diagnostic/log PIDs never enter this path.
        let pid = i32::try_from(owner.child.id()).map_err(io::Error::other)?;
        nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), signal).map_err(io::Error::other)
    }
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let mut owner = lock(&self.owner);
        owner.poll()?;
        Ok(owner.status)
    }
    /// Explicit force-stop status is diagnostic; it cannot become normal Output.
    pub fn kill(&mut self) -> io::Result<()> {
        let mut owner = lock(&self.owner);
        owner.forced = true;
        let deadline = owner.total;
        owner.cleanup(deadline)
    }
    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        lock(&self.owner).finish(true).map(|output| output.status)
    }
    pub fn wait_until(&mut self, deadline: Instant) -> io::Result<ExitStatus> {
        self.enclose(deadline);
        self.wait()
    }
    fn enclose(&mut self, deadline: Instant) {
        let mut owner = lock(&self.owner);
        owner.total = owner.total.min(deadline);
        let remaining = owner.total.saturating_duration_since(Instant::now());
        owner.execution = owner
            .execution
            .min(owner.total - cleanup_reserve(remaining));
        let execution = owner.execution;
        if let Some(capture) = &mut owner.capture {
            *capture = (*capture).min(execution);
        }
    }
    pub fn inject_cleanup_exhaustion(&mut self) {
        let mut owner = lock(&self.owner);
        owner.execution = Instant::now();
        owner.total = owner.execution;
    }
    pub fn wait_with_output(mut self) -> io::Result<Output> {
        self.stdin.take();
        let mut owner = lock(&self.owner);
        let result = owner.finish(false);
        if let Err(error) = &result {
            owner.record_error(error);
        }
        result
    }
    pub fn output_until(mut self, deadline: Instant) -> io::Result<Output> {
        self.enclose(deadline);
        self.stdin.take();
        lock(&self.owner).finish(false)
    }
    pub fn incremental_stdout(&mut self) -> io::Result<Vec<u8>> {
        let mut owner = lock(&self.owner);
        owner.poll()?;
        let bytes = lock(&owner.out).bytes.clone();
        Ok(bytes)
    }
    pub fn wait_stdout(&mut self, marker: &[u8], deadline: Instant) -> io::Result<Vec<u8>> {
        loop {
            check(deadline)?;
            let bytes = self.incremental_stdout()?;
            if bytes.windows(marker.len()).any(|bytes| bytes == marker) {
                return Ok(bytes);
            }
            let owner = lock(&self.owner);
            if owner.status.is_some() && lock(&owner.out).eof {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!(
                        "latch absent after direct exit: stdout={:?} stderr={:?}",
                        String::from_utf8_lossy(&bytes),
                        String::from_utf8_lossy(&lock(&owner.err).bytes)
                    ),
                ));
            }
            drop(owner);
            pause(deadline);
        }
    }
}

/// Command construction ergonomics without assert_cmd's blocking capture joins.
pub struct Command {
    command: StdCommand,
    registry: Registry,
    enclosing: Option<Instant>,
    budget: Duration,
    input: Option<Vec<u8>>,
    daemon: bool,
}
impl Command {
    pub fn new(program: impl AsRef<OsStr>) -> Self {
        let mut command = StdCommand::new(program);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Self {
            command,
            registry: Registry::default(),
            enclosing: None,
            budget: EXECUTION,
            input: None,
            daemon: false,
        }
    }
    /// Mark this directly created child as the sandbox daemon teardown may force-stop.
    pub fn daemon(&mut self) -> &mut Self {
        self.daemon = true;
        self
    }
    pub fn owned_by(&mut self, registry: Registry) -> &mut Self {
        self.registry = registry;
        self
    }
    pub fn registry(&self) -> Registry {
        self.registry.clone()
    }
    pub fn args<I, S>(&mut self, args: I) -> &mut Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.command.args(args);
        self
    }
    pub fn arg(&mut self, arg: impl AsRef<OsStr>) -> &mut Self {
        self.command.arg(arg);
        self
    }
    pub fn env(&mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> &mut Self {
        self.command.env(key, value);
        self
    }
    pub fn env_remove(&mut self, key: impl AsRef<OsStr>) -> &mut Self {
        self.command.env_remove(key);
        self
    }
    pub fn current_dir(&mut self, path: impl AsRef<Path>) -> &mut Self {
        self.command.current_dir(path);
        self
    }
    pub fn stdin(&mut self, stdin: impl Into<Stdio>) -> &mut Self {
        self.command.stdin(stdin);
        self
    }
    pub fn stdout(&mut self, stdout: impl Into<Stdio>) -> &mut Self {
        self.command.stdout(stdout);
        self
    }
    pub fn stderr(&mut self, stderr: impl Into<Stdio>) -> &mut Self {
        self.command.stderr(stderr);
        self
    }
    pub fn write_stdin(&mut self, input: impl Into<Vec<u8>>) -> &mut Self {
        self.input = Some(input.into());
        self.command.stdin(Stdio::piped());
        self
    }
    pub fn budget(&mut self, budget: Duration) -> &mut Self {
        assert!(!budget.is_zero());
        self.budget = budget;
        self
    }
    pub fn deadline(&mut self, deadline: Instant) -> &mut Self {
        self.enclosing = Some(deadline);
        self
    }
    pub fn spawn(&mut self) -> io::Result<Child> {
        let start = Instant::now();
        let total = self
            .enclosing
            .map_or(start + self.budget + CLEANUP, |outer| {
                outer.min(start + self.budget + CLEANUP)
            });
        let execution = if self.enclosing.is_some() {
            (total - cleanup_reserve(total.saturating_duration_since(start)))
                .min(start + self.budget)
        } else {
            start + self.budget
        };
        check(execution)?;
        let mut child = self.command.spawn()?;
        let out = Stream::new(child.stdout.take().map(Pipe::Out));
        let err = Stream::new(child.stderr.take().map(Pipe::Err));
        let stdin = child
            .stdin
            .take()
            .map(|stdin| Writer::from_pipe(stdin, execution));
        let owner = Arc::new(Mutex::new(Owned {
            child,
            daemon: self.daemon,
            out: Arc::clone(&out),
            err: Arc::clone(&err),
            input: stdin.as_ref().map(|writer| Arc::clone(&writer.input)),
            execution,
            total,
            capture: None,
            status: None,
            forced: false,
            expired: false,
            cleaned: false,
            complete: false,
            description: format!("{:?}", self.command),
            artifacts: lock(&self.registry.1).clone(),
        }));
        lock(&self.registry.0).push(Arc::clone(&owner));
        let mut child = Child {
            stdin,
            stdout: (!lock(&out).eof).then(|| Reader {
                stream: Arc::clone(&out),
                owner: Arc::downgrade(&owner),
                position: 0,
            }),
            stderr: (!lock(&err).eof).then(|| Reader {
                stream: Arc::clone(&err),
                owner: Arc::downgrade(&owner),
                position: 0,
            }),
            owner,
        };
        if let Some(input) = &self.input {
            if let Some(stdin) = &mut child.stdin {
                stdin.write_all(input)?;
            }
        }
        Ok(child)
    }
    pub fn output(&mut self) -> io::Result<Output> {
        self.spawn()?.wait_with_output()
    }
    pub fn status(&mut self) -> io::Result<ExitStatus> {
        self.output().map(|output| output.status)
    }
}
