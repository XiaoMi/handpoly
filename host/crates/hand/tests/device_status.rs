//! `device status`: the daemon answers one live reading per board.
//!
//! Every case either selects a board by `hw_id` or is rejected before any
//! reading, so a board attached to the host cannot change the answer. The real
//! binary is the client; the sandbox supplies isolated runtime and state
//! directories, and the cases that need a live answer drive a stand-in daemon
//! instead of a board.

// Every case drives a stand-in daemon over this platform's endpoint (tests/common).

mod common;

use common::{stderr_json, ControlAnswer, ControlStandIn, Sandbox};
use serde_json::{json, Value};

use common::OTHER_HW_ID as MISSING_HW_ID;

fn run_status(sandbox: &Sandbox, args: &[&str]) -> std::process::Output {
    sandbox
        .command()
        .args(["device", "status"])
        .args(args)
        .output()
        .expect("device status runs")
}

/// One row of a case table: the case label and the case body.
///
/// Each body builds its own sandbox and performs its own checked cleanup, so no
/// fixture is shared between cases.
type Check = (&'static str, fn(&str));

fn entry_keys(entry: &Value) -> Vec<String> {
    let mut keys: Vec<String> = entry
        .as_object()
        .expect("an entry object")
        .keys()
        .cloned()
        .collect();
    keys.sort();
    keys
}

fn assert_reason_line(stderr: &[u8], dut: &str, reason: &str) {
    let text = String::from_utf8_lossy(stderr);
    assert_eq!(text.lines().count(), 1, "one reason line: {text:?}");
    assert!(text.contains(dut), "the line names the board: {text:?}");
    assert!(text.contains(reason), "the line names the reason: {text:?}");
    assert!(
        !text.trim_start().starts_with('{'),
        "a reason line is not a JSON error object: {text:?}"
    );
}

/// A selector that names no enumerated board is a structured
/// `channel-not-found`, with empty stdout.
fn rejects_a_selector_that_declares_no_board(case: &str) {
    let sandbox = Sandbox::new("device-status-no-board");
    sandbox.own_slot();

    let output = run_status(&sandbox, &["--device", "missing-lock", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: an unmatched selector fails: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failure prints no report"
    );
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("channel-not-found"), "{case}: {error}");
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains("missing-lock"),
        "{case}: the failure names the spelling: {message}"
    );
    let hint = error["hint"].as_str().expect("a hint");
    assert!(
        hint.contains("16-digit"),
        "{case}: the hint names the 16-digit spelling: {hint}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// An unknown flag is an argument error, so the parser exits `2` before any
/// board is enumerated.
fn rejects_an_unknown_flag_with_the_argument_parser(case: &str) {
    let sandbox = Sandbox::new("device-status-unknown-flag");

    let output = sandbox.run(&["device", "status", "--not-a-flag"]);
    assert_eq!(output.status.code(), Some(2), "{case}: {output:?}");
    assert!(
        output.stdout.is_empty(),
        "{case}: a parser rejection prints no stdout"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A 16-digit selector that names no enumerated board fails the same way: the
/// daemon reports `channel-not-found`, stdout stays empty, and the named
/// reading still starts the daemon lazily.
fn reports_a_selector_that_names_no_enumerated_board(case: &str) {
    let sandbox = Sandbox::new("device-status-no-port");
    sandbox.own_slot();

    let output = run_status(&sandbox, &["--device", MISSING_HW_ID, "--json"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: the named reading did not happen: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failure prints no report"
    );
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("channel-not-found"), "{case}: {error}");
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains(MISSING_HW_ID),
        "{case}: the failure names the hw_id: {message}"
    );
    let hint = error["hint"].as_str().expect("a hint");
    assert!(
        hint.contains("16-digit"),
        "{case}: the hint names the step that selects one board: {hint}"
    );

    // The failed reading was still served by a daemon the command started.
    let status = sandbox.status();
    assert_eq!(
        status["running"],
        json!(true),
        "{case}: device status is served by a daemon: {status}"
    );
    assert!(
        sandbox.socket_path().is_some(),
        "{case}: the daemon answers the endpoint {}",
        sandbox.socket_path_or_resolved().display()
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A daemon that predates the method is `ipc-unavailable` naming it, with the
/// one step that reaches a daemon able to serve it.
fn reports_an_older_daemon(case: &str) {
    let sandbox = Sandbox::new("device-status-older-daemon");
    let stand_in = ControlStandIn::start(
        &sandbox,
        ControlAnswer::UnknownMethod,
        ControlAnswer::UnknownMethod,
    );

    let output = run_status(&sandbox, &["--json"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: an older daemon fails the command: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failure prints no report"
    );
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("ipc-unavailable"), "{case}: {error}");
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains("device.status"),
        "{case}: the failure names the method: {message}"
    );
    let hint = error["hint"].as_str().expect("a hint");
    assert!(
        hint.contains("hand daemon stop"),
        "{case}: the hint names the step that reaches this build: {hint}"
    );
    assert!(
        stand_in
            .requests()
            .iter()
            .any(|request| request["method"] == json!("device.status")),
        "{case}: the method reached the daemon before it was refused"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// The daemon's answer is rendered exactly as before: one sorted JSON object,
/// or the table with its stderr annotation, and the same exit-code rules.
fn renders_the_daemons_answer(case: &str) {
    let sandbox = Sandbox::new("device-status-render");
    let stand_in = ControlStandIn::start(
        &sandbox,
        ControlAnswer::Result(json!({"devices": [
            {
                "dut": "alpha-lock",
                "hw_id": "1111111111111111",
                "online": true,
                "configured": true,
                "reachable": true,
                "protocol": 0,
                "firmware": "0.1.0+fixture",
                "uptime": 4_296_201_863_u64,
                "mp_runtime": {"heartbeat": 4242}
            },
            {
                "dut": "zeta-lock",
                "hw_id": "2222222222222222",
                "online": false,
                "configured": true,
                "reachable": false,
                "error": "no control port enumerated"
            }
        ]})),
        ControlAnswer::UnknownMethod,
    );

    let output = run_status(&sandbox, &["--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: an unnamed reading with boards succeeds: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).expect("one JSON object");
    assert_eq!(
        value.as_object().expect("an object").len(),
        1,
        "{case}: {value}"
    );
    let devices = value["devices"].as_array().expect("a devices array");
    assert_eq!(
        devices
            .iter()
            .map(|entry| entry["dut"].as_str().expect("a dut"))
            .collect::<Vec<_>>(),
        ["alpha-lock", "zeta-lock"],
        "{case}: the sorted answer is passed through"
    );
    assert_eq!(
        entry_keys(&devices[0]),
        [
            "configured",
            "dut",
            "firmware",
            "hw_id",
            "mp_runtime",
            "online",
            "protocol",
            "reachable",
            "uptime"
        ],
        "{case}: {}",
        devices[0]
    );
    assert_eq!(
        entry_keys(&devices[1]),
        ["configured", "dut", "error", "hw_id", "online", "reachable"],
        "{case}: {}",
        devices[1]
    );
    assert_reason_line(&output.stderr, "zeta-lock", "no control port enumerated");

    let output = run_status(&sandbox, &[]);
    assert_eq!(output.status.code(), Some(0), "{case}: {output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("alpha-lock"), "{case}: {stdout}");
    assert!(stdout.contains("0.1.0+fixture"), "{case}: {stdout}");
    let row = stdout
        .lines()
        .find(|line| line.contains("zeta-lock"))
        .expect("the unreachable row");
    assert!(row.contains("unreachable"), "{case}: {row}");
    assert_reason_line(&output.stderr, "zeta-lock", "no control port enumerated");
    assert!(
        stand_in
            .requests()
            .iter()
            .any(|request| request["method"] == json!("device.status")),
        "{case}: the method reached the daemon"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// Every rejection is decided before a reading is asked for, and the named
/// reading still starts the daemon lazily.
#[test]
fn device_status_decides_then_reads_and_starts_the_daemon() {
    let rejections: [Check; 3] = [
        (
            "a selector that declares no board",
            rejects_a_selector_that_declares_no_board,
        ),
        (
            "an unknown flag",
            rejects_an_unknown_flag_with_the_argument_parser,
        ),
        (
            "a selector that names no enumerated board",
            reports_a_selector_that_names_no_enumerated_board,
        ),
    ];
    for (case, check) in rejections {
        check(case);
    }
}

/// The two scripted answers a `device.status` reading can receive: a daemon that
/// predates the method, and one that answers it.
#[test]
fn device_status_forwards_and_renders_scripted_answers() {
    let cases: [Check; 2] = [
        ("an older daemon", reports_an_older_daemon),
        ("the daemon's answer", renders_the_daemons_answer),
    ];
    for (case, check) in cases {
        check(case);
    }
}
