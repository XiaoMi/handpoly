//! Cross-command recovery: a daemon killed without cleanup is replaced.

// Every case drives a stand-in daemon over a Unix domain socket (tests/common).
#![cfg(unix)]

mod common;

use common::Sandbox;
use std::time::{Duration, Instant};

#[test]
fn start_recovers_a_stale_endpoint_after_a_kill() {
    let sandbox = Sandbox::new("kill-recovery");
    let mut daemon = sandbox.foreground();
    let first_pid = u64::from(daemon.id());
    let socket = sandbox.socket_path().expect("a published socket");
    let lock = sandbox
        .state_dir()
        .expect("a state directory")
        .join("daemon.lock");
    assert!(!common::lifecycle::lock_free(&lock).expect("a lock probe"));

    let deadline = Instant::now() + Duration::from_secs(5);
    daemon
        .child()
        .kill()
        .expect("the retained foreground daemon can be abruptly killed");
    let reaped = daemon
        .child()
        .wait_until(deadline)
        .expect("the killed foreground daemon is finitely reaped");
    assert!(
        !reaped.success(),
        "an abrupt kill is not a graceful exit: {reaped:?}"
    );

    // The endpoint stops answering on its own; no process table is consulted.
    let status = sandbox.wait_for_not_running();
    assert_eq!(status["running"], serde_json::Value::Bool(false));
    assert!(status["pid"].is_null());
    assert!(
        common::lifecycle::lock_free(&lock).expect("a lock probe"),
        "the killed daemon released the sandbox lock"
    );
    assert!(
        socket.exists(),
        "the killed daemon leaves its socket file behind, which is the point"
    );

    let recovered = sandbox.start();
    assert_eq!(recovered["running"], serde_json::Value::Bool(true));
    let recovered_pid = recovered["pid"].as_u64().expect("a pid");
    assert_ne!(
        recovered_pid, first_pid,
        "the recovered daemon must be a new process"
    );

    let status = sandbox.status();
    assert_eq!(status["pid"], serde_json::json!(recovered_pid));
    assert_eq!(status["endpoint"], recovered["endpoint"]);
    sandbox.shutdown().expect("checked test cleanup");
}
