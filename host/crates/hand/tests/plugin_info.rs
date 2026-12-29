mod common;

use common::HW_ID;

use std::path::PathBuf;

use common::{stderr_json, ControlAnswer, ControlStandIn, Sandbox};
use hand_contracts::Bytes;
use hand_test_support::fixtures::package;
use serde_json::{json, Value};

const PACKAGE_PATH: &str = "/product/plugin.pkg";

type Check = (&'static str, fn(&str));

fn tree() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../openspec/fixtures/plugin-package/tree")
}

fn canonical_package() -> Vec<u8> {
    std::fs::read(hand_test_support::fixtures::plugin_pkg()).expect("the canonical package")
}

fn canonical_document() -> PathBuf {
    tree().join("plugin.json")
}

fn canonical_sources() -> (Vec<u8>, Vec<u8>) {
    let tree = tree();
    (
        std::fs::read(tree.join("plugin.json")).expect("the fixture document"),
        std::fs::read(tree.join("actions.py")).expect("the fixture script"),
    )
}

fn published(bytes: &[u8]) -> ControlAnswer {
    let data = Bytes::from_bytes(bytes);
    ControlAnswer::Result(json!({
        "hw_id": HW_ID,
        "path": PACKAGE_PATH,
        "data": data.as_str(),
    }))
}

fn refused(kind: &str, message: &str) -> ControlAnswer {
    refused_with(kind, message, Value::Null)
}

fn refused_with(kind: &str, message: &str, hint: Value) -> ControlAnswer {
    let mut data = json!({"kind": kind, "message": message});
    if !hint.is_null() {
        data["hint"] = hint;
    }
    ControlAnswer::Error(json!({
        "code": -32000,
        "message": "a domain failure",
        "data": data,
    }))
}

fn stand_in(sandbox: &Sandbox, read: ControlAnswer) -> ControlStandIn {
    ControlStandIn::start_with_read(
        sandbox,
        ControlAnswer::UnknownMethod,
        ControlAnswer::UnknownMethod,
        read,
    )
}

fn run_info(sandbox: &Sandbox, device: &str, json_mode: bool) -> std::process::Output {
    let mut args = vec!["plugin", "info", "--device", device];
    if json_mode {
        args.push("--json");
    }
    sandbox.run(&args)
}

fn read_request(stand_in: &ControlStandIn) -> Value {
    stand_in
        .requests()
        .into_iter()
        .find(|request| request["method"] == json!("device.read"))
        .expect("a read request crossed the wire")
}

