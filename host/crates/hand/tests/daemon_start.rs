//! `daemon start`: spawn on demand, be idempotent, and fail in bounded time.
//!
//! It starts daemons on this user's real slot and asserts the mode bits of the
//! files it creates there.
#![cfg(unix)]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::process::Stdio;
use std::time::{Duration, Instant};

use common::{stderr_json, Sandbox};

/// One row of a check table: the case name and its own fixture and assertions.
type Check = (&'static str, fn(&str));

/// A start reports the daemon it runs, and a second start is that same daemon.
///
/// Every case owns its own sandbox and its own checked shutdown, so merging them
/// does not merge their fixtures.
#[test]
fn a_start_reports_the_daemon_it_runs() {
    let cases: [Check; 2] = [
        (
            "a start from nothing",
            start_from_nothing_reports_a_running_daemon,
        ),
        (
            "a second start",
            start_is_idempotent_and_reports_the_same_daemon,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// A start against a lock another process holds fails in bounded time, naming the
/// lock and the log, and starts nothing; and a detached start leaves private
/// directories and files behind when it succeeds.
///
/// Every case owns its own sandbox and its own checked shutdown, so merging them
/// does not merge their fixtures.
#[test]
fn a_blocked_or_succeeding_detached_start_is_bounded_and_private() {
    let cases: [Check; 2] = [
        (
            "a lock the process fixture holds",
            a_start_against_a_held_lock_names_the_lock_and_the_log,
        ),
        (
            "the directories and files it creates",
            a_detached_start_creates_private_directories_and_files,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// Two starts racing for one lock leave exactly one daemon answering.
#[test]
fn two_concurrent_starts_leave_exactly_one_daemon() {
    let case = "two concurrent starts";
    let sandbox = Sandbox::new("start-concurrent");
    let first = sandbox.spawn_start();
    let second = sandbox.spawn_start();
    let first = first.wait_with_output().expect("the first start exits");
    let second = second.wait_with_output().expect("the second start exits");

    for (name, output) in [("first", &first), ("second", &second)] {
        assert!(
            output.status.success(),
            "{case}: the {name} start must succeed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let first: serde_json::Value = serde_json::from_slice(&first.stdout).expect("one JSON object");
    let second: serde_json::Value =
        serde_json::from_slice(&second.stdout).expect("one JSON object");
    assert_eq!(
        first["running"],
        serde_json::Value::Bool(true),
        "{case}: a start reports a running daemon: {first}"
    );
    assert_eq!(
        first["pid"], second["pid"],
        "{case}: both starts must report the daemon that won the lock: {first} {second}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

fn start_from_nothing_reports_a_running_daemon(case: &str) {
    let sandbox = Sandbox::new("start-nothing");
    let started = sandbox.start();

    assert_eq!(
        started["running"],
        serde_json::Value::Bool(true),
        "{case}: a start reports a running daemon: {started}"
    );
    let pid = started["pid"].as_u64().expect("a pid");
    assert!(pid > 0, "{case}: a daemon pid is expected: {started}");
    assert_eq!(
        started["protocol"],
        serde_json::json!(1),
        "{case}: the report names the protocol: {started}"
    );
    assert_eq!(
        started["endpoint"].as_str().expect("an endpoint"),
        sandbox
            .socket_path()
            .expect("a published socket")
            .to_string_lossy(),
        "{case}: the report names the published socket"
    );

    // The daemon keeps running after the command that started it exits.
    let after = sandbox.status();
    assert_eq!(
        after["running"],
        serde_json::Value::Bool(true),
        "{case}: the daemon outlives the command that started it: {after}"
    );
    assert_eq!(
        after["pid"], started["pid"],
        "{case}: the same daemon answers afterwards"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

fn start_is_idempotent_and_reports_the_same_daemon(case: &str) {
    let sandbox = Sandbox::new("start-twice");
    let daemon = sandbox.foreground();
    let first = daemon.status().clone();
    let second = sandbox.start();

    assert_eq!(
        second["running"],
        serde_json::Value::Bool(true),
        "{case}: a second start reports a running daemon: {second}"
    );
    assert_eq!(
        second["pid"], first["pid"],
        "{case}: a second start must report the same daemon"
    );
    assert_eq!(
        second["started_at"], first["started_at"],
        "{case}: the daemon was not started again"
    );
    assert_eq!(
        second["pid"].as_u64(),
        Some(u64::from(daemon.id())),
        "{case}: the reused daemon is the directly created child"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

fn a_start_against_a_held_lock_names_the_lock_and_the_log(case: &str) {
    let sandbox = Sandbox::new("start-lock-held");
    sandbox.own_slot();
    let lock = sandbox
        .state_dir()
        .expect("a state directory")
        .join("daemon.lock");
    let mut keeper = sandbox
        .fixture("lock-keeper")
        .arg(&lock)
        .stdin(Stdio::piped())
        .spawn()
        .expect("the lock keeper runs");
    keeper
        .wait_stdout(
            b"FIXTURE_LOCK_HELD",
            Instant::now() + Duration::from_secs(3),
        )
        .expect("the lock keeper holds the lock");

    let output = sandbox.run(&["daemon", "start", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a start that never gets the lock must exit 1: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: stdout stays empty on failure"
    );

    let error = stderr_json(&output);
    assert_eq!(
        error["kind"],
        serde_json::json!("daemon-start-timeout"),
        "{case}: the failure names the bound: {error}"
    );
    let message = error["message"].as_str().expect("a message");
    let log = sandbox.log_path();
    assert!(
        message.contains(&lock.display().to_string()),
        "{case}: the failure must name the lock {lock:?}: {message}"
    );
    assert!(
        message.contains(&log.display().to_string()),
        "{case}: the failure must name the log {log:?}: {message}"
    );
    assert!(
        error["hint"]
            .as_str()
            .is_some_and(|hint| hint.contains(&log.display().to_string())),
        "{case}: the hint should point at the log: {error}"
    );

    let status = sandbox.status();
    assert_eq!(
        status["running"],
        serde_json::Value::Bool(false),
        "{case}: no daemon was started behind the held lock: {status}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

fn a_detached_start_creates_private_directories_and_files(case: &str) {
    fn mode_of(path: &std::path::Path, case: &str) -> u32 {
        std::fs::metadata(path)
            .unwrap_or_else(|error| panic!("{case}: {} is missing: {error}", path.display()))
            .permissions()
            .mode()
            & 0o777
    }

    let sandbox = Sandbox::new("start-modes");
    let started = sandbox.start();

    let log = sandbox.log_path();
    let contents = std::fs::read_to_string(&log).expect("the daemon log");
    assert!(
        contents.contains("INFO daemon.started pid="),
        "{case}: the start line is missing from {}: {contents:?}",
        log.display()
    );
    assert!(
        contents.contains(&format!("pid={} ", started["pid"])),
        "{case}: the start line must carry the daemon pid: {contents:?}"
    );
    assert!(
        contents.contains("endpoint="),
        "{case}: the start line must name the endpoint: {contents:?}"
    );

    let state = sandbox.state_dir().expect("a state directory path");
    assert_eq!(
        mode_of(&state, case),
        0o700,
        "{case}: the state directory must be private, not whoever's umask applied: {}",
        state.display()
    );
    assert_eq!(
        mode_of(&state.join("daemon.lock"), case),
        0o600,
        "{case}: the lock file must be private to this user"
    );
    sandbox.shutdown().expect("checked test cleanup");
}
