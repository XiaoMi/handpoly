//! The Windows daemon lifecycle from the outside: what a `daemon start` hands to
//! the process it spawns, what a failed start leaves behind, and what this
//! directory records about the daemon it holds.
//!
//! Every test drives the real binary in its own process, because the property under
//! test is a property of a process boundary: which handles cross it, whether the
//! child it started is gone afterwards, and what another process can read while
//! the daemon holds its lock.

#![cfg(windows)]

use std::io::{BufReader, Read};

mod common;
use common::Command;
use std::path::PathBuf;
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};

use hand_daemon::Endpoint;

/// One row of a check table: the case name and the assertions it applies.
type Check = (&'static str, fn(&str));

/// How long one stand-in exchange may take before the test calls it a hang.
const DEADLINE: Duration = Duration::from_secs(20);

/// The binary under test, built by cargo for this integration test.
fn hand() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hand"))
}

/// A scratch root that removes itself, driving this user's one real daemon slot: the
/// daemon this test starts is the slot's daemon, and it is stopped again
/// afterwards.
struct State {
    life: common::lifecycle::Lifecycle,
}

impl State {
    fn new(name: &str) -> Self {
        let path = common::scratch_root(&format!("windows-daemon-{name}"));
        let lock = hand_daemon::lock_path().expect("the daemon lock path");
        let life = common::lifecycle::Lifecycle::new(path, lock);
        let mut stop = hand();
        stop.args(["daemon", "stop", "--json"]);
        let (guard, fresh) = life.take_slot();
        if fresh {
            common::lifecycle::takeover_stop(&mut stop);
        }
        life.hold_slot(guard);
        Self { life }
    }

    /// Point `command` at this test's working directory and nothing else.
    fn apply(&self, command: &mut Command) {
        command.owned_by(self.life.owners.clone());
    }

    /// Where the daemon's own files live, exactly as `hand_daemon::log` puts them.
    fn daemon_dir(&self) -> PathBuf {
        hand_daemon::state_dir().expect("the daemon state directory")
    }
}

impl State {
    fn shutdown(&self) -> std::io::Result<()> {
        self.life.shutdown(self.daemon_stop(), self.daemon_status())
    }

    fn daemon_stop(&self) -> Command {
        let mut command = hand();
        self.apply(&mut command);
        command.args(["daemon", "stop", "--json"]);
        command
    }

    fn daemon_status(&self) -> Command {
        let mut command = hand();
        self.apply(&mut command);
        command.args(["daemon", "status", "--json"]);
        command
    }
}

fn run(state: &State, args: &[&str]) -> Output {
    run_with(|command| state.apply(command), args)
}

/// Run one `hand` command with the caller's environment, and collect its output.
fn run_with(configure: impl Fn(&mut Command), args: &[&str]) -> Output {
    let mut command = hand();
    command.args(args);
    configure(&mut command);
    command.output().expect("the hand binary runs")
}

