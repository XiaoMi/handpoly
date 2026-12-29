//! `device list`: lazy daemon reuse and list-only output.

mod common;

use common::Sandbox;

/// One row of a case table: the case label and the case body.
///
/// Each body builds its own sandbox and performs its own checked cleanup, so no
/// fixture is shared between cases.
type Check = (&'static str, fn(&str));

/// A cold command starts the daemon it needs and prints only the list.
fn a_cold_command_starts_the_daemon_and_prints_only_the_list(case: &str) {
    let sandbox = Sandbox::new("device-lazy-cold");
    sandbox.own_slot();

    // Cold: the discovered list is the only thing on stdout, and the daemon the
    // command had to start never leaks its intermediate status.
    let output = sandbox.run(&["device", "list", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: a cold device list must succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.trim().lines().count(),
        1,
        "{case}: --json prints exactly one line: {stdout:?}"
    );
    let value: serde_json::Value = serde_json::from_str(stdout.trim()).expect("one JSON object");
    let object = value.as_object().expect("a JSON object");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["devices"],
        "{case}: the daemon's intermediate status must not be printed: {stdout:?}"
    );
    assert!(
        value["devices"].is_array(),
        "{case}: devices is an array: {value}"
    );

    let status = sandbox.status();
    assert_eq!(
        status["running"],
        serde_json::Value::Bool(true),
        "{case}: the cold command started one: {status}"
    );
    assert!(
        status["pid"].as_u64().is_some_and(|pid| pid > 0),
        "{case}: the started daemon has a pid: {status}"
    );

    sandbox.shutdown().expect("checked test cleanup");
}

/// A running daemon is reused rather than restarted.
fn a_running_daemon_is_reused(case: &str) {
    let sandbox = Sandbox::new("device-lazy-warm");
    sandbox.own_slot();

    // The cold command is what puts a daemon in place; the case that follows then
    // proves the next commands kept it rather than replacing it.
    let cold = sandbox.run(&["device", "list", "--json"]);
    assert_eq!(
        cold.status.code(),
        Some(0),
        "{case}: a cold device list must succeed: {}",
        String::from_utf8_lossy(&cold.stderr)
    );

    // Warm: the daemon that answers is the one the cold command started, and the
    // command neither restarts nor replaces it.
    let started = sandbox.status();
    let first = sandbox.run(&["device", "list", "--json"]);
    let second = sandbox.run(&["device", "list", "--json"]);
    for output in [&first, &second] {
        assert_eq!(
            output.status.code(),
            Some(0),
            "{case}: device list failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let value: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("one JSON object");
        assert!(value["devices"].is_array(), "{case}: {value}");
    }

    let status = sandbox.status();
    assert_eq!(
        status["pid"], started["pid"],
        "{case}: the daemon was reused: {status}"
    );
    assert_eq!(
        status["started_at"], started["started_at"],
        "{case}: {status}"
    );

    sandbox.shutdown().expect("checked test cleanup");
}

/// A cold command starts the daemon it needs and prints only the list, and a
/// running daemon is reused rather than restarted.
#[test]
fn device_list_lazy_starts_then_reuses_one_daemon() {
    let cases: [Check; 2] = [
        (
            "a cold command",
            a_cold_command_starts_the_daemon_and_prints_only_the_list,
        ),
        ("a running daemon", a_running_daemon_is_reused),
    ];
    for (case, check) in cases {
        check(case);
    }
}
