//! Both output modes for `start`, `status`, `stop`, `device list` and `call`.

// Every case drives a stand-in daemon over this platform's endpoint (tests/common).

mod common;

use common::{stderr_json, ControlAnswer, ControlStandIn, DeviceAnswer, Sandbox, StandIn};
use hand::setup::SetupResult;
use hand_contracts::ErrorKind;

const STATUS_KEYS: [&str; 6] = [
    "connections",
    "endpoint",
    "pid",
    "protocol",
    "running",
    "started_at",
];

/// One row of a case table: the case label and the case body.
///
/// Each body builds its own sandbox and stand-in and performs its own checked
/// cleanup, so no fixture is shared between cases.
type Check = (&'static str, fn(&str));

fn sorted_keys(value: &serde_json::Value) -> Vec<String> {
    let object = value.as_object().expect("a JSON object");
    let mut keys: Vec<String> = object.keys().cloned().collect();
    keys.sort_unstable();
    keys
}

/// `daemon status` renders both modes for one nothing-running answer.
fn the_status_renderer_prints_one_rendering_per_mode(case: &str) {
    let sandbox = Sandbox::new("status-output");
    sandbox.own_slot();

    // `--json` is exactly one object with the six keys, five of them null.
    let output = sandbox.run(&["daemon", "status", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: status --json: {output:?}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.trim().lines().count(),
        1,
        "{case}: status --json must print exactly one line: {stdout:?}"
    );
    let value: serde_json::Value = serde_json::from_str(stdout.trim()).expect("one JSON object");
    assert_eq!(sorted_keys(&value), STATUS_KEYS, "{case}: {value}");
    assert_eq!(
        value["running"],
        serde_json::Value::Bool(false),
        "{case}: {value}"
    );
    for key in ["pid", "started_at", "endpoint", "protocol", "connections"] {
        assert!(
            value[key].is_null(),
            "{case}: status --json: {key} must be null"
        );
    }

    // The default mode is indented text naming the same keys, never JSON.
    let output = sandbox.run(&["daemon", "status"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: status text: {output:?}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        serde_json::from_str::<serde_json::Value>(stdout.trim()).is_err(),
        "{case}: status text must not print JSON: {stdout:?}"
    );
    for key in STATUS_KEYS {
        assert!(
            stdout.contains(key),
            "{case}: status text must name {key}: {stdout:?}"
        );
    }
    assert!(
        stdout.lines().all(|line| line.starts_with("  ")),
        "{case}: the default mode is indented text: {stdout:?}"
    );

    sandbox.shutdown().expect("checked test cleanup");
}

/// Both modes share one error path: `--json` changes stdout, never the fact that a
/// failure is one JSON object on stderr with an empty stdout.
fn a_failure_is_json_on_stderr_with_stdout_empty(case: &str) {
    let sandbox = Sandbox::new("status-output-failure");
    sandbox.own_slot();

    let output = sandbox.run(&["daemon", "stop"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a stop without a daemon fails: {output:?}"
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: stdout stays empty on failure: {output:?}"
    );
    let error = common::stderr_json(&output);
    assert_eq!(
        error["kind"],
        serde_json::json!("daemon-not-running"),
        "{case}: {error}"
    );

    sandbox.shutdown().expect("checked test cleanup");
}

const EXPECTED_DEVICE_SETUP_GUIDANCE: &str = concat!(
    "the package was written and verified; this confirms the package, not that new channels are \
     usable\n",
    "restart the board for an added or changed board carrier to take effect\n",
);

/// `device setup` has one JSON object and one indented-text shape: the model (as
/// `dut`), the board, the published path and the integer size, nothing else. The
/// board is the binding, so there is no host file member to print. Both modes add
/// the same publication and board-restart guidance on stderr.
///
/// The renderer is a pure function of its result, so this case needs no sandbox and
/// owns no fixture.
fn device_setup_prints_one_object_or_indented_text(case: &str) {
    let result = SetupResult {
        dut: "lock".to_owned(),
        hw_id: "05B8FFD649769855".to_owned(),
        path: "/product/plugin.pkg".to_owned(),
        size: 239,
    };

    let mut json = Vec::new();
    let mut json_guidance = Vec::new();
    hand::output::device_setup_to(&mut json, &mut json_guidance, &result, true)
        .expect("JSON output");
    let stdout = String::from_utf8(json).expect("UTF-8");
    assert_eq!(
        stdout.trim().lines().count(),
        1,
        "{case}: device setup --json prints exactly one line: {stdout:?}"
    );
    let value: serde_json::Value = serde_json::from_str(stdout.trim()).expect("one JSON object");
    assert_eq!(
        value,
        serde_json::json!({
            "dut": "lock",
            "hw_id": "05B8FFD649769855",
            "path": "/product/plugin.pkg",
            "size": 239
        }),
        "{case}: {value}"
    );
    assert_eq!(
        sorted_keys(&value),
        ["dut", "hw_id", "path", "size"],
        "{case}: no other member: {value}"
    );
    assert!(
        value["size"].is_u64(),
        "{case}: size is an integer member: {value}"
    );

    let mut text = Vec::new();
    let mut text_guidance = Vec::new();
    hand::output::device_setup_to(&mut text, &mut text_guidance, &result, false)
        .expect("text output");
    let text = String::from_utf8(text).expect("UTF-8");
    assert_eq!(
        text, "  dut: lock\n  hw_id: 05B8FFD649769855\n  path: /product/plugin.pkg\n  size: 239\n",
        "{case}: device setup text mode"
    );
    assert!(
        serde_json::from_str::<serde_json::Value>(text.trim()).is_err(),
        "{case}: device setup text must not print JSON: {text:?}"
    );

    for (mode, guidance) in [
        ("--json", String::from_utf8(json_guidance).expect("UTF-8")),
        ("text", String::from_utf8(text_guidance).expect("UTF-8")),
    ] {
        assert_eq!(
            guidance, EXPECTED_DEVICE_SETUP_GUIDANCE,
            "{case}: {mode}: the same two-line publication and restart guidance"
        );
    }
}

/// Guidance on stderr follows the shared line-writer contract: a closed pipe
/// is ignored after stdout is written, and any other write failure reports
/// stderr as an internal error in both modes.
fn device_setup_guidance_handles_stderr_write_failures(case: &str) {
    struct DeniedWriter;
    impl std::io::Write for DeniedWriter {
        fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "denied",
            ))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let result = SetupResult {
        dut: "lock".to_owned(),
        hw_id: "05B8FFD649769855".to_owned(),
        path: "/product/plugin.pkg".to_owned(),
        size: 239,
    };

    for json in [true, false] {
        let mut out = Vec::new();
        let error = hand::output::device_setup_to(&mut out, &mut DeniedWriter, &result, json)
            .expect_err("a denied stderr fails");
        assert_eq!(
            error.payload().kind,
            ErrorKind::Internal,
            "{case}: json={json}"
        );
        assert!(
            error
                .payload()
                .message
                .starts_with("cannot write to stderr: "),
            "{case}: json={json}: {}",
            error.payload().message
        );

        let (reader, mut pipe) = std::io::pipe().expect("a pipe");
        drop(reader);
        let mut out = Vec::new();
        hand::output::device_setup_to(&mut out, &mut pipe, &result, json)
            .expect("a closed stderr pipe is ignored");
        assert!(
            !out.is_empty(),
            "{case}: json={json}: stdout still rendered"
        );
    }
}

/// `daemon status` renders both modes for one nothing-running answer, its failure
/// is one JSON object on stderr whatever the mode, and `device setup` prints one
/// object or indented text - the three renderer shapes that need no daemon.
#[test]
fn status_and_setup_print_one_rendering_per_mode() {
    let cases: [Check; 4] = [
        (
            "the status renderer",
            the_status_renderer_prints_one_rendering_per_mode,
        ),
        (
            "a status failure",
            a_failure_is_json_on_stderr_with_stdout_empty,
        ),
        (
            "the device setup renderer",
            device_setup_prints_one_object_or_indented_text,
        ),
        (
            "device setup guidance write failures",
            device_setup_guidance_handles_stderr_write_failures,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

fn implicit(hw_id: &str) -> serde_json::Value {
    serde_json::json!({
        "dut": hw_id,
        "hw_id": hw_id,
        "online": true,
        "configured": false
    })
}

fn configured(alias: &str, hw_id: &str, online: bool) -> serde_json::Value {
    serde_json::json!({
        "dut": alias,
        "hw_id": hw_id,
        "online": online,
        "configured": true
    })
}

/// A discovered list: JSON is one `{"devices":[...]}` object and the default is one
/// table with the four headers, both sorted by `dut` even when the daemon answers
/// unsorted, with `yes`/`no` and `configured`/`implicit`.
fn a_discovered_list_is_rendered_in_both_modes(case: &str) {
    let sandbox = Sandbox::new("device-output-list");
    let unsorted = vec![
        configured("bench-lock", "1111111111111111", false),
        implicit("05B8FFD649769855"),
    ];
    let stand_in = StandIn::start(
        &sandbox,
        vec![
            DeviceAnswer::Devices(unsorted.clone()),
            DeviceAnswer::Devices(unsorted),
        ],
    );

    // A discovered list: JSON carries the discovered shape, sorted by dut.
    let json_output = sandbox.run(&["device", "list", "--json"]);
    assert_eq!(
        json_output.status.code(),
        Some(0),
        "{case}: device list --json failed: {}",
        String::from_utf8_lossy(&json_output.stderr)
    );
    let stdout = String::from_utf8_lossy(&json_output.stdout);
    assert_eq!(
        stdout.trim().lines().count(),
        1,
        "{case}: device list --json must print exactly one line: {stdout:?}"
    );
    let value: serde_json::Value = serde_json::from_str(stdout.trim()).expect("one JSON object");
    assert_eq!(
        value,
        serde_json::json!({"devices": [
            implicit("05B8FFD649769855"),
            configured("bench-lock", "1111111111111111", false),
        ]}),
        "{case}: JSON carries exactly the discovered shape, sorted by dut"
    );

    // The same list as one table.
    let table_output = sandbox.run(&["device", "list"]);
    assert_eq!(
        table_output.status.code(),
        Some(0),
        "{case}: device list failed: {}",
        String::from_utf8_lossy(&table_output.stderr)
    );
    let table = String::from_utf8_lossy(&table_output.stdout);
    assert!(
        serde_json::from_str::<serde_json::Value>(table.trim()).is_err(),
        "{case}: the default mode must not print JSON: {table:?}"
    );
    let header = table
        .lines()
        .find(|line| line.contains("DUT"))
        .expect("a DUT header");
    for column in ["HW_ID", "ONLINE", "SOURCE"] {
        assert!(
            header.contains(column),
            "{case}: the header must name {column}: {header}"
        );
    }
    let implicit_line = table
        .lines()
        .find(|line| line.contains("05B8FFD649769855"))
        .expect("the implicit DUT row");
    assert!(
        implicit_line.contains("yes") && implicit_line.contains("implicit"),
        "{case}: the online implicit row: {implicit_line}"
    );
    let configured_line = table
        .lines()
        .find(|line| line.contains("bench-lock"))
        .expect("the configured DUT row");
    assert!(
        configured_line.contains("no") && configured_line.contains("configured"),
        "{case}: the offline configured row: {configured_line}"
    );
    let implicit_at = table.find("05B8FFD649769855").expect("a position");
    let configured_at = table.find("bench-lock").expect("a position");
    assert!(
        implicit_at < configured_at,
        "{case}: rows are sorted by dut: {table}"
    );

    assert_eq!(
        stand_in.device_calls(),
        2,
        "{case}: one request per invocation, and no more"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// An empty successful result is not a failure, in either mode.
fn an_empty_list_is_success_in_both_modes(case: &str) {
    let sandbox = Sandbox::new("device-output-empty");
    let stand_in = StandIn::start(
        &sandbox,
        vec![
            DeviceAnswer::Devices(Vec::new()),
            DeviceAnswer::Devices(Vec::new()),
        ],
    );

    let json_output = sandbox.run(&["device", "list", "--json"]);
    assert_eq!(
        json_output.status.code(),
        Some(0),
        "{case}: an empty list --json: {json_output:?}"
    );
    assert_eq!(
        String::from_utf8_lossy(&json_output.stdout).trim(),
        r#"{"devices":[]}"#,
        "{case}: {}",
        String::from_utf8_lossy(&json_output.stdout)
    );

    let table_output = sandbox.run(&["device", "list"]);
    assert_eq!(
        table_output.status.code(),
        Some(0),
        "{case}: an empty list: {table_output:?}"
    );
    assert_eq!(
        String::from_utf8_lossy(&table_output.stdout).trim(),
        "No devices found.",
        "{case}: {}",
        String::from_utf8_lossy(&table_output.stdout)
    );

    assert_eq!(
        stand_in.device_calls(),
        2,
        "{case}: one request per invocation, and no more"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A structured daemon failure reaches stderr with its own kind, message and hint,
/// in both modes, and stdout stays empty.
fn a_discovery_failure_reaches_stderr_in_both_modes(case: &str) {
    let sandbox = Sandbox::new("device-output-discovery");
    let detail = "cannot enumerate USB serial interfaces";
    let discovery = serde_json::json!({
        "code": -32000,
        "message": "device discovery failed",
        "data": {
            "kind": "device-discovery-failed",
            "message": detail,
            "hint": "check USB metadata on this host"
        }
    });
    let stand_in = StandIn::start(
        &sandbox,
        vec![
            DeviceAnswer::Error(discovery.clone()),
            DeviceAnswer::Error(discovery),
        ],
    );

    for args in [&["device", "list"][..], &["device", "list", "--json"][..]] {
        let output = sandbox.run(args);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{case}: hand {args:?} must fail: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{case}: hand {args:?} leaves stdout empty on failure"
        );
        let error = stderr_json(&output);
        assert_eq!(
            error["kind"],
            serde_json::json!("device-discovery-failed"),
            "{case}: hand {args:?}: {error}"
        );
        assert_eq!(
            error["message"],
            serde_json::json!(detail),
            "{case}: hand {args:?}: {error}"
        );
        assert_eq!(
            error["hint"],
            serde_json::json!("check USB metadata on this host"),
            "{case}: hand {args:?}: {error}"
        );
    }

    assert_eq!(
        stand_in.device_calls(),
        2,
        "{case}: one request per invocation, and no more"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A configuration failure is forwarded unchanged as well, so the two domain kinds
/// are distinguishable end to end.
fn a_configuration_failure_is_forwarded_unchanged(case: &str) {
    let sandbox = Sandbox::new("device-output-config");
    let config_detail = "duplicate hw_id in a.json and b.json";
    let config = serde_json::json!({
        "code": -32000,
        "message": "invalid identity configuration",
        "data": {
            "kind": "config-invalid",
            "message": config_detail,
            "hint": "edit one of the two files"
        }
    });
    let stand_in = StandIn::start(&sandbox, vec![DeviceAnswer::Error(config)]);

    let output = sandbox.run(&["device", "list", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a config failure: {output:?}"
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a config failure stays empty on stdout"
    );
    let error = stderr_json(&output);
    assert_eq!(
        error["kind"],
        serde_json::json!("config-invalid"),
        "{case}: {error}"
    );
    assert_eq!(
        error["message"],
        serde_json::json!(config_detail),
        "{case}: {error}"
    );
    assert_eq!(
        error["hint"],
        serde_json::json!("edit one of the two files"),
        "{case}: {error}"
    );

    assert_eq!(
        stand_in.device_calls(),
        1,
        "{case}: one request per invocation, and no more"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// Every scripted `device.list` answer is rendered in both modes, and every
/// failure keeps its kind, message and hint on stderr with stdout empty.
#[test]
fn device_list_renders_every_scripted_answer_in_both_modes() {
    let cases: [Check; 4] = [
        (
            "a discovered list",
            a_discovered_list_is_rendered_in_both_modes,
        ),
        ("an empty list", an_empty_list_is_success_in_both_modes),
        (
            "a discovery failure",
            a_discovery_failure_reaches_stderr_in_both_modes,
        ),
        (
            "a configuration failure",
            a_configuration_failure_is_forwarded_unchanged,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// `call` prints all eight facts in text mode, with `injected` present whether it
/// is true or false, and the function's output after a `stdout:` line.
#[test]
fn call_text_mode_prints_all_eight_facts_and_injected() {
    for injected in [true, false] {
        let sandbox = Sandbox::new(&format!("call-output-{injected}"));
        let _stand_in = ControlStandIn::start_with_run(
            &sandbox,
            ControlAnswer::UnknownMethod,
            ControlAnswer::UnknownMethod,
            ControlAnswer::UnknownMethod,
            ControlAnswer::Result(serde_json::json!({
                "hw_id": "05B8FFD649769855",
                "function": "step",
                "source": "local",
                "document": "/bench/plugin.json",
                "script": "/bench/actions.py",
                "stdout": "hello\n",
                "truncated": false,
                "injected": injected,
            })),
        );

        let output = sandbox.run(&["call", "step", "--device", "05B8FFD649769855"]);
        assert_eq!(
            output.status.code(),
            Some(0),
            "hand call injected={injected} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8_lossy(&output.stdout);
        for fact in [
            "  hw_id: 05B8FFD649769855\n",
            "  function: step\n",
            "  source: local\n",
            "  document: /bench/plugin.json\n",
            "  script: /bench/actions.py\n",
            "  truncated: false\n",
            "  stdout:\n",
        ] {
            assert!(
                text.contains(fact),
                "injected={injected}: the text must carry {fact:?}: {text}"
            );
        }
        let injected_line = format!("  injected: {injected}\n");
        assert!(
            text.contains(&injected_line),
            "injected={injected}: injected is always present and spelled true/false: {text}"
        );
        assert!(
            text.ends_with("hello\n"),
            "injected={injected}: the capture follows stdout: {text}"
        );
        assert!(
            serde_json::from_str::<serde_json::Value>(text.trim()).is_err(),
            "injected={injected}: the default mode must not print JSON: {text:?}"
        );
        sandbox.shutdown().expect("checked test cleanup");
    }
}