/// The canonical package is reported with its pinned layout, after one
/// `device.read` on the board's session and nothing else.
fn reports_the_canonical_package(case: &str) {
    let sandbox = Sandbox::new("plugin-info-canonical");
    let stand_in = stand_in(&sandbox, published(&canonical_package()));

    let output = run_info(&sandbox, HW_ID, true);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: plugin info failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.trim().lines().count(),
        1,
        "{case}: --json prints exactly one line: {stdout:?}"
    );
    let value: Value = serde_json::from_str(stdout.trim()).expect("one JSON object");
    assert_eq!(
        value,
        json!({
            "hw_id": HW_ID,
            "path": PACKAGE_PATH,
            "package": {
                "total_bytes": 395,
                "sections": [
                    { "type": 1, "name": "manifest", "offset": 52, "length": 210 },
                    { "type": 2, "name": "script", "offset": 264, "length": 87 },
                    { "type": 3, "name": "channels", "offset": 352, "length": 43 },
                ]
            }
        }),
        "{case}: the package object is the check's, with no size, dut or document member"
    );

    let request = read_request(&stand_in);
    assert_eq!(
        request["params"],
        json!({"device": HW_ID, "path": PACKAGE_PATH}),
        "{case}: the read names the board as `device` and the fixed published path"
    );
    let requests = stand_in.requests();
    let methods: Vec<&str> = requests
        .iter()
        .filter_map(|request| request["method"].as_str())
        .collect();
    assert!(
        !methods.contains(&"device.provision"),
        "{case}: the command only reads: {methods:?}"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// A type this version does not name is reported with its own span and no `name`,
/// beside the manifest and script it keeps.
fn reports_an_unknown_type_without_a_name(case: &str) {
    let sandbox = Sandbox::new("plugin-info-unknown-type");
    let (manifest, script) = canonical_sources();
    let composed = package(&[
        (1, &manifest),
        (2, &script),
        (3, b"\x80"),
        (4, b"\xde\xad\xbe\xef"),
    ]);
    let stand_in = stand_in(&sandbox, published(&composed));

    let output = run_info(&sandbox, HW_ID, true);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: an unknown type is reported, not refused: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).expect("one JSON object");
    assert_eq!(
        value["package"]["sections"],
        json!([
            { "type": 1, "name": "manifest", "offset": 64, "length": manifest.len() },
            { "type": 2, "name": "script", "offset": 276, "length": script.len() },
            { "type": 3, "name": "channels", "offset": 364, "length": 1 },
            { "type": 4, "offset": 368, "length": 4 },
        ]),
        "{case}: the unknown section keeps its type, offset and length and has no name"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// The reported `package` object is exactly the one the check prints for the same
/// document, because both are rendered from the same layout type.
fn the_package_object_equals_the_checks(case: &str) {
    let sandbox = Sandbox::new("plugin-info-against-check");
    let stand_in = stand_in(&sandbox, published(&canonical_package()));

    let document = canonical_document();
    let check = sandbox.run(&[
        "plugin",
        "check",
        document.to_str().expect("a path"),
        "--json",
    ]);
    assert_eq!(
        check.status.code(),
        Some(0),
        "{case}: plugin check failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );
    let check: Value = serde_json::from_slice(&check.stdout).expect("one JSON object");

    let output = run_info(&sandbox, HW_ID, true);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: plugin info failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let info: Value = serde_json::from_slice(&output.stdout).expect("one JSON object");

    let mut keys: Vec<&str> = info
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["hw_id", "package", "path"],
        "{case}: the object carries no size, dut or document member"
    );
    assert_eq!(
        info["package"], check["package"],
        "{case}: the two commands report one package one way"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// Without `--json` the same facts are indented text, never JSON.
fn text_mode_prints_the_same_facts(case: &str) {
    let sandbox = Sandbox::new("plugin-info-text");
    let stand_in = stand_in(&sandbox, published(&canonical_package()));

    let output = run_info(&sandbox, HW_ID, false);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: plugin info failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        serde_json::from_str::<Value>(stdout.trim()).is_err(),
        "{case}: the default mode must not print JSON: {stdout:?}"
    );
    for expected in [
        format!("  hw_id: {HW_ID}"),
        format!("  path: {PACKAGE_PATH}"),
        "  package.total_bytes: 395".to_owned(),
        "  package.section: type 1 name manifest offset 52 length 210".to_owned(),
        "  package.section: type 2 name script offset 264 length 87".to_owned(),
        "  package.section: type 3 name channels offset 352 length 43".to_owned(),
    ] {
        assert!(
            stdout.contains(&expected),
            "{case}: the text must carry `{expected}`: {stdout:?}"
        );
    }
    assert!(
        stdout.lines().all(|line| line.starts_with("  ")),
        "{case}: the default mode is indented text: {stdout:?}"
    );
    assert!(
        output.stderr.is_empty(),
        "{case}: a read warns about nothing: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

fn refuses_a_package(case: &str, rule: &str, bytes: &[u8]) {
    let sandbox = Sandbox::new("plugin-info-refused-package");
    let stand_in = stand_in(&sandbox, published(bytes));

    let output = run_info(&sandbox, HW_ID, true);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a refused package fails: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a refused package prints nothing on stdout: {:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("config-invalid"), "{case}: {error}");
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains(PACKAGE_PATH),
        "{case}: the failure names the path: {message}"
    );
    assert!(
        message.contains(rule),
        "{case}: the failure names the rule: {message}"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// A board that stores no file answers `config-invalid`, names the path, hints at
/// the command that publishes it and leaves stdout empty.
fn a_board_with_no_file_is_config_invalid(case: &str) {
    let sandbox = Sandbox::new("plugin-info-no-file");
    let hint = format!("run `hand device setup --from <FILE> --device {HW_ID}` to publish it");
    let stand_in = stand_in(
        &sandbox,
        refused_with(
            "config-invalid",
            "cannot read /product/plugin.pkg from board 05B8FFD649769855: the board stores no \
             file at that path",
            json!(hint),
        ),
    );

    let output = run_info(&sandbox, HW_ID, true);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a board with no file fails: {output:?}"
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failure prints no stdout"
    );
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("config-invalid"), "{case}: {error}");
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.contains(PACKAGE_PATH)),
        "{case}: the failure names the path: {error}"
    );
    let reported_hint = error["hint"]
        .as_str()
        .expect("the absence suggests a next step");
    assert!(
        reported_hint.contains(&format!("hand device setup --from <FILE> --device {HW_ID}")),
        "{case}: the hint names the publishing command: {reported_hint}"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// A failed exchange without a board answer keeps `channel-offline` and names the
/// board and the reason.
fn an_exchange_failure_is_channel_offline(case: &str) {
    let sandbox = Sandbox::new("plugin-info-offline");
    let stand_in = stand_in(
        &sandbox,
        refused(
            "channel-offline",
            "cannot read /product/plugin.pkg from board 05B8FFD649769855: no response within \
             1000 ms",
        ),
    );

    let output = run_info(&sandbox, HW_ID, false);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a failed exchange fails the command: {output:?}"
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failure prints no stdout"
    );
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("channel-offline"), "{case}: {error}");
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains(HW_ID),
        "{case}: the failure names the board: {message}"
    );
    assert!(
        message.contains("no response within 1000 ms"),
        "{case}: the failure names the reason: {message}"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// A selector that names no board is `channel-not-found` with the selector rule's
/// message and hint, which `device.read` decides for every caller: the selector is
/// an `hw_id`, and the CLI forwards it without resolving anything.
fn an_unknown_board_is_channel_not_found(case: &str) {
    let sandbox = Sandbox::new("plugin-info-no-board");
    let message =
        format!("no board matches `{HW_ID}`: it is not the hw_id of a board that enumerates");
    let hint = "name one board with `--device <hw_id>`; `hand device list` reports the boards \
                that enumerate";
    let stand_in = stand_in(
        &sandbox,
        refused_with("channel-not-found", &message, json!(hint)),
    );

    let output = run_info(&sandbox, HW_ID, false);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: an unknown board fails the command: {output:?}"
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failure prints no stdout"
    );
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("channel-not-found"), "{case}: {error}");
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains(HW_ID),
        "{case}: the daemon's message names the selector: {message}"
    );
    let hint = error["hint"].as_str().expect("a hint");
    assert!(hint.contains("hw_id"), "{case}: {hint}");
    assert!(
        hint.contains("--device"),
        "{case}: the hint names the selector flag: {hint}"
    );
    assert!(
        !hint.contains("alias"),
        "{case}: the selector is an hw_id, never an alias: {hint}"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// A daemon older than `device.read` is `ipc-unavailable` naming the method, and
/// prints nothing on stdout.
fn an_older_daemon_is_named(case: &str) {
    let sandbox = Sandbox::new("plugin-info-older-daemon");
    let stand_in = stand_in(&sandbox, ControlAnswer::UnknownMethod);

    let output = run_info(&sandbox, HW_ID, true);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: an older daemon fails the command: {output:?}"
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failure prints no stdout"
    );
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("ipc-unavailable"), "{case}: {error}");
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.contains("device.read")),
        "{case}: the failure names the method: {error}"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// Both output modes report the pinned package, the check's own object and the
