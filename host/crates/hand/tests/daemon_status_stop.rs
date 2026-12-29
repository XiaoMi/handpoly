//! `daemon status`: a pure probe. `daemon stop`: never starts anything.

// Every case drives a stand-in daemon over this platform's endpoint (tests/common).

mod common;

use common::{stderr_json, Sandbox};

/// One row of a case table: the case label and the case body.
///
/// Each body builds its own sandbox and performs its own checked cleanup, so no
/// fixture is shared between cases.
type Check = (&'static str, fn(&str));

/// With no daemon, the probe still answers, reporting nothing running, and creates
/// no endpoint of its own.
fn a_probe_without_a_daemon_reports_nothing_running(case: &str) {
    let sandbox = Sandbox::new("status-no-daemon");
    sandbox.own_slot();

    let output = sandbox.run(&["daemon", "status", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: status answers, so it exits 0: {output:?}"
    );
    let status: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("one JSON object");
    assert_eq!(
        status["running"],
        serde_json::Value::Bool(false),
        "{case}: {status}"
    );
    for key in ["pid", "started_at", "endpoint", "protocol", "connections"] {
        assert!(
            status[key].is_null(),
            "{case}: {key} must be null, got {}",
            status[key]
        );
    }
    assert!(
        sandbox.socket_path().is_none(),
        "{case}: status must create no endpoint"
    );

    sandbox.shutdown().expect("checked test cleanup");
}

/// With no daemon, a stop fails with the not-running kind, naming the endpoint it
/// looked for rather than the word "daemon" the code emits.
fn a_stop_without_a_daemon_names_the_endpoint(case: &str) {
    let sandbox = Sandbox::new("stop-no-daemon");
    sandbox.own_slot();

    let output = sandbox.run(&["daemon", "stop", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: stop without a daemon fails: {output:?}"
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: stdout stays empty on failure: {output:?}"
    );
    let error = stderr_json(&output);
    assert_eq!(
        error["kind"],
        serde_json::json!("daemon-not-running"),
        "{case}: {error}"
    );
    let socket = sandbox.socket_path_or_resolved();
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.contains(&socket.display().to_string())),
        "{case}: the message must name the endpoint {}: {error}",
        socket.display()
    );
    assert!(
        sandbox.socket_path().is_none(),
        "{case}: stop must not start a daemon"
    );

    sandbox.shutdown().expect("checked test cleanup");
}

/// A running daemon: the probe reports its own state and leaves it running, and a
/// stop is observable in the status that follows it.
fn a_started_daemons_status_and_its_stop(case: &str) {
    let sandbox = Sandbox::new("status-stop-started");

    let daemon = sandbox.foreground();
    let started = daemon.status().clone();
    let status = sandbox.status();
    assert_eq!(
        status["running"],
        serde_json::Value::Bool(true),
        "{case}: a started daemon answers: {status}"
    );
    assert_eq!(status["pid"], started["pid"], "{case}: {status}");
    assert_eq!(
        status["started_at"], started["started_at"],
        "{case}: {status}"
    );
    assert_eq!(status["protocol"], serde_json::json!(1), "{case}: {status}");
    assert!(
        status["endpoint"].as_str().is_some(),
        "{case}: the probe names the endpoint: {status}"
    );
    assert_eq!(
        sandbox.status()["pid"],
        started["pid"],
        "{case}: the probe has no side effects"
    );

    // A stop is observable in the next status, and the endpoint is gone.
    let stopped = sandbox.json(&["daemon", "stop", "--json"]);
    assert_eq!(
        stopped["stopped"],
        serde_json::Value::Bool(true),
        "{case}: {stopped}"
    );
    assert_eq!(stopped["pid"], started["pid"], "{case}: {stopped}");
    assert!(
        sandbox.socket_path().is_none(),
        "{case}: the endpoint must be gone after a stop"
    );
    let after = sandbox.status();
    assert_eq!(
        after["running"],
        serde_json::Value::Bool(false),
        "{case}: the stopped daemon stops answering: {after}"
    );
    assert!(after["pid"].is_null(), "{case}: {after}");
    assert_eq!(
        stopped["pid"].as_u64(),
        Some(u64::from(daemon.id())),
        "{case}: the stopped daemon is the directly created child: {stopped}"
    );

    sandbox.shutdown().expect("checked test cleanup");
}

/// State and runtime locations a command is handed are never read: nothing is
/// created there, and the daemon that answers still reports this user's own
/// endpoint.
fn ignored_state_and_runtime_locations_leave_the_slot_alone(case: &str) {
    let sandbox = Sandbox::new("status-ignores-xdg");
    sandbox.own_slot();
    let state = sandbox.root().join("state-elsewhere");
    let runtime = sandbox.root().join("runtime-elsewhere");
    std::fs::create_dir_all(&state).expect("a scratch state location");
    std::fs::create_dir_all(&runtime).expect("a scratch runtime location");
    let redirected = |mut command: common::Command| {
        command
            .env("XDG_STATE_HOME", &state)
            .env("XDG_RUNTIME_DIR", &runtime);
        command
    };

    let output = redirected(sandbox.command())
        .args(["daemon", "status", "--json"])
        .output()
        .expect("status runs");
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: status answers wherever the variables point: {output:?}"
    );
    let status: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("one JSON object");
    assert_eq!(
        status["running"],
        serde_json::Value::Bool(false),
        "{case}: the redirected locations hold no daemon: {status}"
    );

    let daemon = sandbox.foreground();
    let reported = redirected(sandbox.command())
        .args(["daemon", "status", "--json"])
        .output()
        .expect("status runs");
    let reported: serde_json::Value =
        serde_json::from_slice(&reported.stdout).expect("one JSON object");
    assert_eq!(
        reported["running"],
        serde_json::Value::Bool(true),
        "{case}: the foreground daemon answers: {reported}"
    );
    let endpoint = reported["endpoint"].as_str().expect("an endpoint");
    let socket = sandbox.socket_path_or_resolved();
    assert_eq!(
        endpoint,
        socket.to_string_lossy(),
        "{case}: the status reports this user's endpoint: {reported}"
    );
    #[cfg(unix)]
    assert_eq!(
        std::path::Path::new(endpoint)
            .file_name()
            .and_then(|name| name.to_str()),
        Some("daemon.sock"),
        "{case}: the endpoint is the state directory's socket: {reported}"
    );

    for dir in [&state, &runtime] {
        assert!(
            std::fs::read_dir(dir)
                .expect("the scratch location")
                .next()
                .is_none(),
            "{case}: nothing was created in {}",
            dir.display()
        );
    }

    let stopped = sandbox.json(&["daemon", "stop", "--json"]);
    assert_eq!(
        stopped["stopped"],
        serde_json::Value::Bool(true),
        "{case}: {stopped}"
    );
    assert_eq!(
        stopped["pid"].as_u64(),
        Some(u64::from(daemon.id())),
        "{case}: the stopped daemon is the directly created child: {stopped}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A status probe and a stop are each answered without starting anything, and a
/// stop is observable in the status that follows it.
#[test]
fn status_and_stop_answer_without_starting_and_the_stop_is_observable() {
    let cases: [Check; 4] = [
        (
            "a probe without a daemon",
            a_probe_without_a_daemon_reports_nothing_running,
        ),
        (
            "a stop without a daemon",
            a_stop_without_a_daemon_names_the_endpoint,
        ),
        (
            "a started daemon's status and its stop",
            a_started_daemons_status_and_its_stop,
        ),
        (
            "ignored state and runtime locations",
            ignored_state_and_runtime_locations_leave_the_slot_alone,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}
