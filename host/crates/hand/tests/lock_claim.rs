//! Ownership is an exclusive lock: concurrent starts leave exactly one daemon.

// Socket ownership is Unix: socket paths and mode bits.
#![cfg(unix)]

mod common;

use std::time::{Duration, Instant};

use common::{stderr_json, Sandbox};

/// One row of a check table: the case name and its own fixture and assertions.
type Check = (&'static str, fn(&str));

/// Two starts racing for one lock leave exactly one daemon, however each start
/// was invoked.
///
/// Every case owns its own sandbox and its own checked shutdown, so merging them
/// does not merge their fixtures.
#[test]
fn two_starts_racing_for_the_lock_leave_exactly_one_daemon() {
    let cases: [Check; 2] = [
        (
            "two foreground starts",
            two_foreground_starts_leave_exactly_one_daemon,
        ),
        (
            "two detached starts",
            two_simultaneous_detached_starts_both_succeed,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

fn two_foreground_starts_leave_exactly_one_daemon(case: &str) {
    let sandbox = Sandbox::new("lock-two");
    let mut first = sandbox.spawn_foreground();
    let mut second = sandbox.spawn_foreground();

    let deadline = Instant::now() + Duration::from_secs(15);
    let loser_index = loop {
        if first.try_wait().expect("a waitable child").is_some() {
            break 0;
        }
        if second.try_wait().expect("a waitable child").is_some() {
            break 1;
        }
        assert!(
            Instant::now() < deadline,
            "{case}: neither foreground start exited: one of them should have lost the lock"
        );
        std::thread::sleep(Duration::from_millis(10));
    };

    let (loser, mut winner) = if loser_index == 0 {
        (first.wait_with_output().expect("the loser exits"), second)
    } else {
        (second.wait_with_output().expect("the loser exits"), first)
    };
    assert_eq!(
        loser.status.code(),
        Some(1),
        "{case}: the start that lost the lock must fail: {}",
        String::from_utf8_lossy(&loser.stderr)
    );
    let error = stderr_json(&loser);
    assert_eq!(
        error["kind"],
        serde_json::json!("daemon-already-running"),
        "{case}: the loser must say a daemon already runs: {error}"
    );

    let running = sandbox.wait_for_running();
    assert_eq!(
        running["pid"].as_u64(),
        Some(u64::from(winner.id())),
        "{case}: the survivor must be the directly created winner"
    );

    let stopped = sandbox.run(&["daemon", "stop", "--json"]);
    assert_eq!(
        stopped.status.code(),
        Some(0),
        "{case}: the winner's stop must succeed"
    );
    let status = winner.wait().expect("the winner exits");
    assert_eq!(
        status.code(),
        Some(0),
        "{case}: a foreground daemon that was stopped exits 0"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

fn two_simultaneous_detached_starts_both_succeed(case: &str) {
    let sandbox = Sandbox::new("lock-two-detached");
    let first = sandbox.spawn_start();
    let second = sandbox.spawn_start();
    let first = first.wait_with_output().expect("the first start exits");
    let second = second.wait_with_output().expect("the second start exits");

    for (name, output) in [("first", &first), ("second", &second)] {
        assert!(
            output.status.success(),
            "{case}: the {name} detached start must succeed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let first: serde_json::Value = serde_json::from_slice(&first.stdout).expect("one JSON object");
    let second: serde_json::Value =
        serde_json::from_slice(&second.stdout).expect("one JSON object");
    assert_eq!(
        first["running"],
        serde_json::Value::Bool(true),
        "{case}: a detached start reports a running daemon: {first}"
    );
    assert_eq!(
        first["pid"], second["pid"],
        "{case}: both starts must report the daemon that won the lock"
    );
    sandbox.shutdown().expect("checked test cleanup");
}
