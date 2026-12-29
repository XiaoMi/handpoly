mod common;

use common::HW_ID;

use std::path::PathBuf;

use common::{stderr_json, ControlAnswer, ControlStandIn, Sandbox};
use hand_contracts::Bytes;
use hand_daemon::channel::config::prepare;
use hand_daemon::plugin::Plugin;
use hand_daemon::plugin_package::build;
use hand_test_support::fixtures::package;
use serde_json::{json, Value};

const PACKAGE_PATH: &str = "/product/plugin.pkg";

fn canonical_package() -> Vec<u8> {
    std::fs::read(hand_test_support::fixtures::plugin_pkg()).expect("the canonical package")
}

fn published(hw_id: &str, bytes: &[u8]) -> ControlAnswer {
    let data = Bytes::from_bytes(bytes);
    ControlAnswer::Result(json!({
        "hw_id": hw_id,
        "path": PACKAGE_PATH,
        "data": data.as_str(),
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

fn read_requests(stand_in: &ControlStandIn) -> Vec<Value> {
    stand_in
        .requests()
        .into_iter()
        .filter(|request| request["method"] == json!("device.read"))
        .collect()
}

fn out_directory(sandbox: &Sandbox) -> PathBuf {
    sandbox.root().join("out")
}

fn run_dump(sandbox: &Sandbox, args: &[&str]) -> std::process::Output {
    let mut full = vec!["device", "dump"];
    full.extend_from_slice(args);
    sandbox.run(&full)
}

/// `--device` is forwarded verbatim - the CLI never resolves a selector, so an
/// opaque string leaves as typed - and the report names the board the answer
/// resolved it to.
#[test]
fn a_selector_is_forwarded_verbatim_and_the_answer_names_the_board() {
    let sandbox = Sandbox::new("device-dump-selector");
    let stand_in = stand_in(&sandbox, published(HW_ID, &canonical_package()));

    let output = run_dump(
        &sandbox,
        &["--to", "out", "--device", "front-lock", "--json"],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "device dump failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).expect("one JSON object");
    assert_eq!(
        value["hw_id"],
        json!(HW_ID),
        "the report carries the resolved hardware ID, not the typed selector"
    );

    let requests = read_requests(&stand_in);
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(
        requests[0]["params"],
        json!({"device": "front-lock", "path": PACKAGE_PATH}),
        "the selector travels as typed, in the selector member"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A package built from a cwd-local `.hand` document with a no-channel target
/// exports and rebuilds byte for byte, with one selectorless read.
#[test]
fn a_cwd_local_hand_document_exports_and_rebuilds_byte_exactly() {
    let sandbox = Sandbox::new("device-dump-local-hand");
    let hand = sandbox.root().join(".hand");
    std::fs::create_dir_all(&hand).expect("a .hand directory");
    let local = hand.join("plugin.json");
    let manifest = json!({
        "model": "local-lock",
        "script": "actions.py",
        "download": {"targets": [
            {"name": "app", "command": ["prog", "{image}"], "image": "app.bin"},
        ]},
    })
    .to_string();
    std::fs::write(&local, &manifest).expect("a cwd-local document");
    let script = b"def power_on():\n    return 0\n";
    std::fs::write(hand.join("actions.py"), script).expect("a cwd-local script");

    let prepared = prepare(&local).expect("the daemon's own rules accept the local source");
    assert_eq!(prepared.model(), "local-lock");
    let package = prepared.package().to_vec();
    let stand_in = stand_in(&sandbox, published(HW_ID, &package));

    let output = run_dump(&sandbox, &["--to", "out", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "device dump failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "a successful dump warns about nothing: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let directory = out_directory(&sandbox);
    let document = directory.join("plugin.json");
    assert_eq!(
        std::fs::read(&document).expect("the written manifest"),
        manifest.as_bytes(),
        "the manifest is the local document's own bytes"
    );
    assert_eq!(
        std::fs::read(directory.join("actions.py")).expect("the written script"),
        script,
        "the script is the local script's own bytes"
    );

    let requests = read_requests(&stand_in);
    assert_eq!(requests.len(), 1, "one read crosses the wire: {requests:?}");
    assert_eq!(
        requests[0]["params"],
        json!({"path": PACKAGE_PATH}),
        "a selectorless dump carries no selector member"
    );

    let value: Value = serde_json::from_slice(&output.stdout).expect("one JSON object");
    assert_eq!(
        value["size"],
        json!(package.len()),
        "the report carries the package's byte length"
    );

    let check = sandbox.run(&[
        "plugin",
        "check",
        document.to_str().expect("a path"),
        "--json",
    ]);
    assert_eq!(
        check.status.code(),
        Some(0),
        "plugin check on the export failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );
    let rebuilt =
        build(&Plugin::load(&document).expect("the export loads")).expect("the export rebuilds");
    assert_eq!(
        rebuilt, package,
        "the rebuilt package is the board's file, byte for byte"
    );

    let exported = Plugin::load(&document).expect("the export loads");
    let targets = &exported.download().expect("the download block").targets;
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].name, "app");
    assert_eq!(
        targets[0].channel, None,
        "a no-channel target stays channel-free"
    );
    assert_eq!(
        targets[0].image.as_deref(),
        Some(directory.join("app.bin").as_path()),
        "the image resolves against the exported document's own directory"
    );

    let mut entries: Vec<String> = std::fs::read_dir(&directory)
        .expect("the dump directory")
        .map(|entry| {
            entry
                .expect("a directory entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    entries.sort();
    assert_eq!(entries, ["actions.py", "plugin.json"]);
    sandbox.shutdown().expect("checked test cleanup");
}

/// A `--to` that names an existing regular file is refused before any endpoint is
/// resolved, so no request crosses the wire and the file is untouched.
#[test]
fn a_to_that_is_a_regular_file_is_refused_before_any_request() {
    let sandbox = Sandbox::new("device-dump-to-a-file");
    let target = sandbox.root().join("notes.txt");
    std::fs::write(&target, b"not a directory").expect("a regular file");
    let stand_in = stand_in(&sandbox, published(HW_ID, &canonical_package()));

    let output = run_dump(
        &sandbox,
        &["--to", target.to_str().expect("a path"), "--json"],
    );
    assert_eq!(
        output.status.code(),
        Some(1),
        "a regular file is not a dump directory: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "a failure prints no stdout: {:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("config-invalid"), "{error}");
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.contains(&target.display().to_string())),
        "the failure names the path: {error}"
    );
    assert_eq!(
        std::fs::read(&target).expect("the file is untouched"),
        b"not a directory"
    );
    assert!(
        read_requests(&stand_in).is_empty(),
        "no request crosses the wire for a refused --to"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A shared script outside the document's directory is refused by the path rule,
/// and the dump directory is never created.
#[test]
fn a_script_outside_the_directory_is_refused_and_creates_nothing() {
    let sandbox = Sandbox::new("device-dump-shared-script");
    let manifest = br#"{"model":"lock","script":"../shared/actions.py"}"#;
    let package = package(&[(1, manifest), (2, b"import time\n"), (3, b"\x80")]);
    let _stand_in = stand_in(&sandbox, published(HW_ID, &package));

    let output = run_dump(&sandbox, &["--to", "out", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "a script outside the dump directory is refused: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty(), "a failure prints no stdout");
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("config-invalid"), "{error}");
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains("../shared/actions.py"),
        "the failure names the declared script: {message}"
    );
    assert!(
        message.contains(PACKAGE_PATH),
        "the failure names the package it came from: {message}"
    );
    assert!(
        !out_directory(&sandbox).exists(),
        "a refused package creates no directory: {:?}",
        out_directory(&sandbox)
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A document the rules refuse - `model` declared twice - is `config-invalid`
/// naming the package, and nothing is written.
#[test]
fn a_repeated_model_is_refused_and_writes_nothing() {
    let sandbox = Sandbox::new("device-dump-repeated-model");
    let manifest = br#"{"model":"lock","model":"key","script":"actions.py"}"#;
    let package = package(&[(1, manifest), (2, b"import time\n"), (3, b"\x80")]);
    let _stand_in = stand_in(&sandbox, published(HW_ID, &package));

    let output = run_dump(&sandbox, &["--to", "out", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "a repeated member is refused: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty(), "a failure prints no stdout");
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("config-invalid"), "{error}");
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains(PACKAGE_PATH),
        "the failure names the package: {message}"
    );
    assert!(
        message.contains("model"),
        "the failure names the repeated member: {message}"
    );
    assert!(
        !out_directory(&sandbox).exists(),
        "a refused document creates no directory: {:?}",
        out_directory(&sandbox)
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A board that stores no package answers `path-unknown`, so the failure is the
/// daemon's `config-invalid` with its publishing hint; stdout stays empty and the
/// dump directory is never created.
#[test]
fn a_forwarded_path_unknown_keeps_its_hint_and_creates_nothing() {
    let sandbox = Sandbox::new("device-dump-nothing-published");
    let hint = format!("run `hand device setup --from <FILE> --device {HW_ID}` to publish it");
    let _stand_in = stand_in(
        &sandbox,
        ControlAnswer::Error(json!({
            "code": -32000,
            "message": "device read failed",
            "data": {
                "kind": "config-invalid",
                "message": format!(
                    "cannot read {PACKAGE_PATH} from board {HW_ID}: the board stores no file at \
                     that path"
                ),
                "hint": hint,
            }
        })),
    );

    let output = run_dump(&sandbox, &["--to", "out", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "a forwarded failure fails the dump: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty(), "a failure prints no stdout");
    let error = stderr_json(&output);
    assert_eq!(
        error["kind"],
        json!("config-invalid"),
        "the daemon's kind is forwarded: {error}"
    );
    assert!(
        error["hint"]
            .as_str()
            .is_some_and(|hint| hint.contains("hand device setup --from")),
        "the daemon's hint is forwarded: {error}"
    );
    assert!(
        !out_directory(&sandbox).exists(),
        "a failed read creates no directory: {:?}",
        out_directory(&sandbox)
    );
    sandbox.shutdown().expect("checked test cleanup");
}
