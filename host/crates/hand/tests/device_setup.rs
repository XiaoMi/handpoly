mod common;

use common::HW_ID;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{stderr_json, ControlAnswer, ControlStandIn, Sandbox};
use hand_contracts::Bytes;
use hand_daemon::paths::readable;
use serde_json::{json, Value};

const PACKAGE_PATH: &str = "/product/plugin.pkg";

const CONFIRMED_SIZE: u64 = 239;

fn write_plugin(root: &Path, content: &Value) -> PathBuf {
    let directory = root.join(".hand");
    std::fs::create_dir_all(&directory).expect("a plugin directory");
    std::fs::write(directory.join("actions.py"), "import time\n").expect("a plugin script");
    let document = directory.join("plugin.json");
    std::fs::write(
        &document,
        serde_json::to_string(content).expect("a document"),
    )
    .expect("a plugin document");
    document
}

fn lock_plugin(root: &Path, channels: Value) -> PathBuf {
    write_plugin(
        root,
        &json!({
            "model": "lock",
            "script": "actions.py",
            "channels": channels,
            "download": {
                "targets": [{
                    "name": "main",
                    "channel": "serial:0",
                    "command": ["program", "{port}"],
                }],
            },
        }),
    )
}

fn run_setup(sandbox: &Sandbox, args: &[&str]) -> std::process::Output {
    sandbox
        .command()
        .args(["device", "setup"])
        .args(args)
        .output()
        .expect("device setup runs")
}

fn confirming(sandbox: &Sandbox) -> ControlStandIn {
    ControlStandIn::start(
        sandbox,
        ControlAnswer::UnknownMethod,
        ControlAnswer::Result(json!({
            "hw_id": HW_ID,
            "path": PACKAGE_PATH,
            "size": CONFIRMED_SIZE,
        })),
    )
}

/// The guidance both output modes add on stderr after a confirmed publish: the
/// package was written and verified, and an added or changed board carrier needs
/// a board restart before its channels are usable.
fn assert_publication_guidance(case: &str, stderr: &[u8]) {
    let stderr = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 2, "{case}: two guidance lines: {stderr:?}");
    assert!(
        lines[0].contains("package was written and verified")
            && lines[0].contains("not that new channels are usable"),
        "{case}: the first line confirms the package, not the channels: {stderr}"
    );
    assert!(
        lines[1].contains("restart the board") && lines[1].contains("board carrier"),
        "{case}: the second line requires a board restart: {stderr}"
    );
}

fn provision_requests(stand_in: &ControlStandIn) -> Vec<Value> {
    stand_in
        .requests()
        .into_iter()
        .filter(|request| request["method"] == json!("device.provision"))
        .collect()
}

