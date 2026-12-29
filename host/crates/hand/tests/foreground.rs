//! `daemon start --foreground`: same serve loop, in the calling process.

// The foreground serve loop it runs listens on this platform's endpoint.

mod common;

use common::{stderr_json, Sandbox};

/// One row of a case table: the case label and the case body.
///
/// Each body builds its own sandbox and performs its own checked cleanup, so no
/// fixture is shared between cases.
type Check = (&'static str, fn(&str));

/// The foreground serve loop is the process the caller started, and a stop ends it.
fn the_foreground_serve_loop_is_the_process_the_caller_started(case: &str) {
    let sandbox = Sandbox::new("foreground-serves");
    let log = sandbox.log_path();
    let logged = std::fs::read_to_string(&log).unwrap_or_default();

    // No daemon yet: the foreground run serves on its own process.
    let child = sandbox.spawn_foreground();
    let running = sandbox.wait_for_running();
    assert_eq!(
        running["running"],
        serde_json::Value::Bool(true),
        "{case}: the foreground daemon answers: {running}"
    );
    let foreground_pid = running["pid"].as_u64().expect("a pid");
    assert_eq!(
        foreground_pid,
        u64::from(child.id()),
        "{case}: the foreground daemon must be the process the test started"
    );

    let stopped = sandbox.run(&["daemon", "stop", "--json"]);
    assert_eq!(
        stopped.status.code(),
        Some(0),
        "{case}: stop must succeed: {stopped:?}"
    );

    let output = child
        .wait_with_output()
        .expect("the foreground daemon exits");
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: a foreground daemon that was stopped exits 0: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert!(
        diagnostics.contains("daemon.started"),
        "{case}: the foreground run must report on stderr: {diagnostics:?}"
    );
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert_eq!(
        after, logged,
        "{case}: a foreground daemon writes to stderr and adds nothing to the log file"
    );
    assert!(
        sandbox.socket_path().is_none(),
        "{case}: the endpoint must be gone after the stop"
    );

    sandbox.shutdown().expect("checked test cleanup");
}

/// While a detached daemon answers, a foreground start is refused instead of
/// racing it, and the daemon it would have raced is unaffected.
fn a_foreground_start_is_refused_while_a_detached_daemon_answers(case: &str) {
    let sandbox = Sandbox::new("foreground-refused");

    let started = sandbox.start();
    let output = sandbox.run(&["daemon", "start", "--foreground"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a second daemon must be refused: {output:?}"
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: stdout stays empty on failure: {output:?}"
    );
    let error = stderr_json(&output);
    assert_eq!(
        error["kind"],
        serde_json::json!("daemon-already-running"),
        "{case}: {error}"
    );

    // The detached daemon is unaffected and still answers as the same process.
    let after = sandbox.status();
    assert_eq!(
        after["running"],
        serde_json::Value::Bool(true),
        "{case}: the detached daemon still answers: {after}"
    );
    assert_eq!(after["pid"], started["pid"], "{case}: {after}");

    sandbox.shutdown().expect("checked test cleanup");
}

/// The foreground serve loop is the process the caller started, until a stop ends
/// it; and while a detached daemon answers, a foreground start is refused instead
/// of racing it.
#[test]
fn foreground_serves_until_stopped_and_is_refused_while_a_daemon_answers() {
    let cases: [Check; 2] = [
        (
            "the foreground serve loop",
            the_foreground_serve_loop_is_the_process_the_caller_started,
        ),
        (
            "a refused second daemon",
            a_foreground_start_is_refused_while_a_detached_daemon_answers,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}