/// sections this version cannot name.
#[test]
fn plugin_info_reports_the_package_in_both_modes() {
    let cases: [Check; 4] = [
        ("the canonical package", reports_the_canonical_package),
        (
            "the canonical package as text",
            text_mode_prints_the_same_facts,
        ),
        (
            "the canonical package against the check",
            the_package_object_equals_the_checks,
        ),
        (
            "an unknown section type",
            reports_an_unknown_type_without_a_name,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// Every refusal keeps its own kind, message and hint, and prints no stdout.
#[test]
fn plugin_info_forwards_each_refusal_kind() {
    let canonical = canonical_package();
    let mut missing_script = canonical.clone();
    missing_script[28..32].copy_from_slice(&3_u32.to_le_bytes());
    let mut padding = canonical.clone();
    padding[262] = 1;
    let refused_packages: [(&str, &str, Vec<u8>); 3] = [
        (
            "a truncated package",
            "total_len does not equal the file length",
            canonical[..canonical.len() - 1].to_vec(),
        ),
        (
            "a package without its script",
            "section type 2 appears 0 times",
            missing_script,
        ),
        (
            "a package with non-zero padding",
            "non-zero padding between sections",
            padding,
        ),
    ];
    for (case, rule, bytes) in refused_packages {
        refuses_a_package(case, rule, &bytes);
    }

    let cases: [Check; 4] = [
        (
            "a board with no file",
            a_board_with_no_file_is_config_invalid,
        ),
        ("a failed exchange", an_exchange_failure_is_channel_offline),
        ("an unknown board", an_unknown_board_is_channel_not_found),
        ("an older daemon", an_older_daemon_is_named),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// A malformed `--device` is an argument error: no endpoint is created, so no
/// daemon was involved.
#[test]
fn plugin_info_rejects_a_bad_device_before_any_daemon() {
    let sandbox = Sandbox::new("plugin-info-arguments");

    for device in [
        "05b8ffd649769855",
        "05B8FFD64976985",
        "05B8FFD6497698555",
        "05B8FFD64976985G",
        "not-a-hardware-id",
        "",
    ] {
        let output = run_info(&sandbox, device, true);
        assert_eq!(
            output.status.code(),
            Some(2),
            "hand plugin info --device {device:?} must be an argument error: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "hand plugin info --device {device:?} prints no stdout"
        );
    }
    sandbox.shutdown().expect("checked test cleanup");
}