fn entries(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(directory)
        .expect("the directory")
        .map(|entry| {
            entry
                .expect("a directory entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

fn scratch_layout() -> Vec<String> {
    [".hand", "config", "diagnostics"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn assert_the_provision_request(case: &str, request: &Value) {
    assert_eq!(
        request["params"]["hw_id"],
        json!(HW_ID),
        "{case}: {request}"
    );
    assert_eq!(
        request["params"]["path"],
        json!(PACKAGE_PATH),
        "{case}: {request}"
    );
    let encoded =
        serde_json::to_string(&request["params"]["data"]).expect("the base64 member encodes");
    let package: Bytes = serde_json::from_str(&encoded).expect("valid base64");
    let payload = package.decode().expect("valid base64");
    assert!(
        payload.starts_with(b"HPKG"),
        "{case}: the built package crossed the wire, got {} bytes",
        payload.len()
    );
}

fn device_setup_publishes_from_the_default_document(case: &str) {
    let sandbox = &Sandbox::new("device_setup_publishes_from_the_defaul");
    lock_plugin(
        sandbox.root(),
        json!([{"channel": "serial:0", "baud_rate": 921_600}]),
    );
    let stand_in = confirming(sandbox);

    let output = run_setup(sandbox, &["--device", HW_ID]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: device setup failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_publication_guidance(case, &output.stderr);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!(
            "  dut: lock\n  hw_id: {HW_ID}\n  path: {PACKAGE_PATH}\n  size: {CONFIRMED_SIZE}\n"
        ),
        "{case}: the default mode prints the four values as text, with the model as the dut"
    );

    assert_eq!(
        entries(sandbox.root()),
        scratch_layout(),
        "{case}: the working directory gained nothing: {:?}",
        entries(sandbox.root())
    );
    assert_eq!(
        entries(&sandbox.root().join(".hand")),
        ["actions.py", "plugin.json"],
        "{case}: the product directory is untouched: {:?}",
        entries(&sandbox.root().join(".hand"))
    );

    let request = provision_requests(&stand_in)
        .pop()
        .expect("a provision request crossed the wire");
    assert_the_provision_request(case, &request);
    sandbox.shutdown().expect("checked test cleanup");
}

fn device_setup_json_is_exactly_four_members(case: &str) {
    let sandbox = &Sandbox::new("device_setup_json_is_exactly_four_membe");
    lock_plugin(sandbox.root(), json!([]));
    let _stand_in = confirming(sandbox);

    let output = run_setup(sandbox, &["--device", HW_ID, "--json"]);
    assert_eq!(output.status.code(), Some(0), "{case}: {output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.trim().lines().count(),
        1,
        "{case}: --json prints exactly one line: {stdout:?}"
    );
    assert_eq!(
        stdout.trim(),
        format!(
            r#"{{"dut":"lock","hw_id":"{HW_ID}","path":"{PACKAGE_PATH}","size":{CONFIRMED_SIZE}}}"#
        ),
        "{case}: one object with the four members in that order"
    );
    let value: Value = serde_json::from_str(stdout.trim()).expect("one JSON object");
    assert!(
        value["size"].is_u64(),
        "{case}: size is an integer member, not a string: {value}"
    );
    let keys: Vec<&str> = value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        ["dut", "hw_id", "path", "size"],
        "{case}: no other member - no `file`, no alias: {value}"
    );
    assert_publication_guidance(case, &output.stderr);
    sandbox.shutdown().expect("checked test cleanup");
}

fn device_setup_runs_twice_and_publishes_both_times(case: &str) {
    let sandbox = &Sandbox::new("device_setup_runs_twice_and_publishes_bo");
    lock_plugin(
        sandbox.root(),
        json!([{"channel": "serial:0", "baud_rate": 921_600}]),
    );
    let stand_in = confirming(sandbox);

    let first = run_setup(sandbox, &["--device", HW_ID, "--json"]);
    assert_eq!(first.status.code(), Some(0), "{case}: {first:?}");
    let first_value: Value = serde_json::from_slice(&first.stdout).expect("the first run's object");

    let second = run_setup(sandbox, &["--device", HW_ID, "--json"]);
    assert_eq!(
        second.status.code(),
        Some(0),
        "{case}: a second identical run succeeds: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert_publication_guidance(case, &first.stderr);
    let second_value: Value =
        serde_json::from_slice(&second.stdout).expect("the second run's object");
    assert_publication_guidance(case, &second.stderr);
    assert_eq!(
        second_value, first_value,
        "{case}: the second run reports the same confirmed publish"
    );
    assert_eq!(
        provision_requests(&stand_in).len(),
        2,
        "{case}: a re-run publishes again instead of skipping the board"
    );
    assert_eq!(
        entries(sandbox.root()),
        scratch_layout(),
        "{case}: a re-run still writes nothing locally"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// Every successful run publishes and reports the confirmed answer, whether it
/// is the first run or a re-run.
#[test]
fn a_published_package_is_reported_from_the_confirmation() {
    device_setup_publishes_from_the_default_document("a text-mode publish");
    device_setup_json_is_exactly_four_members("a JSON publish");
    device_setup_runs_twice_and_publishes_both_times("a re-run");
}

fn a_download_target_publishes_only_the_manifest_and_script(case: &str) {
    let sandbox = &Sandbox::new("a_download_target_publishes_only_the_man");
    write_plugin(
        sandbox.root(),
        &json!({
            "model": "lock",
            "script": "actions.py",
            "channels": [{"channel": "serial:0", "baud_rate": 921_600}],
            "download": {"targets": [{
                "name": "app",
                "channel": "serial:0",
                "command": ["program", "{port}"],
                "image": "app.bin",
                "pre_download": "prepare",
            }]},
        }),
    );
    let stand_in = confirming(sandbox);
    let output = run_setup(sandbox, &["--device", HW_ID]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let requests = provision_requests(&stand_in);
    assert_eq!(
        requests.len(),
        1,
        "{case}: the run publishes the package once"
    );
    let encoded =
        serde_json::to_string(&requests[0]["params"]["data"]).expect("the base64 member encodes");
    let package: Bytes = serde_json::from_str(&encoded).expect("valid base64");
    let payload = package.decode().expect("valid base64");
    let layout = hand_daemon::plugin_package::inspect(&payload).expect("a valid package");
    let kinds: Vec<u32> = layout.sections.iter().map(|section| section.kind).collect();
    assert_eq!(
        kinds,
        [
            hand_daemon::plugin_package::MANIFEST_TYPE,
            hand_daemon::plugin_package::SCRIPT_TYPE,
            hand_daemon::plugin_package::CHANNELS_TYPE,
        ],
        "{case}: one manifest, one script and one channel section, and no image or target section"
    );

    let manifest = layout.sections[0];
    let start = manifest.offset as usize;
    let end = start + manifest.length as usize;
    let document: Value =
        serde_json::from_slice(&payload[start..end]).expect("the manifest is the document");
    assert!(
        document["download"]["targets"].is_array(),
        "{case}: the target data is the document's own bytes: {document}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

fn a_run_reports_the_daemon_answer(case: &str) {
    let sandbox = &Sandbox::new("a_run_reports_the_daemon_answer");
    lock_plugin(sandbox.root(), json!([]));
    let stand_in = ControlStandIn::start(
        sandbox,
        ControlAnswer::UnknownMethod,
        ControlAnswer::Result(json!({
            "hw_id": HW_ID,
            "path": PACKAGE_PATH,
            "size": 12_345
        })),
    );

    let output = run_setup(sandbox, &["--device", HW_ID, "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: the daemon's confirmation succeeds: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).expect("one JSON object"),
        json!({
            "dut": "lock",
            "hw_id": HW_ID,
            "path": PACKAGE_PATH,
            "size": 12_345
        }),
        "{case}: dut is the document's model, the rest comes from the answer"
    );

    let request = provision_requests(&stand_in)
        .pop()
        .expect("a provision request crossed the wire");
    assert_the_provision_request(case, &request);
    sandbox.shutdown().expect("checked test cleanup");
}

/// The package a run publishes holds exactly what the document declares: one
/// manifest with the document's own bytes, one script, and no image or target
/// section, and the reported facts come from the daemon's answer.
#[test]
fn a_published_package_is_the_documents_manifest_and_script() {
    a_download_target_publishes_only_the_manifest_and_script("a download target");
    a_run_reports_the_daemon_answer("the daemon's answer");
}

fn device_setup_rejects_a_malformed_device_before_reading_anything(case: &str) {
    let sandbox = &Sandbox::new("device_setup_rejects_a_malformed_device_");
    let plugin = lock_plugin(sandbox.root(), json!([]));
    let before = std::fs::read_to_string(&plugin).expect("the document");

    for device in [
        "05b8ffd649769855",
        "05B8FFD64976985",
        "05B8FFD6497698555",
        "05B8FFD64976985G",
        "not-a-hardware-id",
        "",
    ] {
        let output = run_setup(sandbox, &["--device", device]);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{case}: hand device setup --device {device:?} must be an argument error: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{case}: hand device setup --device {device:?} prints no stdout"
        );
        assert_eq!(
            std::fs::read_to_string(&plugin).expect("the document is untouched"),
            before,
            "{case}: the document is untouched"
        );
    }

    let output = run_setup(
        sandbox,
        &[
            "--from",
            "/nonexistent/plugin.json",
            "--device",
            "lowercase",
        ],
    );
    assert_eq!(
        output.status.code(),
        Some(2),
        "{case}: the parser decides before the document is read: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    sandbox.shutdown().expect("checked test cleanup");
}

fn the_removed_alias_flag_is_refused_by_the_parser(case: &str) {
    let sandbox = &Sandbox::new("the_removed_alias_flag_is_refused_by_th");
    lock_plugin(sandbox.root(), json!([]));

    for alias in ["bench-lock", ""] {
        let output = run_setup(sandbox, &["--device", HW_ID, "--alias", alias]);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{case}: --alias {alias:?} must be an argument error: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{case}: --alias {alias:?} prints no stdout"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("--alias"),
            "{case}: the parser names the removed flag: {stderr}"
        );
        assert!(
            serde_json::from_str::<Value>(stderr.trim()).is_err(),
            "{case}: --alias {alias:?} carries no structured kind: {stderr}"
        );
    }

    let stand_in = confirming(sandbox);
    for alias in ["bench-lock", ""] {
        let output = run_setup(sandbox, &["--device", HW_ID, "--alias", alias]);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{case}: --alias {alias:?} must still be an argument error: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            provision_requests(&stand_in).is_empty(),
            "{case}: --alias {alias:?} publishes nothing"
        );
    }
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

fn a_broken_or_missing_document_fails_before_a_daemon(case: &str) {
    let sandbox = &Sandbox::new("a_broken_or_missing_document_fails_befor");
    let stand_in = confirming(sandbox);

    let output = run_setup(sandbox, &["--device", HW_ID]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a missing document fails the setup: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failure prints no stdout"
    );
    let error = stderr_json(&output);
    assert_eq!(
        error["kind"],
        json!("config-invalid"),
        "{case}: a document fault keeps its own kind: {error}"
    );
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.contains(".hand/plugin.json")),
        "{case}: the failure names the default document: {error}"
    );
    assert_eq!(
        provision_requests(&stand_in).len(),
        0,
        "{case}: no daemon was asked to publish"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked first-scope cleanup");

    let sandbox = &Sandbox::new("a_broken_document_fails_before_a_daemon");
    let broken = sandbox.root().join(".hand").join("plugin.json");
    std::fs::create_dir_all(broken.parent().expect("a plugin directory"))
        .expect("a plugin directory");
    std::fs::write(&broken, "{ \"model\": ").expect("a broken document");

    let output = run_setup(sandbox, &["--device", HW_ID]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a broken document fails the setup: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failure prints no stdout"
    );
    let error = stderr_json(&output);
    assert_eq!(
        error["kind"],
        json!("config-invalid"),
        "{case}: a document fault keeps its own kind: {error}"
    );
    let named = readable(std::fs::canonicalize(&broken).expect("the broken document"));
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.contains(&named)),
        "{case}: the failure names the document: {error}"
    );

    let stand_in = confirming(sandbox);
    let output = run_setup(sandbox, &["--device", HW_ID]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a broken document still fails the setup: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        provision_requests(&stand_in).len(),
        0,
        "{case}: no daemon was asked to publish"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

fn a_document_the_loader_refuses_reaches_no_daemon(case: &str, channels: serde_json::Value) {
    let sandbox = &Sandbox::new("a_document_the_loader_refuses_reaches_no");
    let stand_in = confirming(sandbox);
    let plugin = write_plugin(
        sandbox.root(),
        &json!({
            "model": "lock",
            "script": "actions.py",
            "channels": channels,
        }),
    );

    let output = run_setup(sandbox, &["--device", HW_ID]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: the loader refuses the document: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failure prints no stdout"
    );
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("config-invalid"), "{case}: {error}");
    let named = readable(std::fs::canonicalize(&plugin).expect("the refused document"));
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.contains(&named)),
        "{case}: the failure names the document a caller must fix: {error}"
    );
    assert!(
        provision_requests(&stand_in).is_empty(),
        "{case}: no daemon was asked to publish"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// Every invocation the parser or the loader refuses exits before an endpoint
/// exists or a request is sent.
#[test]
fn a_rejected_setup_touches_neither_the_document_nor_an_endpoint() {
    device_setup_rejects_a_malformed_device_before_reading_anything("a malformed --device");
    the_removed_alias_flag_is_refused_by_the_parser("the removed --alias flag");
    a_broken_or_missing_document_fails_before_a_daemon("a missing or broken document");
    a_document_the_loader_refuses_reaches_no_daemon(
        "a document with a malformed locator",
        json!([{ "channel": "serial:00" }]),
    );
    a_document_the_loader_refuses_reaches_no_daemon(
        "a document with a repeated alias",
        json!([
            { "channel": "serial:0", "alias": "burn" },
            { "channel": "serial:1", "alias": "burn" }
        ]),
    );
    a_document_the_loader_refuses_reaches_no_daemon(
        "a document with an unusable alias",
        json!([
            { "channel": "serial:0", "alias": "" },
            { "channel": "serial:1", "alias": "a b" },
            { "channel": "swd:0", "alias": "swd:9" }
        ]),
    );
}

fn a_refused_put_is_forwarded(case: &str) {
    let sandbox = &Sandbox::new("a_refused_put_is_forwarded");
    let refused = "the board refused the put: store-full";
    let stand_in = ControlStandIn::start(
        sandbox,
        ControlAnswer::UnknownMethod,
        ControlAnswer::Error(json!({
            "code": -32000,
            "message": "device provisioning failed",
            "data": {"kind": "device-provision-failed", "message": refused}
        })),
    );
    lock_plugin(sandbox.root(), json!([]));

    let output = run_setup(sandbox, &["--device", HW_ID]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a refused put fails the setup: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failure prints no stdout"
    );
    let error = stderr_json(&output);
    assert_eq!(
        error["kind"],
        json!("device-provision-failed"),
        "{case}: {error}"
    );
    assert_eq!(
        error["message"],
        json!(refused),
        "{case}: the board's own message is forwarded"
    );
    assert_eq!(
        entries(sandbox.root()),
        scratch_layout(),
        "{case}: the working directory is unchanged"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

fn a_read_back_mismatch_names_the_path(case: &str) {
    let sandbox = &Sandbox::new("a_read_back_mismatch_names_the_path");
    let detail = format!("the bytes read back from {PACKAGE_PATH} differ from the package");
    let stand_in = ControlStandIn::start(
        sandbox,
        ControlAnswer::UnknownMethod,
        ControlAnswer::Error(json!({
            "code": -32000,
            "message": "device provisioning failed",
            "data": {"kind": "device-provision-failed", "message": detail}
        })),
    );
    lock_plugin(sandbox.root(), json!([]));

    let output = run_setup(sandbox, &["--device", HW_ID]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a mismatch fails the setup: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failure prints no stdout"
    );
    let error = stderr_json(&output);
    assert_eq!(
        error["kind"],
        json!("device-provision-failed"),
        "{case}: {error}"
    );
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.contains(PACKAGE_PATH)),
        "{case}: the failure names the published path: {error}"
    );
    assert_eq!(
        entries(sandbox.root()),
        scratch_layout(),
        "{case}: nothing is written when the bytes do not agree"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

fn an_enumeration_failure_keeps_device_discovery_failed(case: &str) {
    let sandbox = &Sandbox::new("an_enumeration_failure_keeps_device_disc");
    let stand_in = ControlStandIn::start(
        sandbox,
        ControlAnswer::UnknownMethod,
        ControlAnswer::Error(json!({
            "code": -32000,
            "message": "device discovery failed",
            "data": {
                "kind": "device-discovery-failed",
                "message": "cannot enumerate USB serial interfaces"
            }
        })),
    );
    lock_plugin(sandbox.root(), json!([]));

    let output = run_setup(sandbox, &["--device", HW_ID]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: an enumeration failure fails the command: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failure prints no stdout"
    );
    let error = stderr_json(&output);
    assert_eq!(
        error["kind"],
        json!("device-discovery-failed"),
        "{case}: {error}"
    );
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.contains("cannot enumerate")),
        "{case}: the host's reason survives: {error}"
    );
    assert_eq!(
        provision_requests(&stand_in).len(),
        1,
        "{case}: the request reached the daemon"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

fn an_older_daemon_is_reported_with_the_method_name(case: &str) {
    let sandbox = &Sandbox::new("an_older_daemon_is_reported_with_the_met");
    let stand_in = ControlStandIn::start(
        sandbox,
        ControlAnswer::UnknownMethod,
        ControlAnswer::UnknownMethod,
    );
    lock_plugin(sandbox.root(), json!([]));

    let output = run_setup(sandbox, &["--device", HW_ID]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: an older daemon fails the command: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failure prints no stdout"
    );
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("ipc-unavailable"), "{case}: {error}");
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains("device.provision"),
        "{case}: the failure names the method: {message}"
    );
    let hint = error["hint"].as_str().expect("a hint");
    assert!(
        hint.contains("hand daemon stop"),
        "{case}: the hint names the step that reaches this build: {hint}"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// Every daemon-facing failure keeps the kind the daemon answered with, and
/// writes nothing.
#[test]
fn every_daemon_failure_keeps_its_kind_and_writes_nothing() {
    a_refused_put_is_forwarded("a refused put");
    a_read_back_mismatch_names_the_path("a read-back mismatch");
    an_enumeration_failure_keeps_device_discovery_failed("an enumeration failure");
    an_older_daemon_is_reported_with_the_method_name("an older daemon");
}

/// A board with no control port is `device-provision-failed`, names the board and
/// the published path, leaves stdout empty and writes nothing locally, both when
/// the command starts its own daemon and when one already runs.
#[test]
fn no_port_reports_the_board_and_the_published_path() {
    let cold = Sandbox::new("device-setup-no-port");
    lock_plugin(cold.root(), json!([]));
    cold.own_slot();
    assert_eq!(
        cold.status()["running"],
        json!(false),
        "the cold case starts with no daemon"
    );
    assert_no_port(&cold, "the cold setup");
    assert_eq!(
        cold.status()["running"],
        json!(true),
        "the cold setup started the daemon it needed"
    );
    cold.shutdown().expect("checked test cleanup");

    let warm = Sandbox::new("device-setup-no-port-warm");
    lock_plugin(warm.root(), json!([]));
    let daemon = warm.foreground();
    assert_no_port(&warm, "an existing foreground daemon");
    assert_eq!(
        warm.status()["pid"],
        json!(u64::from(daemon.id())),
        "the command reached the daemon that already ran"
    );
    warm.shutdown().expect("checked test cleanup");
}

fn assert_no_port(sandbox: &Sandbox, case: &str) {
    let output = run_setup(sandbox, &["--device", HW_ID]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a board with no port fails the setup: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failure prints no stdout"
    );

    let error = stderr_json(&output);
    assert_eq!(
        error["kind"],
        json!("device-provision-failed"),
        "{case}: {error}"
    );
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains(HW_ID),
        "{case}: the failure names the board: {message}"
    );
    assert!(
        message.contains(PACKAGE_PATH),
        "{case}: the failure names the published path: {message}"
    );

    assert_eq!(
        entries(sandbox.root()),
        scratch_layout(),
        "{case}: a failed publish writes nothing locally: {:?}",
        entries(sandbox.root())
    );
}

/// The command sets no deadline of its own: a daemon that takes longer than any
/// fixed client budget still answers, and the command waits for it.
#[test]
fn a_slow_daemon_is_not_given_a_client_deadline() {
    let sandbox = Sandbox::new("device-setup-slow-daemon");
    lock_plugin(sandbox.root(), json!([]));
    let _stand_in = ControlStandIn::start_delayed(
        &sandbox,
        ControlAnswer::UnknownMethod,
        ControlAnswer::Result(json!({
            "hw_id": HW_ID,
            "path": PACKAGE_PATH,
            "size": 7
        })),
        Duration::from_millis(5_500),
    );

    let output = run_setup(&sandbox, &["--device", HW_ID, "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "the command waits for the daemon: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).expect("one JSON object");
    assert_eq!(value["size"], json!(7), "{value}");
    sandbox.shutdown().expect("checked test cleanup");
}