/// The error object a failed command writes to stderr.
fn reported(output: &Output) -> serde_json::Value {
    serde_json::from_slice(&output.stderr).unwrap_or_else(|error| {
        panic!(
            "a failure is one JSON object on stderr ({error}): {}",
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

/// Holds an endpoint's only instance, connected, for as long as it lives.
///
/// The pipe name exists and no instance is free, so every connect meets
/// `ERROR_PIPE_BUSY` - the state a daemon interleaving its own instances looks
/// like from outside, made permanent.
struct Busy {
    // Declared before the runtime so the resources die first, while the driver
    // that registered them is still alive.
    _instance: tokio::net::windows::named_pipe::NamedPipeServer,
    _occupant: tokio::net::windows::named_pipe::NamedPipeClient,
    _runtime: tokio::runtime::Runtime,
}

impl Busy {
    fn hold(name: &str) -> Self {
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
        // Completed, not merely created: an instance with no client would accept
        // the next connect instead of making it wait.
        runtime
            .block_on(async { tokio::time::timeout(DEADLINE, instance.connect()).await })
            .expect("bounded busy-instance connection")
            .expect("the instance serves");

        Self {
            _instance: instance,
            _occupant: occupant,
            _runtime: runtime,
        }
    }
}

/// A capture of `daemon start` must reach end-of-file while the daemon it started is
/// still answering.
///
/// Before the handle list this could not happen: the daemon inherited the caller's
/// captured stdout with the rest of the caller's inheritable handles and held it for
/// its whole life, so `$(hand daemon start)`, `Command::output()` and every harness
/// that reads the CLI's output waited for the daemon to die instead of the CLI to
/// exit.
fn a_captured_start_reaches_end_of_file_while_the_daemon_answers(case: &str) {
    let state = State::new("captured");
    let mut command = hand();
    command.args(["daemon", "start"]);
    state.apply(&mut command);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("the CLI starts");

    // The guarded sole reader includes EOF in the original capture deadline.
    let captured = child.stdout.take().expect("a captured stdout");
    let mut bytes = Vec::new();
    BufReader::new(captured)
        .read_to_end(&mut bytes)
        .expect("the captured stdout must reach end-of-file while the daemon runs");
    let text = String::from_utf8_lossy(&bytes).into_owned();
    assert!(
        text.contains("running: true"),
        "{case}: the CLI reported the daemon it started: {text}"
    );
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .expect("a captured stderr")
        .read_to_string(&mut stderr)
        .expect("the CLI's stderr is readable");
    assert!(
        child.wait().expect("the CLI is waited for").success(),
        "{case}: daemon start must succeed: {stderr}"
    );

    // The daemon outlived the capture. This is the fact the inherited handle took
    // away, and it is why the test asserts both halves.
    let status = run(&state, &["daemon", "status"]);
    let reported = String::from_utf8_lossy(&status.stdout).into_owned();
    assert!(
        status.status.success(),
        "{case}: status failed: {}",
        String::from_utf8_lossy(&status.stderr)
    );
    assert!(
        reported.contains("running: true"),
        "{case}: the daemon still answers after the capture ended: {reported}"
    );

    // Leave nothing running for the next case or the next run.
    let stop = run(&state, &["daemon", "stop"]);
    assert!(
        stop.status.success(),
        "{case}: the daemon must be stoppable: {}",
        String::from_utf8_lossy(&stop.stderr)
    );
    state.shutdown().expect("checked test cleanup");
}

/// A start whose lock cannot be probed is refused before any spawn: the CLI
/// reports the lock it could not inspect, points at the log, and leaves no
/// daemon and no child behind.
fn a_failed_start_is_refused_and_leaves_nothing_behind(case: &str) {
    let state = State::new("failed");
    // A lock path that cannot be opened: `daemon.lock` is a directory, so the
    // pre-spawn lock probe fails and the command refuses instead of spawning a
    // daemon that would fail inside `claim` the same way.
    let lock_directory = state.daemon_dir().join("daemon.lock");
    let _ = std::fs::remove_file(&lock_directory);
    std::fs::create_dir_all(&lock_directory).expect("a lock path that cannot be opened");

    let output = run(&state, &["daemon", "start"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a failed start is an execution failure: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = reported(&output);
    assert_eq!(
        report["kind"], "ipc-unavailable",
        "{case}: an uninspectable lock is a transport refusal, not a start timeout: {report}"
    );
    let message = report["message"].as_str().expect("a message");
    assert!(
        message.contains("daemon.lock"),
        "{case}: the failure names the lock: {message}"
    );
    let hint = report["hint"].as_str().expect("a hint");
    assert!(
        hint.contains("daemon.log"),
        "{case}: the hint points at the log: {report}"
    );

    // Nothing is left behind: no daemon was started and none answers.
    let status = run(&state, &["daemon", "status"]);
    let reported = String::from_utf8_lossy(&status.stdout).into_owned();
    assert!(
        reported.contains("running: false"),
        "{case}: no daemon is left behind: {reported}"
    );

    std::fs::remove_dir_all(&lock_directory).expect("the obstructing lock directory is removed");
    state.shutdown().expect("checked test cleanup");
}

/// A start that meets an endpoint whose instances are all in use reports the
/// transport failure and starts nothing.
///
/// The attempt is one command request, so it waits out the whole 5 s budget
/// before it is classified; the outcome is `ipc-unavailable` naming the pipe,
/// which is neither "no daemon is running" nor a second daemon. A busy endpoint
/// is decided by this probe, so a start never reaches its readiness wait when the
/// endpoint is already held - that is why the kind here is not a start timeout.
fn a_busy_endpoint_is_reported_without_starting_a_second_daemon(case: &str) {
    let state = State::new("busy");
    let endpoint = Endpoint::resolve().expect("the endpoint of the daemon slot");
    let logged = std::fs::read_to_string(state.daemon_dir().join("daemon.log")).unwrap_or_default();
    let busy = Busy::hold(&endpoint.display());

    let started = Instant::now();
    let output = run(&state, &["daemon", "start"]);
    let elapsed = started.elapsed();
    drop(busy);

    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a busy endpoint is an execution failure: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = reported(&output);
    assert_eq!(
        report["kind"], "ipc-unavailable",
        "{case}: a pipe in use is a transport failure, not a missing daemon: {report}"
    );
    let message = report["message"].as_str().expect("a message");
    assert!(
        message.contains(&endpoint.display()),
        "{case}: the failure names the pipe: {message}"
    );
    assert!(
        message.contains("in use"),
        "{case}: the failure says every instance is in use: {message}"
    );
    assert!(
        elapsed >= Duration::from_secs(5),
        "{case}: the attempt must retry the busy pipe for its own budget, not fail at once: {elapsed:?}"
    );

    // Nothing was spawned: the log is the file a spawn opens for the child it
    // starts, so a busy endpoint adds nothing to it.
    let after = std::fs::read_to_string(state.daemon_dir().join("daemon.log")).unwrap_or_default();
    assert_eq!(
        after, logged,
        "{case}: a busy endpoint must not be a reason to start a daemon"
    );
    state.shutdown().expect("checked test cleanup");
}
/// A start hands the daemon nothing it did not ask for, and a start that cannot run
/// leaves no process behind.
///
/// Every case owns its own diagnostics root and its own checked shutdown, so a
/// merged test still tears each one down before the next begins.
#[test]
fn a_start_hands_over_nothing_and_reaps_what_it_started() {
    let cases: [Check; 3] = [
        (
            "a captured start",
            a_captured_start_reaches_end_of_file_while_the_daemon_answers,
        ),
        (
            "a failed start",
            a_failed_start_is_refused_and_leaves_nothing_behind,
        ),
        (
            "a busy endpoint",
            a_busy_endpoint_is_reported_without_starting_a_second_daemon,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}
