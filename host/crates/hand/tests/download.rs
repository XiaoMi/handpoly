//! `hand download`: the command flashes through the lease's selected target.
//!
//! Every case runs the real `hand` binary against the stand-in daemon and a
//! scratch project under the sandbox, so the request order, the forwarded failure
//! kinds and both output modes are exercised end to end without a board, a REPL or
//! a serial port. What this file pins is the command's own decisions: the
//! `channel.lend` request it sends, how it renders the [`LendDocument`] the lease
//! answers with, which faults it decides locally after the grant, what it does with
//! a failing hook, a failing programmer and a failing release, and what it prints.
//! Board selection, document resolution and target selection are the daemon's
//! rules and are proven where they live; the fixture's `LendFromCwd` answer uses
//! the daemon's own loader and resolver without adding a second one here.
//!
//! Hooks are explicit: only the selected target's declared `pre_download` and
//! `post_download` are called. The fixture script may define functions with those
//! conventional names, and the command still skips the hook when the document
//! does not declare it.
//!
//! The programmer is the compiled std-only fake programmer from
//! `hand-test-support` (or a program name that does not exist), so the rendered
//! argv is observable: the child's report and argv record carry the port, the
//! baud rate and the image it was handed.

mod common;

use common::HW_ID;

use std::path::{Path, PathBuf};

use common::{
    capture_package, stderr_json, ControlAnswer, ControlStandIn, DownloadAnswers, DownloadLend,
    Sandbox,
};
use hand_contracts::{
    CallSource, ChannelLeasePort, ChannelLendResult, Download, LendDocument, SuccessEvidence,
    Target, METHOD_CHANNEL_LEND, METHOD_CHANNEL_LIST, METHOD_CHANNEL_RELEASE, METHOD_DAEMON_STATUS,
    METHOD_DEVICE_LIST, METHOD_DEVICE_RUN,
};
use hand_test_support::fixtures::{download_fake_programmer, read_argv_record};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::io::Read as _;
use std::process::Stdio;
use std::time::{Duration, Instant};

#[cfg(unix)]
const PORT: &str = "/dev/ttyUSB9";
#[cfg(windows)]
const PORT: &str = "COM19";
const LEASE: &str = "lease-7";
const MODEL: &str = "lock";
const TARGET: &str = "main";

/// A script that defines both conventional hook names.
///
/// Nothing here consults them: an omitted hook is skipped even when this script
/// would make a convention succeed.
const SCRIPT: &str = "def step():\n    return 0\n\ndef prepare():\n    return 0\n\ndef finish():\n    return 0\n\ndef pre_download():\n    return 0\n\ndef post_download():\n    return 0\n";

/// A script that defines neither hook.
const EMPTY_SCRIPT: &str = "def step():\n    return 0\n";

// ---- fixture helpers ----

/// Write the request-local product document and its script, returning the
/// document path.
fn stage(sandbox: &Sandbox, document: Value, script: &str) -> PathBuf {
    let directory = sandbox.root().join(".hand");
    std::fs::create_dir_all(&directory).expect("a product directory");
    std::fs::write(directory.join("actions.py"), script).expect("a product script");
    let path = directory.join("plugin.json");
    std::fs::write(
        &path,
        serde_json::to_string(&document).expect("a product document"),
    )
    .expect("a product document");
    path
}

/// Capture the board's published package from the document on disk.
fn capture(sandbox: &Sandbox, document: &Path) {
    sandbox.capture_package(capture_package(document).expect("a capturable product document"));
}

/// Replace only the request-local document.
///
/// The captured package stays the board's own facts, so a test can present a
/// local document the loader refuses without failing the fixture's own capture.
fn rewrite(sandbox: &Sandbox, document: Value) {
    std::fs::write(
        sandbox.root().join(".hand").join("plugin.json"),
        serde_json::to_string(&document).expect("a rewritten product document"),
    )
    .expect("a rewritten product document");
}

/// Remove the request-local document so the lease resolves the board source.
fn remove_document(sandbox: &Sandbox) {
    std::fs::remove_file(sandbox.root().join(".hand").join("plugin.json"))
        .expect("the request-local document is removed");
}

/// The image the target's `image` member names, beside the document.
fn write_image(sandbox: &Sandbox) -> PathBuf {
    let path = sandbox.root().join(".hand").join("blank.bin");
    std::fs::write(&path, b"blank image").expect("an image");
    path
}

/// One `download` block with the single target `main`.
fn one_target(body: Value) -> Value {
    let Value::Object(members) = body else {
        panic!("a target body is one JSON object");
    };
    let mut target = serde_json::Map::new();
    target.insert("name".to_owned(), json!(TARGET));
    target.extend(members);
    json!({ "targets": [Value::Object(target)] })
}

/// The fake programmer executable as one explicit command program.
fn programmer() -> String {
    download_fake_programmer()
        .expect("the native fake programmer")
        .display()
        .to_string()
}

/// A fake programmer that prints what it was rendered with.
fn reporting_programmer() -> Value {
    json!([programmer(), "{port}", "{baud_rate}", "{image}"])
}

/// The UART document one happy download uses: channel `serial:3` with alias
/// `burn`, one target `main` naming it and both hooks.
fn uart_document(command: Value) -> Value {
    json!({
        "model": MODEL,
        "script": "actions.py",
        "channels": [{"channel": "serial:3", "alias": "burn", "baud_rate": 1_000_000}],
        "download": one_target(json!({
            "channel": "serial:3",
            "command": command,
            "image": "blank.bin",
            "pre_download": "pre_download",
            "post_download": "post_download",
        })),
    })
}

/// The no-UART document one happy download uses: no channel entry and a target
/// that borrows no HAND UART.
fn no_uart_document(command: Value) -> Value {
    json!({
        "model": MODEL,
        "script": "actions.py",
        "channels": [],
        "download": one_target(json!({
            "command": command,
            "image": "blank.bin",
            "pre_download": "power_on",
            "post_download": "power_off",
        })),
    })
}

/// Stage and capture a UART bench, returning the document path.
fn bench(sandbox: &Sandbox, command: Value) -> PathBuf {
    let document = stage(sandbox, uart_document(command), SCRIPT);
    write_image(sandbox);
    capture(sandbox, &document);
    document
}

/// A bench whose document declares several targets and the two aliases the
/// named cases use: `boot-port` (`serial:0`) and `burn` (`serial:3`).
fn targets_bench(sandbox: &Sandbox, targets: Value) -> PathBuf {
    let document = stage(
        sandbox,
        json!({
            "model": MODEL,
            "script": "actions.py",
            "channels": [
                {"channel": "serial:0", "alias": "boot-port"},
                {"channel": "serial:3", "alias": "burn", "baud_rate": 1_000_000},
            ],
            "download": {"targets": targets},
        }),
        SCRIPT,
    );
    write_image(sandbox);
    capture(sandbox, &document);
    document
}

/// The two targets the named cases use: each is complete on its own, with its
/// own channel, command and hooks, so which one ran is observable.
fn two_targets() -> Value {
    json!([
        {
            "name": "boot",
            "channel": "boot-port",
            "command": [programmer(), "boot", "{port}", "{image}"],
            "image": "blank.bin",
            "pre_download": "boot_pre",
            "post_download": "boot_post",
        },
        {
            "name": "app",
            "channel": "burn",
            "command": [programmer(), "app", "{port}", "{image}"],
            "image": "blank.bin",
            "pre_download": "app_pre",
            "post_download": "app_post",
        },
    ])
}

// ---- stand-in answers ----

/// A successful `channel.lend` composed from the request's own document.
fn lend() -> DownloadLend {
    DownloadLend {
        lease: LEASE.to_owned(),
        hw_id: HW_ID.to_owned(),
        dut: MODEL.to_owned(),
        port: PORT.to_owned(),
        // `start_with_download` replaces this with the sandbox's captured bytes.
        package: Vec::new(),
    }
}

/// A successful `channel.release` answer.
fn release() -> ControlAnswer {
    ControlAnswer::Result(json!({"lease": LEASE, "channels": ["serial:3"]}))
}

/// A successful `device.run` answer for `function`.
fn ran(function: &str) -> ControlAnswer {
    ControlAnswer::Result(json!({
        "hw_id": HW_ID,
        "function": function,
        "source": "local",
        "document": "/project/plugin.json",
        "script": "/project/actions.py",
        "stdout": "",
        "truncated": false,
        "injected": false,
    }))
}

/// A UART bench whose single target declares `success` as given, with both hooks
/// declared so which of them ran is observable.
fn evidence_bench(sandbox: &Sandbox, success: Value) -> PathBuf {
    let document = stage(
        sandbox,
        json!({
            "model": MODEL,
            "script": "actions.py",
            "channels": [{"channel": "serial:3", "alias": "burn", "baud_rate": 1_000_000}],
            "download": one_target(json!({
                "channel": "serial:3",
                "command": [programmer()],
                "image": "blank.bin",
                "pre_download": "pre_download",
                "post_download": "post_download",
                "success": success,
            })),
        }),
        SCRIPT,
    );
    write_image(sandbox);
    capture(sandbox, &document);
    document
}

/// A domain failure with `kind` and `message`, as the daemon sends one.
fn refused(kind: &str, message: &str) -> ControlAnswer {
    ControlAnswer::Error(json!({
        "code": -32000,
        "message": "a domain failure",
        "data": {"kind": kind, "message": message},
    }))
}

/// The answers a happy download needs; the document supplies the lease facts.
fn happy(run: ControlAnswer) -> DownloadAnswers {
    DownloadAnswers {
        lend: ControlAnswer::LendFromCwd(lend()),
        release: release(),
        run,
        ..DownloadAnswers::default()
    }
}

/// A `channel.lend` answer that lends no channel to a target that declares a
/// UART, carrying a real document so the command reaches the answer check.
fn lend_without_port(sandbox: &Sandbox) -> ControlAnswer {
    let document = LendDocument {
        source: CallSource::Local,
        target: TARGET.to_owned(),
        download: Download {
            targets: vec![Target {
                name: TARGET.to_owned(),
                channel: Some("serial:3".to_owned()),
                command: vec![programmer()],
                image: Some(PathBuf::from("blank.bin")),
                pre_download: None,
                post_download: None,
                success: None,
            }],
        },
        image_base: Some(sandbox.root().join(".hand").display().to_string()),
        channels: vec![serde_json::from_value(json!({"channel": "serial:3"}))
            .expect("a document channel entry")],
    };
    ControlAnswer::Result(
        serde_json::to_value(ChannelLendResult {
            lease: LEASE.to_owned(),
            hw_id: HW_ID.to_owned(),
            dut: MODEL.to_owned(),
            channels: Vec::<ChannelLeasePort>::new(),
            document,
        })
        .expect("a lend result"),
    )
}

/// A `channel.lend` answer whose selected target declares `success` as given,
/// with the channel lent and the image present so the command reaches the
/// evidence check itself.
fn lend_with_evidence(sandbox: &Sandbox, success: SuccessEvidence) -> ControlAnswer {
    let document = LendDocument {
        source: CallSource::Local,
        target: TARGET.to_owned(),
        download: Download {
            targets: vec![Target {
                name: TARGET.to_owned(),
                channel: Some("serial:3".to_owned()),
                command: vec![programmer()],
                image: Some(PathBuf::from("blank.bin")),
                pre_download: None,
                post_download: None,
                success: Some(success),
            }],
        },
        image_base: Some(sandbox.root().join(".hand").display().to_string()),
        channels: vec![serde_json::from_value(json!({"channel": "serial:3"}))
            .expect("a document channel entry")],
    };
    ControlAnswer::Result(
        serde_json::to_value(ChannelLendResult {
            lease: LEASE.to_owned(),
            hw_id: HW_ID.to_owned(),
            dut: MODEL.to_owned(),
            channels: vec![
                serde_json::from_value(json!({"channel": "serial:3", "port": PORT}))
                    .expect("a lent channel"),
            ],
            document,
        })
        .expect("a lend result"),
    )
}

// ---- command helpers ----

/// Run `hand download` from the sandbox root.
fn run_download(sandbox: &Sandbox, args: &[&str]) -> std::process::Output {
    run_controlled_download(sandbox, &[], args)
}

/// Run `hand download` with scoped fake-programmer controls, inherited by the child.
fn run_controlled_download(
    sandbox: &Sandbox,
    controls: &[(&str, String)],
    args: &[&str],
) -> std::process::Output {
    let mut command = sandbox.command();
    for (name, value) in controls {
        command.env(name, value);
    }
    command
        .args(["download"])
        .args(args)
        .output()
        .expect("hand download runs")
}

/// A scoped `HAND_FAKE_REPORT` control for the fixture's report lines.
fn report_control(mode: &str) -> (&'static str, String) {
    ("HAND_FAKE_REPORT", mode.to_owned())
}

/// Write one exact stream body the fixture echoes, returning its control value.
fn stream_file(sandbox: &Sandbox, name: &str, contents: &[u8]) -> String {
    let path = sandbox.root().join(name);
    std::fs::write(&path, contents).expect("a stream body file");
    path.display().to_string()
}

/// The run-marker control value, beside the sandbox root.
fn run_marker(sandbox: &Sandbox) -> String {
    sandbox.root().join("ran-ok").display().to_string()
}

/// Run one successful download that records the programmer's argv, returning the
/// lossless record without the program element itself.
fn recorded_argv(sandbox: &Sandbox, controls: &[(&str, String)], args: &[&str]) -> Vec<OsString> {
    let stand_in = ControlStandIn::start_with_download(sandbox, happy(ran("hook")));
    let record = sandbox.root().join("argv-record.bin");
    let mut controls = controls.to_vec();
    controls.push(("HAND_FAKE_ARGV_RECORD", record.display().to_string()));
    let output = run_controlled_download(sandbox, &controls, args);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    release_once(&stand_in);
    read_argv_record(&record).expect("a readable argv record")
}

/// Stage and capture the UART bench with the target's image named `image` beside
/// the document.
fn image_bench(sandbox: &Sandbox, image: &str) {
    let mut document = uart_document(reporting_programmer());
    document["download"]["targets"][0]["image"] = json!(image);
    let path = stage(sandbox, document, SCRIPT);
    std::fs::write(sandbox.root().join(".hand").join(image), b"staged image")
        .expect("a staged image");
    capture(sandbox, &path);
}

/// Assert one failure: exit 1, empty stdout, and one structured error on stderr.
fn failed(output: &std::process::Output, kind: &str, needle: &str) -> Value {
    assert_eq!(
        output.status.code(),
        Some(1),
        "expected exit 1, got {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "stdout stays empty on failure: {:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    let error = stderr_json(output);
    assert_eq!(error["kind"], json!(kind), "{error}");
    let message = error["message"].as_str().unwrap_or_default();
    assert!(
        message.contains(needle),
        "the message names `{needle}`: {error}"
    );
    error
}

/// The structured error of a run whose text mode also streamed a child's output.
fn last_error(output: &std::process::Output) -> Value {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let last = stderr
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .expect("a failure writes one error object");
    serde_json::from_str(last)
        .unwrap_or_else(|error| panic!("not an error object ({error}): {last}"))
}

/// The nine facts a text-mode run prints, keyed by name.
fn text_facts(output: &std::process::Output) -> std::collections::BTreeMap<String, String> {
    String::from_utf8(output.stdout.clone())
        .expect("utf-8 stdout")
        .lines()
        .filter_map(|line| {
            let (name, value) = line.split_once(": ")?;
            Some((name.trim().to_owned(), value.to_owned()))
        })
        .collect()
}

/// The methods the stand-in recorded, in arrival order.
fn methods(stand_in: &ControlStandIn) -> Vec<String> {
    stand_in
        .requests()
        .iter()
        .filter_map(|request| request["method"].as_str().map(str::to_owned))
        .collect()
}

/// The methods the download's own sequence consists of, without lifecycle probes.
fn sequence(stand_in: &ControlStandIn) -> Vec<String> {
    methods(stand_in)
        .into_iter()
        .filter(|method| method != METHOD_DAEMON_STATUS)
        .collect()
}

/// The `device.run` functions the stand-in was asked for, in arrival order.
fn functions(stand_in: &ControlStandIn) -> Vec<String> {
    stand_in
        .requests()
        .iter()
        .filter(|request| request["method"] == json!(METHOD_DEVICE_RUN))
        .filter_map(|request| request["params"]["function"].as_str().map(str::to_owned))
        .collect()
}

/// The number of `channel.release` requests.
fn releases(stand_in: &ControlStandIn) -> usize {
    methods(stand_in)
        .into_iter()
        .filter(|method| method == METHOD_CHANNEL_RELEASE)
        .count()
}

/// Assert exactly one release, the owning connection's only cleanup.
fn release_once(stand_in: &ControlStandIn) {
    assert_eq!(releases(stand_in), 1, "the lease is released exactly once");
}

/// The one request carrying `method`.
fn request(stand_in: &ControlStandIn, method: &str) -> Value {
    stand_in
        .requests()
        .into_iter()
        .find(|request| request["method"] == json!(method))
        .unwrap_or_else(|| panic!("no {method} request: {:?}", methods(stand_in)))
}

/// The `channel.lend` parameters this command sent.
fn lend_params(stand_in: &ControlStandIn) -> Value {
    request(stand_in, METHOD_CHANNEL_LEND)["params"].clone()
}

/// The spelling the command reports a path in: the child process's working
/// directory spelling, without the verbatim prefix a Windows scratch root
/// carries. Compare like with like on every host.
fn reported(path: &std::path::Path) -> String {
    let rendered = path.display().to_string();
    #[cfg(windows)]
    {
        if let Some(rest) = rendered.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{rest}");
        }
        rendered
            .strip_prefix(r"\\?\")
            .unwrap_or(&rendered)
            .to_owned()
    }
    #[cfg(not(windows))]
    rendered
}

/// The JSON report of a successful run.
fn report(output: &std::process::Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "the run must succeed ({error}): {}",
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

// ---- the argument parser ----

/// `""` and all-ASCII-whitespace `<IMAGE>` are parser failures, with no socket.
#[test]
fn parser_rejects_an_empty_or_blank_image() {
    let sandbox = Sandbox::new("download-parser-image");
    sandbox.own_slot();
    for spelled in ["", " ", "   ", "\t \n"] {
        let output = run_download(&sandbox, &[spelled]);
        assert_eq!(
            output.status.code(),
            Some(2),
            "`{spelled:?}` must be rejected by the parser: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.is_empty(), "the parser writes no payload");
        assert!(
            sandbox.socket_path().is_none(),
            "no socket is created for a rejected argument"
        );
    }
    sandbox.shutdown().unwrap();
}

/// An empty `--device` is a parser failure.
#[test]
fn parser_rejects_an_empty_device() {
    let sandbox = Sandbox::new("download-parser-device");
    sandbox.own_slot();
    let output = run_download(&sandbox, &["--device", ""]);
    assert_eq!(
        output.status.code(),
        Some(2),
        "an empty selector must be rejected: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert!(sandbox.socket_path().is_none(), "no socket is created");
    sandbox.shutdown().unwrap();
}

/// An empty `--target` is a parser failure.
#[test]
fn parser_rejects_an_empty_target() {
    let sandbox = Sandbox::new("download-parser-target");
    sandbox.own_slot();
    let output = run_download(&sandbox, &["--target", ""]);
    assert_eq!(
        output.status.code(),
        Some(2),
        "an empty target must be rejected: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert!(sandbox.socket_path().is_none(), "no socket is created");
    sandbox.shutdown().unwrap();
}

// ---- named targets ----

/// `--target app` asks the lease for exactly that target and runs nothing of its
/// sibling's.
#[test]
fn an_explicit_target_runs_its_own_settings() {
    let sandbox = Sandbox::new("download-target-explicit");
    targets_bench(&sandbox, two_targets());
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_controlled_download(
        &sandbox,
        &[report_control("target-port-image")],
        &["--target", "app", "--json"],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let params = lend_params(&stand_in);
    assert_eq!(params["holder"], json!("download"));
    assert_eq!(params["target"], json!("app"));
    assert_eq!(
        std::fs::canonicalize(params["cwd"].as_str().expect("a cwd"))
            .expect("the carried cwd exists"),
        std::fs::canonicalize(sandbox.root()).expect("the sandbox root exists"),
        "the lease borrows from the directory the command runs in"
    );
    assert!(params.get("dut").is_none() && params.get("channels").is_none());
    assert_eq!(
        functions(&stand_in),
        ["app_pre", "app_post"],
        "the selected target's hooks are the ones called"
    );
    let value = report(&output);
    assert_eq!(value["target"], json!("app"));
    let image = sandbox.root().join(".hand").join("blank.bin");
    let stdout = value["stdout"].as_str().expect("captured stdout");
    assert!(
        stdout.contains(&format!(
            "target=app port={PORT} image={}",
            reported(&image)
        )),
        "the selected target's argv reached the child: {stdout:?}"
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// A target's alias resolves against the local document's own channels, not the
/// captured package's, so the lease names the local canonical channel and the
/// argv carries its port and baud rate.
#[test]
fn a_named_target_keeps_an_alias_the_dut_renames() {
    let sandbox = Sandbox::new("download-target-alias-renamed");
    let document = stage(
        &sandbox,
        json!({
            "model": MODEL,
            "script": "actions.py",
            "channels": [{"channel": "serial:3", "alias": "probe", "baud_rate": 115_200}],
            "download": one_target(json!({
                "channel": "probe",
                "command": reporting_programmer(),
                "image": "blank.bin",
            })),
        }),
        SCRIPT,
    );
    write_image(&sandbox);
    capture(&sandbox, &document);
    // The board published `probe` on serial:3; the local document renames it to
    // serial:0 with another rate. The local document must win.
    rewrite(
        &sandbox,
        json!({
            "model": MODEL,
            "script": "actions.py",
            "channels": [{"channel": "serial:0", "alias": "probe", "baud_rate": 921_600}],
            "download": one_target(json!({
                "channel": "probe",
                "command": reporting_programmer(),
                "image": "blank.bin",
            })),
        }),
    );
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output =
        run_controlled_download(&sandbox, &[report_control("port-baud-image")], &["--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = report(&output);
    assert_eq!(value["channel"], json!("serial:0"));
    let image = sandbox.root().join(".hand").join("blank.bin");
    let stdout = value["stdout"].as_str().expect("captured stdout");
    assert!(
        stdout.contains(&format!(
            "port={PORT} baud=921600 image={}",
            reported(&image)
        )),
        "the rendered argv uses that channel's port and baud rate: {stdout:?}"
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// A target on the board's own serial port lends it, by canonical name or by
/// the alias one entry declares, and the programmer receives that port.
#[test]
fn a_target_on_the_dut_serial_port_lends_it() {
    let sandbox = Sandbox::new("download-swd-target");
    let document = stage(
        &sandbox,
        json!({
            "model": MODEL,
            "script": "actions.py",
            "channels": [{"channel": "swd:0", "alias": "console", "baud_rate": 9600}],
            "download": {"targets": [
                {"name": "direct", "channel": "swd:0",
                 "command": reporting_programmer(), "image": "blank.bin"},
                {"name": "aliased", "channel": "console",
                 "command": reporting_programmer(), "image": "blank.bin"},
            ]},
        }),
        SCRIPT,
    );
    write_image(&sandbox);
    capture(&sandbox, &document);
    let answers = DownloadAnswers {
        lend: ControlAnswer::LendFromCwd(lend()),
        release: ControlAnswer::Result(json!({"lease": LEASE, "channels": ["swd:0"]})),
        run: ran("hook"),
        ..DownloadAnswers::default()
    };
    let stand_in = ControlStandIn::start_with_download(&sandbox, answers);

    let image = sandbox.root().join(".hand").join("blank.bin");
    for target in ["direct", "aliased"] {
        let output = run_controlled_download(
            &sandbox,
            &[report_control("port-baud-image")],
            &["--target", target, "--json"],
        );
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let value = report(&output);
        assert_eq!(
            value["channel"],
            json!("swd:0"),
            "target {target} resolves to the canonical channel"
        );
        let stdout = value["stdout"].as_str().expect("captured stdout");
        assert!(
            stdout.contains(&format!("port={PORT} baud=9600 image={}", reported(&image))),
            "the programmer received the board's own port for target {target}: {stdout:?}"
        );
    }
    assert_eq!(releases(&stand_in), 2, "every run releases its lease");
    sandbox.shutdown().unwrap();
}

/// One declared target is the choice when `--target` is omitted.
#[test]
fn one_declared_target_needs_no_flag() {
    let sandbox = Sandbox::new("download-target-single");
    targets_bench(
        &sandbox,
        json!([{
            "name": "app",
            "channel": "burn",
            "command": reporting_programmer(),
            "image": "blank.bin",
            "pre_download": "app_pre",
        }]),
    );
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_download(&sandbox, &["--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        lend_params(&stand_in).get("target"),
        None,
        "the omitted flag omits the member instead of inventing a name"
    );
    assert_eq!(functions(&stand_in), ["app_pre"]);
    let value = report(&output);
    assert_eq!(
        value["target"],
        json!("app"),
        "the only declared target is reported although the flag was omitted"
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// Several declared targets need a choice; the daemon refuses the target-less
/// request before granting a lease.
#[test]
fn several_declared_targets_need_a_choice() {
    let sandbox = Sandbox::new("download-target-several");
    targets_bench(&sandbox, two_targets());
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_download(&sandbox, &[]);
    let error = failed(&output, "config-invalid", "target");
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains("no target"),
        "the refusal names the missing choice: {message}"
    );
    assert_eq!(
        sequence(&stand_in),
        [METHOD_CHANNEL_LEND],
        "the refusal is the lease's, and no lease exists to release"
    );
    sandbox.shutdown().unwrap();
}

/// An unknown spelling is refused by the lease, naming the spelling, with no
/// release and no hook.
#[test]
fn an_unknown_target_is_refused() {
    let sandbox = Sandbox::new("download-target-unknown");
    targets_bench(&sandbox, two_targets());
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_download(&sandbox, &["--target", "nope"]);
    let error = failed(&output, "config-invalid", "nope");
    assert!(
        error["message"]
            .as_str()
            .unwrap_or_default()
            .contains("nope"),
        "the spelling is named: {error}"
    );
    assert_eq!(sequence(&stand_in), [METHOD_CHANNEL_LEND]);
    assert!(functions(&stand_in).is_empty());
    sandbox.shutdown().unwrap();
}

/// Target names match exactly and case-sensitively.
#[test]
fn target_names_match_exactly() {
    let sandbox = Sandbox::new("download-target-case");
    targets_bench(&sandbox, two_targets());
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_download(&sandbox, &["--target", "APP"]);
    failed(&output, "config-invalid", "APP");
    assert_eq!(sequence(&stand_in), [METHOD_CHANNEL_LEND]);
    sandbox.shutdown().unwrap();
}

/// Selection precedes the image: an unknown target is named even when the
/// document declares no usable image, and the missing image is only reported
/// once a declared target was selected and the lease granted.
#[test]
fn an_unknown_target_is_reported_before_a_missing_image() {
    let sandbox = Sandbox::new("download-target-early");
    targets_bench(
        &sandbox,
        json!([
            {"name": "boot", "channel": "serial:0", "command": ["prog"]},
            {"name": "app", "channel": "serial:3", "command": ["prog"]},
        ]),
    );
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_download(&sandbox, &["--target", "nope"]);
    let error = failed(&output, "config-invalid", "nope");
    let message = error["message"].as_str().expect("a message");
    assert!(
        !message.contains("image"),
        "the target is named, not the image: {message}"
    );
    assert_eq!(sequence(&stand_in), [METHOD_CHANNEL_LEND]);
    assert_eq!(releases(&stand_in), 0, "a refused lease grants no token");

    // The same document with a declared target reaches the image, which proves
    // the two checks are ordered rather than interchangeable.
    let output = run_download(&sandbox, &["--target", "app"]);
    failed(&output, "config-invalid", "image");
    assert_eq!(
        sequence(&stand_in),
        [
            METHOD_CHANNEL_LEND,
            METHOD_CHANNEL_LEND,
            METHOD_CHANNEL_RELEASE,
        ],
        "the target-less refusal granted nothing; the image failure releases"
    );
    assert_eq!(releases(&stand_in), 1);
    sandbox.shutdown().unwrap();
}

// ---- local document faults ----

/// A local document without a `download` block is refused by the lease, naming
/// the document.
#[test]
fn a_document_without_a_download_block_is_refused() {
    let sandbox = Sandbox::new("download-no-block");
    bench(&sandbox, reporting_programmer());
    rewrite(
        &sandbox,
        json!({
            "model": MODEL,
            "script": "actions.py",
            "channels": [{"channel": "serial:3", "alias": "burn"}],
        }),
    );
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_download(&sandbox, &[]);
    let document = sandbox.root().join(".hand").join("plugin.json");
    failed(&output, "config-invalid", &reported(&document));
    assert_eq!(sequence(&stand_in), [METHOD_CHANNEL_LEND]);
    sandbox.shutdown().unwrap();
}

/// A local document whose `download` block declares no `targets` is refused by
/// the lease, naming the document and the missing member.
#[test]
fn a_download_block_without_targets_is_refused() {
    let sandbox = Sandbox::new("download-no-targets");
    bench(&sandbox, reporting_programmer());
    rewrite(
        &sandbox,
        json!({
            "model": MODEL,
            "script": "actions.py",
            "channels": [{"channel": "serial:3", "alias": "burn"}],
            "download": {"channel": "burn", "command": reporting_programmer()},
        }),
    );
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_download(&sandbox, &[]);
    let document = sandbox.root().join(".hand").join("plugin.json");
    let error = failed(&output, "config-invalid", &reported(&document));
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains("`targets`"),
        "the failure names the missing member: {message}"
    );
    assert_eq!(sequence(&stand_in), [METHOD_CHANNEL_LEND]);
    sandbox.shutdown().unwrap();
}

/// A local document that is not a product document is refused, naming the file.
#[test]
fn a_local_document_without_a_plugin_member_is_refused() {
    let sandbox = Sandbox::new("download-local-malformed");
    bench(&sandbox, reporting_programmer());
    rewrite(
        &sandbox,
        json!({
            "script": "actions.py",
            "channels": [],
            "download": one_target(json!({"command": ["prog"], "image": "blank.bin"})),
        }),
    );
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_download(&sandbox, &[]);
    let document = sandbox.root().join(".hand").join("plugin.json");
    let error = failed(&output, "config-invalid", &reported(&document));
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains("model"),
        "the malformed document is refused for its missing model: {message}"
    );
    assert_eq!(sequence(&stand_in), [METHOD_CHANNEL_LEND]);
    assert!(functions(&stand_in).is_empty());
    assert_eq!(releases(&stand_in), 0, "no lease exists to release");
    sandbox.shutdown().unwrap();
}

/// A local document for another model is a mismatch against the board's
/// published package, refused before any token is granted.
#[test]
fn a_missing_product_document_is_refused() {
    let sandbox = Sandbox::new("download-model-mismatch");
    bench(&sandbox, reporting_programmer());
    rewrite(
        &sandbox,
        json!({
            "model": "another-model",
            "script": "actions.py",
            "channels": [],
            "download": one_target(json!({"command": ["prog"], "image": "blank.bin"})),
        }),
    );
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_download(&sandbox, &[]);
    let document = sandbox.root().join(".hand").join("plugin.json");
    let error = failed(&output, "config-invalid", &reported(&document));
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains("another-model"),
        "the mismatch names the model: {message}"
    );
    assert_eq!(sequence(&stand_in), [METHOD_CHANNEL_LEND]);
    assert_eq!(releases(&stand_in), 0, "no lease exists to release");
    sandbox.shutdown().unwrap();
}

/// An empty bench is `channel-not-found`, before any lease.
#[test]
fn a_configuration_directory_without_a_dut_is_refused() {
    let sandbox = Sandbox::new("download-no-board");
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            lend: refused("channel-not-found", "no board is online for `lock`"),
            ..DownloadAnswers::default()
        },
    );

    let output = run_download(&sandbox, &[]);
    failed(&output, "channel-not-found", "no board is online");
    assert_eq!(sequence(&stand_in), [METHOD_CHANNEL_LEND]);
    assert_eq!(releases(&stand_in), 0);
    sandbox.shutdown().unwrap();
}

// ---- the image ----

/// Neither `<IMAGE>` nor a usable local document is present: the lease answers
/// the board source, whose package image has no host directory, so the command
/// refuses and releases once before any hook.
#[test]
fn a_download_without_any_image_is_refused() {
    let sandbox = Sandbox::new("download-no-image");
    let document = stage(&sandbox, no_uart_document(json!([programmer()])), SCRIPT);
    write_image(&sandbox);
    capture(&sandbox, &document);
    remove_document(&sandbox);
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_download(&sandbox, &[]);
    let error = failed(&output, "config-invalid", "/product/plugin.pkg");
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains(TARGET),
        "the refusal names the selected target: {message}"
    );
    assert!(
        functions(&stand_in).is_empty(),
        "no hook precedes the image"
    );
    assert_eq!(
        sequence(&stand_in),
        [METHOD_CHANNEL_LEND, METHOD_CHANNEL_RELEASE],
        "the board-only lease is released after the image refusal"
    );
    sandbox.shutdown().unwrap();
}

/// An image the target names that does not exist is refused after the grant,
/// naming the path, with one release and no hook.
#[test]
fn an_absent_image_is_refused() {
    let sandbox = Sandbox::new("download-absent-image");
    bench(&sandbox, reporting_programmer());
    let image = sandbox.root().join(".hand").join("blank.bin");
    std::fs::remove_file(&image).expect("the absent image");
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_download(&sandbox, &[]);
    failed(&output, "config-invalid", &reported(&image));
    assert!(
        functions(&stand_in).is_empty(),
        "no hook precedes the image"
    );
    assert_eq!(
        sequence(&stand_in),
        [METHOD_CHANNEL_LEND, METHOD_CHANNEL_RELEASE]
    );
    assert_eq!(releases(&stand_in), 1);
    sandbox.shutdown().unwrap();
}

/// A directory at the image path is refused, naming that path.
#[test]
fn a_directory_image_is_refused() {
    let sandbox = Sandbox::new("download-directory-image");
    bench(&sandbox, reporting_programmer());
    let image = sandbox.root().join(".hand").join("blank.bin");
    std::fs::remove_file(&image).expect("the staged image is removed");
    std::fs::create_dir_all(&image).expect("a directory at the image path");
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_download(&sandbox, &[]);
    failed(&output, "config-invalid", &reported(&image));
    assert!(functions(&stand_in).is_empty());
    assert_eq!(releases(&stand_in), 1);
    sandbox.shutdown().unwrap();
}

/// A file that exists but cannot be opened is refused, naming that path.
#[cfg(unix)]
#[test]
fn an_unreadable_image_is_refused() {
    use std::os::unix::fs::PermissionsExt as _;

    let sandbox = Sandbox::new("download-unreadable-image");
    bench(&sandbox, reporting_programmer());
    let image = sandbox.root().join(".hand").join("blank.bin");
    std::fs::set_permissions(&image, std::fs::Permissions::from_mode(0o000))
        .expect("an unreadable image");
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_download(&sandbox, &[]);
    // A privileged test process can open anything, so only one that cannot open
    // the image proves the `open` screen.
    if std::fs::File::open(&image).is_ok() {
        eprintln!("skipped the unreadable-image refusal: this test process opens the image");
    } else {
        failed(&output, "config-invalid", &reported(&image));
        assert_eq!(releases(&stand_in), 1);
    }
    sandbox.shutdown().unwrap();
}

/// `<IMAGE>` wins over the target's own image, resolves against the working
/// directory, and the document's own file is not read.
#[test]
fn a_command_line_image_wins_and_resolves_against_the_working_directory() {
    let sandbox = Sandbox::new("download-command-line-image");
    // `bench` declares `blank.bin` beside the document; removing it makes the
    // success itself the proof that nothing stats the document's path.
    bench(&sandbox, reporting_programmer());
    let declared = sandbox.root().join(".hand").join("blank.bin");
    std::fs::remove_file(&declared).expect("the document's image is removed");
    let given = sandbox.root().join("other.bin");
    std::fs::write(&given, b"another image").expect("the command-line image");
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_controlled_download(
        &sandbox,
        &[report_control("port-baud-image")],
        &["other.bin", "--json"],
    );
    let value = report(&output);
    assert_eq!(
        value["image"],
        json!(reported(&given)),
        "the reported image is the absolute command-line path"
    );
    assert_ne!(
        value["image"],
        json!(reported(&declared)),
        "the document's image is not used"
    );
    let stdout = value["stdout"].as_str().expect("captured stdout");
    assert!(
        stdout.contains(&format!("image={}", reported(&given))),
        "the child is handed the command-line path: {stdout:?}"
    );
    assert_eq!(functions(&stand_in), ["pre_download", "post_download"]);
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

// ---- selection ----

/// `--device` is forwarded verbatim as the lease's `dut`; the daemon resolves
/// the selector against the published package and its bench, not this command.
#[test]
fn selection_prefers_a_configured_alias_over_another_duts_hw_id() {
    let sandbox = Sandbox::new("download-selector-forwarded");
    bench(&sandbox, reporting_programmer());
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            lend: ControlAnswer::LendFromCwd(lend()),
            release: release(),
            run: ran("hook"),
            ..DownloadAnswers::default()
        },
    );

    let output = run_download(&sandbox, &["--device", HW_ID, "--json"]);
    let value = report(&output);
    assert_eq!(
        lend_params(&stand_in)["dut"],
        json!(HW_ID),
        "the spelling crosses the wire unchanged"
    );
    assert_eq!(
        value["hw_id"],
        json!(HW_ID),
        "the board the lease answered with is reported"
    );
    assert_eq!(
        value["dut"],
        json!(MODEL),
        "the DUT label is the lease's, not the selector's"
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// A selector matching no bound board is `channel-not-found`, before any lease
/// is granted and therefore with no release.
#[test]
fn an_unmatched_selector_is_refused() {
    let sandbox = Sandbox::new("download-unmatched");
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            lend: refused("channel-not-found", "`nowhere` names no bound board"),
            ..DownloadAnswers::default()
        },
    );

    let output = run_download(&sandbox, &["--device", "nowhere"]);
    let error = failed(&output, "channel-not-found", "nowhere");
    assert_eq!(error["kind"], json!("channel-not-found"));
    assert_eq!(sequence(&stand_in), [METHOD_CHANNEL_LEND]);
    assert_eq!(releases(&stand_in), 0);
    sandbox.shutdown().unwrap();
}

/// One bound board is selected without a device list.
#[test]
fn a_single_configured_dut_is_selected_without_a_device_list() {
    let sandbox = Sandbox::new("download-single");
    bench(&sandbox, reporting_programmer());
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_download(&sandbox, &["--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        lend_params(&stand_in).get("dut"),
        None,
        "an omitted selector omits the member"
    );
    assert!(
        !methods(&stand_in).contains(&METHOD_DEVICE_LIST.to_owned())
            && !methods(&stand_in).contains(&METHOD_CHANNEL_LIST.to_owned()),
        "automatic mode sends neither list: {:?}",
        methods(&stand_in)
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// Several bound boards select the single one the lease names online, without a
/// list request.
#[test]
fn several_configured_duts_select_the_one_online() {
    let sandbox = Sandbox::new("download-one-online");
    bench(&sandbox, reporting_programmer());
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            lend: ControlAnswer::LendFromCwd(DownloadLend {
                hw_id: HW_ID.to_owned(),
                dut: "second".to_owned(),
                ..lend()
            }),
            release: release(),
            run: ran("hook"),
            ..DownloadAnswers::default()
        },
    );

    let output = run_download(&sandbox, &["--json"]);
    let value = report(&output);
    assert_eq!(value["dut"], json!("second"), "{value}");
    assert_eq!(
        methods(&stand_in)
            .into_iter()
            .filter(|method| method == METHOD_DEVICE_LIST)
            .count(),
        0,
        "the lease selects the board, so no list is asked"
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// No bound board online is `channel-not-found`, before any lease.
#[test]
fn no_online_configured_dut_is_refused() {
    let sandbox = Sandbox::new("download-none-online");
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            lend: refused(
                "channel-not-found",
                "two boards are bound, none of them is online",
            ),
            ..DownloadAnswers::default()
        },
    );

    let output = run_download(&sandbox, &[]);
    failed(&output, "channel-not-found", "none of them is online");
    assert_eq!(sequence(&stand_in), [METHOD_CHANNEL_LEND]);
    assert_eq!(releases(&stand_in), 0);
    sandbox.shutdown().unwrap();
}

/// More than one online bound board is ambiguous and names the candidates.
#[test]
fn two_online_configured_duts_are_ambiguous() {
    let sandbox = Sandbox::new("download-two-online");
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            lend: refused(
                "channel-attribution-ambiguous",
                "two boards are in play: first, second",
            ),
            ..DownloadAnswers::default()
        },
    );

    let output = run_download(&sandbox, &[]);
    let error = failed(&output, "channel-attribution-ambiguous", "first, second");
    assert_eq!(error["kind"], json!("channel-attribution-ambiguous"));
    assert_eq!(sequence(&stand_in), [METHOD_CHANNEL_LEND]);
    assert_eq!(releases(&stand_in), 0);
    sandbox.shutdown().unwrap();
}

// ---- the channel the target declares ----

/// A target whose declared channel the lease does not bind is
/// `channel-not-found` before the grant's result is used: no hook, no programmer
/// and no release.
#[test]
fn a_channel_list_without_the_documents_channel_is_refused() {
    let sandbox = Sandbox::new("download-channel-unbound");
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            lend: refused("channel-not-found", "`serial:3` is not bound on the bench"),
            ..DownloadAnswers::default()
        },
    );

    let output = run_download(&sandbox, &[]);
    failed(&output, "channel-not-found", "serial:3");
    assert_eq!(
        sequence(&stand_in),
        [METHOD_CHANNEL_LEND],
        "the refusal is the lease's, before a token exists"
    );
    assert!(functions(&stand_in).is_empty());
    assert_eq!(releases(&stand_in), 0);
    sandbox.shutdown().unwrap();
}

/// An `offline` channel is refused by the lease before a token is granted.
#[test]
fn an_offline_channel_is_refused_before_the_lease() {
    let sandbox = Sandbox::new("download-offline");
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            lend: refused("channel-offline", "serial:3 is offline"),
            ..DownloadAnswers::default()
        },
    );

    let output = run_download(&sandbox, &[]);
    failed(&output, "channel-offline", "serial:3");
    assert_eq!(
        sequence(&stand_in),
        [METHOD_CHANNEL_LEND],
        "no lease is granted, so there is nothing to release"
    );
    sandbox.shutdown().unwrap();
}

/// A `lent` channel is left to the lease, whose refusal is forwarded.
#[test]
fn a_lent_channel_is_left_to_the_lend() {
    let sandbox = Sandbox::new("download-lent");
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            lend: refused("channel-lent", "serial:3 is lent to another owner"),
            ..DownloadAnswers::default()
        },
    );

    let output = run_download(&sandbox, &[]);
    failed(&output, "channel-lent", "lent to another owner");
    assert_eq!(
        sequence(&stand_in),
        [METHOD_CHANNEL_LEND],
        "the lease decides, and a refused lease holds no token to release"
    );
    sandbox.shutdown().unwrap();
}

// ---- hooks ----

/// Omitted hooks are always skipped, even when `actions.py` defines both
/// conventional names, for the local source and the board source.
#[test]
fn omitted_hooks_are_skipped_even_when_the_script_defines_them() {
    let sandbox = Sandbox::new("download-explicit-hooks");
    let document = stage(
        &sandbox,
        json!({
            "model": MODEL,
            "script": "actions.py",
            "channels": [],
            "download": one_target(json!({
                "command": [programmer()],
                "image": "blank.bin",
            })),
        }),
        SCRIPT,
    );
    write_image(&sandbox);
    capture(&sandbox, &document);
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let local = run_download(&sandbox, &["--json"]);
    let value = report(&local);
    assert_eq!(value["pre_download"], Value::Null, "{value}");
    assert_eq!(value["post_download"], Value::Null, "{value}");
    assert_eq!(
        value["source"],
        Value::Null,
        "the report has no source member"
    );

    remove_document(&sandbox);
    let board = run_download(&sandbox, &["--json", ".hand/blank.bin"]);
    let value = report(&board);
    assert_eq!(value["pre_download"], Value::Null, "{value}");
    assert_eq!(value["post_download"], Value::Null, "{value}");
    assert!(
        functions(&stand_in).is_empty(),
        "an omitted hook never falls back to a script convention: {:?}",
        functions(&stand_in)
    );
    assert_eq!(releases(&stand_in), 2);
    sandbox.shutdown().unwrap();
}

/// Different targets execute only their own declared hook names.
#[test]
fn different_targets_run_only_their_own_declared_hooks() {
    let sandbox = Sandbox::new("download-multi-target-hooks");
    let target = |name: &str, hook: &str| {
        json!({
            "name": name,
            "command": [programmer()],
            "image": "blank.bin",
            "pre_download": hook,
        })
    };
    targets_bench(
        &sandbox,
        json!([target("alpha", "alpha_pre"), target("beta", "beta_pre")]),
    );
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let alpha = run_download(&sandbox, &["--json", "--target", "alpha"]);
    assert_eq!(report(&alpha)["pre_download"], json!("alpha_pre"));
    let beta = run_download(&sandbox, &["--json", "--target", "beta"]);
    assert_eq!(report(&beta)["pre_download"], json!("beta_pre"));
    assert_eq!(
        functions(&stand_in),
        ["alpha_pre", "beta_pre"],
        "only the selected target's declared name runs"
    );
    assert_eq!(releases(&stand_in), 2);
    sandbox.shutdown().unwrap();
}

/// Two targets that explicitly declare the same function name both run it.
#[test]
fn shared_hook_name_runs_for_both_targets() {
    let sandbox = Sandbox::new("download-shared-hook");
    let target = |name: &str| {
        json!({
            "name": name,
            "command": [programmer()],
            "image": "blank.bin",
            "pre_download": "shared_on",
        })
    };
    targets_bench(&sandbox, json!([target("gamma"), target("delta")]));
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    for name in ["gamma", "delta"] {
        let output = run_download(&sandbox, &["--json", "--target", name]);
        assert_eq!(report(&output)["pre_download"], json!("shared_on"));
    }
    assert_eq!(
        functions(&stand_in),
        ["shared_on", "shared_on"],
        "sharing a name is sharing the function"
    );
    assert_eq!(releases(&stand_in), 2, "each run releases its own lease");
    sandbox.shutdown().unwrap();
}

/// A declared hook is called although the script lacks it, and its failure is
/// reported after the programmer ran and the lease was released.
#[test]
fn a_declared_hook_is_called_although_the_script_lacks_it() {
    let sandbox = Sandbox::new("download-declared-hook");
    let mut document = uart_document(json!([programmer()]));
    document["download"]["targets"][0]
        .as_object_mut()
        .expect("a target object")
        .remove("pre_download");
    let path = stage(&sandbox, document, EMPTY_SCRIPT);
    write_image(&sandbox);
    capture(&sandbox, &path);
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            run: refused(
                "config-invalid",
                "NameError: name 'post_download' isn't defined",
            ),
            ..happy(ran("hook"))
        },
    );

    let output = run_controlled_download(
        &sandbox,
        &[("HAND_FAKE_RUN_MARKER", run_marker(&sandbox))],
        &["--json"],
    );
    failed(&output, "config-invalid", "post_download");
    assert_eq!(functions(&stand_in), ["post_download"]);
    assert!(
        sandbox.root().join("ran-ok").exists(),
        "the programmer ran before the post-hook"
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// A post-download hook that fails after the programmer succeeded reports its own
/// kind, releases the lease, and prints no success.
#[test]
fn a_post_hook_that_fails_after_the_child_reports_its_own_kind() {
    let sandbox = Sandbox::new("download-failing-post-hook");
    let mut document = uart_document(json!([programmer()]));
    let target = document["download"]["targets"][0]
        .as_object_mut()
        .expect("a target object");
    target.remove("pre_download");
    target.insert("post_download".to_owned(), json!("post_download"));
    let path = stage(&sandbox, document, EMPTY_SCRIPT);
    write_image(&sandbox);
    capture(&sandbox, &path);
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            run: refused(
                "config-invalid",
                "NameError: name 'post_download' isn't defined",
            ),
            ..happy(ran("hook"))
        },
    );

    let marker = run_marker(&sandbox);
    let output =
        run_controlled_download(&sandbox, &[("HAND_FAKE_RUN_MARKER", marker)], &["--json"]);
    // `failed` asserts stdout is empty, so the programmer's success is not
    // reported as a success when the cleanup hook after it fails.
    let error = failed(&output, "config-invalid", "post_download");
    assert_eq!(error["kind"], json!("config-invalid"));
    assert!(
        sandbox.root().join("ran-ok").exists(),
        "the programmer ran and exited 0 before the post-hook"
    );
    assert_eq!(functions(&stand_in), ["post_download"]);
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

// ---- the sequence ----

/// The whole sequence runs in order, and the argv is rendered from the lease's
/// port and baud rate and the image.
#[test]
fn the_whole_sequence_runs_in_order() {
    let sandbox = Sandbox::new("download-order");
    bench(&sandbox, reporting_programmer());
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output =
        run_controlled_download(&sandbox, &[report_control("port-baud-image")], &["--json"]);
    let value = report(&output);

    assert_eq!(
        sequence(&stand_in),
        [
            METHOD_CHANNEL_LEND,
            METHOD_DEVICE_RUN,
            METHOD_DEVICE_RUN,
            METHOD_CHANNEL_RELEASE,
        ],
        "the order is the contract"
    );
    let params = lend_params(&stand_in);
    assert_eq!(params["holder"], json!("download"));
    assert_eq!(
        std::fs::canonicalize(params["cwd"].as_str().expect("a cwd"))
            .expect("the carried cwd exists"),
        std::fs::canonicalize(sandbox.root()).expect("the sandbox root exists")
    );
    assert!(
        params.get("dut").is_none()
            && params.get("channels").is_none()
            && params.get("target").is_none(),
        "automatic mode names no board, channel or target: {params}"
    );
    assert_eq!(
        functions(&stand_in),
        ["pre_download", "post_download"],
        "both declared hooks run on the board the lease named"
    );
    let hook = &stand_in
        .requests()
        .into_iter()
        .find(|request| request["method"] == json!(METHOD_DEVICE_RUN))
        .expect("a hook call")["params"];
    assert_eq!(
        hook["device"],
        json!(HW_ID),
        "the lease's board, not the selector"
    );
    assert_eq!(
        request(&stand_in, METHOD_CHANNEL_RELEASE)["params"],
        json!({"lease": LEASE})
    );

    // The child printed what it was rendered with: the lease's port, the
    // document's baud rate and the absolute image.
    let image = sandbox.root().join(".hand").join("blank.bin");
    let stdout = value["stdout"].as_str().expect("captured stdout");
    assert!(
        stdout.contains(&format!(
            "port={PORT} baud=1000000 image={}",
            reported(&image)
        )),
        "the rendered argv reached the child: {stdout:?}"
    );
    assert_eq!(value["exit_code"], json!(0));
    assert_eq!(value["port"], json!(PORT));
    assert_eq!(value["channel"], json!("serial:3"));
    assert_eq!(value["image"], json!(reported(&image)));
    sandbox.shutdown().unwrap();
}

/// A programmer that exits non-zero skips the post-hook, still releases the lease
/// and reports its status and the tail of what it printed.
#[test]
fn a_failing_child_skips_the_post_hook_and_releases() {
    let sandbox = Sandbox::new("download-failing-child");
    bench(&sandbox, json!([programmer()]));
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_controlled_download(
        &sandbox,
        &[
            ("HAND_FAKE_EXIT_CODE", "3".to_owned()),
            (
                "HAND_FAKE_STDERR_FILE",
                stream_file(&sandbox, "child-stderr", b"flash rejected\n"),
            ),
        ],
        &[],
    );
    let error = last_error(&output);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty(), "stdout stays empty");
    assert_eq!(error["kind"], json!("device-provision-failed"), "{error}");
    let message = error["message"].as_str().unwrap_or_default();
    assert!(message.contains("status 3"), "the status is named: {error}");
    assert!(
        message.contains("flash rejected"),
        "the tail is quoted: {error}"
    );
    assert!(
        functions(&stand_in) == ["pre_download"],
        "the post-hook is skipped after a failed child: {:?}",
        functions(&stand_in)
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// A failing pre-hook stops the child and forwards the daemon's kind.
#[test]
fn a_failing_pre_hook_stops_the_child_and_releases() {
    let sandbox = Sandbox::new("download-failing-pre-hook");
    bench(&sandbox, json!([programmer()]));
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            run: refused(
                "config-invalid",
                "NameError: name 'pre_download' isn't defined",
            ),
            ..happy(ran("hook"))
        },
    );

    let output = run_controlled_download(
        &sandbox,
        &[("HAND_FAKE_RUN_MARKER", run_marker(&sandbox))],
        &[],
    );
    failed(&output, "config-invalid", "pre_download");
    assert!(
        !sandbox.root().join("ran-ok").exists(),
        "the programmer does not run after a failed pre-hook"
    );
    assert_eq!(functions(&stand_in), ["pre_download"]);
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// A programmer that cannot be started is a local fault naming the program, and
/// the granted lease is released.
#[test]
fn a_programmer_that_cannot_start_is_a_local_fault() {
    let sandbox = Sandbox::new("download-spawn-failure");
    bench(&sandbox, json!(["hand-download-test-absent-program"]));
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_download(&sandbox, &["--json"]);
    failed(
        &output,
        "config-invalid",
        "hand-download-test-absent-program",
    );
    assert_eq!(
        sequence(&stand_in),
        [
            METHOD_CHANNEL_LEND,
            METHOD_DEVICE_RUN,
            METHOD_CHANNEL_RELEASE,
        ],
        "the pre-hook runs before the spawn attempt and the lease is released"
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// A successful run whose release fails reports that failure.
#[test]
fn a_release_failure_after_success_is_reported() {
    let sandbox = Sandbox::new("download-release-failure");
    bench(&sandbox, reporting_programmer());
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            release: refused("internal", "the lease could not be released"),
            ..happy(ran("hook"))
        },
    );

    let output = run_download(&sandbox, &["--json"]);
    let error = failed(&output, "internal", "could not be released");
    assert_eq!(error["kind"], json!("internal"));
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// Two failures report the first: the programmer's outranks the release's.
#[test]
fn a_failing_child_outranks_a_failing_release() {
    let sandbox = Sandbox::new("download-two-failures");
    bench(&sandbox, json!([programmer()]));
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            release: refused("internal", "the lease could not be released"),
            ..happy(ran("hook"))
        },
    );

    let output = run_controlled_download(
        &sandbox,
        &[("HAND_FAKE_EXIT_CODE", "4".to_owned())],
        &["--json"],
    );
    let error = failed(&output, "device-provision-failed", "status 4");
    assert_eq!(error["kind"], json!("device-provision-failed"));
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

// ---- no-UART and image precedence ----

/// A no-UART target programs over SWD: both power hooks run, the report's
/// channel and port are null, and text mode renders `-` for both.
#[test]
fn a_no_uart_target_runs_power_hooks_and_reports_nulls() {
    let sandbox = Sandbox::new("download-no-uart-hooks");
    let document = stage(&sandbox, no_uart_document(json!([programmer()])), SCRIPT);
    write_image(&sandbox);
    capture(&sandbox, &document);
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let json_output = run_download(&sandbox, &["--json"]);
    let value = report(&json_output);
    assert_eq!(value["channel"], Value::Null);
    assert_eq!(value["port"], Value::Null);
    assert_eq!(value["exit_code"], json!(0));
    assert_eq!(value["pre_download"], json!("power_on"));
    assert_eq!(value["post_download"], json!("power_off"));
    assert_eq!(
        functions(&stand_in),
        ["power_on", "power_off"],
        "the declared power hooks surround the SWD programmer"
    );

    let text_output = run_download(&sandbox, &[]);
    assert_eq!(
        text_output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&text_output.stderr)
    );
    let text = String::from_utf8_lossy(&text_output.stdout);
    assert!(
        text.contains("  channel: -\n"),
        "no UART renders a dash: {text}"
    );
    assert!(
        text.contains("  port: -\n"),
        "no port renders a dash: {text}"
    );
    assert!(text.contains("  exit_code: 0\n"), "{text}");
    assert_eq!(releases(&stand_in), 2);
    sandbox.shutdown().unwrap();
}

// ---- output modes ----

/// A lend answer that leaves a declared UART without a channel still releases
/// the lease, exactly as every other post-lease failure does.
#[test]
fn a_lend_without_the_requested_port_still_releases() {
    let sandbox = Sandbox::new("download-lend-without-port");
    bench(&sandbox, reporting_programmer());
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            lend: lend_without_port(&sandbox),
            release: release(),
            ..DownloadAnswers::default()
        },
    );

    let output = run_download(&sandbox, &["--json"]);
    failed(&output, "ipc-unavailable", "lent 0 channels");
    assert_eq!(
        sequence(&stand_in),
        [METHOD_CHANNEL_LEND, METHOD_CHANNEL_RELEASE],
        "the lease is released, and the release is the last request"
    );
    assert!(
        functions(&stand_in).is_empty(),
        "no hook runs without a lent channel"
    );
    sandbox.shutdown().unwrap();
}

/// A lend answer whose declared evidence this build cannot enforce is refused as
/// an unreadable answer, runs no hook or programmer, and still releases the lease.
#[test]
fn a_lend_whose_evidence_cannot_be_enforced_still_releases() {
    for (case, success, needle) in [
        (
            "empty-object",
            SuccessEvidence {
                stdout: None,
                stderr: None,
            },
            "names neither",
        ),
        (
            "blank",
            SuccessEvidence {
                stdout: Some("   ".to_owned()),
                stderr: None,
            },
            "blank",
        ),
    ] {
        let sandbox = Sandbox::new(&format!("download-lend-evidence-{case}"));
        bench(&sandbox, reporting_programmer());
        let stand_in = ControlStandIn::start_with_download(
            &sandbox,
            DownloadAnswers {
                lend: lend_with_evidence(&sandbox, success),
                release: release(),
                ..DownloadAnswers::default()
            },
        );

        let output = run_download(&sandbox, &["--json"]);
        let error = failed(&output, "ipc-unavailable", needle);
        assert!(
            error["message"]
                .as_str()
                .is_some_and(|message| message.contains(TARGET)),
            "the target is named: {error}"
        );
        assert_eq!(
            sequence(&stand_in),
            [METHOD_CHANNEL_LEND, METHOD_CHANNEL_RELEASE],
            "the lease is released, and no hook or programmer runs"
        );
        assert!(functions(&stand_in).is_empty());
        sandbox.shutdown().unwrap();
    }
}

/// The unusable lend answer outranks a failed release: the reported failure is
/// the one the operator has to act on first.
#[test]
fn a_lend_without_the_requested_port_outranks_a_failed_release() {
    let sandbox = Sandbox::new("download-lend-without-port-two-failures");
    bench(&sandbox, reporting_programmer());
    let stand_in = ControlStandIn::start_with_download(
        &sandbox,
        DownloadAnswers {
            lend: lend_without_port(&sandbox),
            release: refused("internal", "the lease could not be released"),
            ..DownloadAnswers::default()
        },
    );

    let output = run_download(&sandbox, &["--json"]);
    failed(&output, "ipc-unavailable", "lent 0 channels");
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// Text mode streams the child's output to stderr and prints the summary on
/// stdout, with `-` for a skipped hook and no JSON.
#[test]
fn text_mode_streams_progress_and_prints_the_summary() {
    let sandbox = Sandbox::new("download-text-mode");
    let mut document = uart_document(json!([programmer()]));
    document["download"]["targets"][0]
        .as_object_mut()
        .expect("a target object")
        .remove("post_download");
    let path = stage(&sandbox, document, SCRIPT);
    let image = write_image(&sandbox);
    capture(&sandbox, &path);
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_controlled_download(
        &sandbox,
        &[
            (
                "HAND_FAKE_STDOUT_FILE",
                stream_file(&sandbox, "child-stdout", b"programming\n"),
            ),
            (
                "HAND_FAKE_STDERR_FILE",
                stream_file(&sandbox, "child-stderr", b"warning\n"),
            ),
        ],
        &[],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert!(
        stderr.contains("programming"),
        "the child's stdout streams: {stderr}"
    );
    assert!(
        stderr.contains("warning"),
        "the child's stderr streams: {stderr}"
    );
    assert!(!stderr.contains('{'), "text mode writes no JSON: {stderr}");
    assert_eq!(
        stdout.lines().count(),
        9,
        "nine facts, no captured bodies: {stdout}"
    );
    assert!(stdout.contains(&format!("  dut: {MODEL}")), "{stdout}");
    assert!(stdout.contains(&format!("  hw_id: {HW_ID}")), "{stdout}");
    assert!(
        stdout.contains(&format!("  target: {TARGET}\n")),
        "the target's name reaches the text report: {stdout}"
    );
    assert!(stdout.contains("  channel: serial:3"), "{stdout}");
    assert!(stdout.contains(&format!("  port: {PORT}")), "{stdout}");
    assert!(
        stdout.contains(&format!("  image: {}", reported(&image))),
        "{stdout}"
    );
    assert!(stdout.contains("  pre_download: pre_download"), "{stdout}");
    assert!(stdout.contains("  post_download: -"), "{stdout}");
    assert!(stdout.contains("  exit_code: 0"), "{stdout}");
    assert_eq!(functions(&stand_in), ["pre_download"]);
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// JSON mode prints one object with exactly the eleven members, in order,
/// carrying the child's output and printing nothing of it beforehand.
#[test]
fn json_mode_captures_silently_and_reports_eleven_members() {
    let sandbox = Sandbox::new("download-json-mode");
    let mut document = uart_document(json!([programmer()]));
    let target = document["download"]["targets"][0]
        .as_object_mut()
        .expect("a target object");
    target.remove("pre_download");
    target.remove("post_download");
    let path = stage(&sandbox, document, SCRIPT);
    let image = write_image(&sandbox);
    capture(&sandbox, &path);
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_controlled_download(
        &sandbox,
        &[
            (
                "HAND_FAKE_STDOUT_FILE",
                stream_file(&sandbox, "child-stdout", b"progress\n"),
            ),
            (
                "HAND_FAKE_STDERR_FILE",
                stream_file(&sandbox, "child-stderr", b"warning\n"),
            ),
        ],
        &["--json"],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert!(
        stderr.is_empty(),
        "JSON mode shows nothing of the child before the object: {stderr:?}"
    );
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert_eq!(stdout.lines().count(), 1, "exactly one object: {stdout}");
    let value: Value = serde_json::from_str(&stdout).expect("one JSON object");
    let members: Vec<&str> = value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        members,
        [
            "dut",
            "hw_id",
            "target",
            "channel",
            "port",
            "image",
            "pre_download",
            "post_download",
            "exit_code",
            "stdout",
            "stderr",
        ],
        "eleven members, in the fixed order"
    );
    assert_eq!(value["dut"], json!(MODEL));
    assert_eq!(value["hw_id"], json!(HW_ID));
    assert_eq!(value["target"], json!(TARGET));
    assert_eq!(value["channel"], json!("serial:3"));
    assert_eq!(value["port"], json!(PORT));
    assert_eq!(value["image"], json!(reported(&image)));
    assert_eq!(value["pre_download"], Value::Null);
    assert_eq!(value["post_download"], Value::Null);
    assert_eq!(value["exit_code"], json!(0));
    assert_eq!(value["stdout"], json!("progress\n"));
    assert_eq!(value["stderr"], json!("warning\n"));
    assert!(
        functions(&stand_in).is_empty(),
        "neither hook is declared, so neither is called"
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// One bench rendered in both modes names the same nine facts.
#[test]
fn both_modes_report_the_same_facts() {
    let sandbox = Sandbox::new("download-both-modes");
    let mut document = uart_document(reporting_programmer());
    document["download"]["targets"][0]
        .as_object_mut()
        .expect("a target object")
        .remove("post_download");
    let path = stage(&sandbox, document, SCRIPT);
    write_image(&sandbox);
    capture(&sandbox, &path);
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let text = run_download(&sandbox, &[]);
    assert_eq!(
        text.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&text.stderr)
    );
    let object = run_download(&sandbox, &["--json"]);
    assert_eq!(
        object.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&object.stderr)
    );
    let facts = text_facts(&text);
    let report = report(&object);

    assert_eq!(facts.len(), 9, "nine facts in text mode: {facts:?}");
    for member in ["dut", "hw_id", "channel", "port", "image"] {
        assert_eq!(
            facts[member],
            report[member].as_str().expect("a string member"),
            "{member} is the same fact in both modes"
        );
    }
    assert_eq!(facts["target"], TARGET, "the target is a name in text");
    assert_eq!(report["target"], json!(TARGET));
    assert_eq!(facts["pre_download"], "pre_download");
    assert_eq!(report["pre_download"], json!("pre_download"));
    assert_eq!(facts["post_download"], "-", "a skipped hook is `-` in text");
    assert_eq!(
        report["post_download"],
        Value::Null,
        "a skipped hook is null in JSON"
    );
    assert_eq!(facts["exit_code"], report["exit_code"].to_string());
    assert_eq!(
        functions(&stand_in),
        ["pre_download", "pre_download"],
        "each run called the declared hook once"
    );
    assert_eq!(releases(&stand_in), 2);
    sandbox.shutdown().unwrap();
}

// ---- argv fidelity ----

/// The programmer receives every template element as one distinct argv value:
/// empty text, spaces, Chinese text, a literal quote, a trailing backslash and
/// shell metacharacters stay exactly what the document declares.
#[test]
fn programmer_argv_elements_reach_the_child_losslessly() {
    let sandbox = Sandbox::new("download-programmer-argv-elements");
    bench(
        &sandbox,
        json!([
            programmer(),
            "",
            "with space",
            "中文",
            "quote\"back\\slash",
            "trailing\\",
            "meta;|&$`",
        ]),
    );

    let argv = recorded_argv(&sandbox, &[], &["--json"]);
    assert_eq!(
        argv,
        [
            "",
            "with space",
            "中文",
            "quote\"back\\slash",
            "trailing\\",
            "meta;|&$`"
        ]
    );
    sandbox.shutdown().unwrap();
}

/// A substituted `{image}` value carrying placeholder-like text is rendered once:
/// the record carries the path verbatim, so no second scan expands the braces.
#[test]
fn programmer_argv_substituted_braces_are_not_rescanned() {
    let sandbox = Sandbox::new("download-programmer-argv-no-rescan");
    image_bench(&sandbox, "braced {port}.bin");

    let argv = recorded_argv(&sandbox, &[], &["--json"]);
    let image = sandbox.root().join(".hand").join("braced {port}.bin");
    assert_eq!(argv.len(), 3);
    assert_eq!(
        argv[2].as_os_str(),
        std::ffi::OsStr::new(&reported(&image)),
        "{argv:?}"
    );
    sandbox.shutdown().unwrap();
}

/// An actual image path with spaces and Chinese text reaches the child as one
/// argument, not several.
#[test]
fn programmer_argv_image_paths_with_spaces_and_chinese_stay_one_value() {
    let sandbox = Sandbox::new("download-programmer-argv-image-paths");
    image_bench(&sandbox, "spaced 中文 image.bin");

    let argv = recorded_argv(&sandbox, &[], &["--json"]);
    let image = sandbox.root().join(".hand").join("spaced 中文 image.bin");
    assert_eq!(argv.len(), 3);
    assert_eq!(
        argv[2].as_os_str(),
        std::ffi::OsStr::new(&reported(&image)),
        "{argv:?}"
    );
    sandbox.shutdown().unwrap();
}

/// An explicit `--target` runs that target's own command: the record carries the
/// literal target name, the lease's port and the image.
#[test]
fn programmer_argv_explicit_target_selects_its_own_command() {
    let sandbox = Sandbox::new("download-programmer-argv-explicit-target");
    targets_bench(&sandbox, two_targets());

    let argv = recorded_argv(&sandbox, &[], &["--target", "app", "--json"]);
    let image = sandbox.root().join(".hand").join("blank.bin");
    assert_eq!(argv[0], "app");
    assert_eq!(argv[1], PORT);
    assert_eq!(
        argv[2].as_os_str(),
        std::ffi::OsStr::new(&reported(&image)),
        "{argv:?}"
    );
    sandbox.shutdown().unwrap();
}

/// The document's only declared target is the default: the record proves its
/// command ran without a `--target` flag.
#[test]
fn programmer_argv_default_target_runs_the_only_declared_command() {
    let sandbox = Sandbox::new("download-programmer-argv-default-target");
    targets_bench(
        &sandbox,
        json!([{
            "name": "only",
            "channel": "burn",
            "command": [programmer(), "only", "{port}", "{image}"],
            "image": "blank.bin",
        }]),
    );

    let argv = recorded_argv(&sandbox, &[], &["--json"]);
    let image = sandbox.root().join(".hand").join("blank.bin");
    assert_eq!(argv[0], "only");
    assert_eq!(argv[1], PORT);
    assert_eq!(
        argv[2].as_os_str(),
        std::ffi::OsStr::new(&reported(&image)),
        "{argv:?}"
    );
    sandbox.shutdown().unwrap();
}

// ---- stream contracts ----

/// A deterministic stream body of `length` bytes with distinct bookends.
fn stream_body(prefix: &str, suffix: &str, length: usize) -> Vec<u8> {
    let mut body = Vec::from(prefix.as_bytes());
    body.resize(length - suffix.len(), b'x');
    body.extend_from_slice(suffix.as_bytes());
    body
}

/// The simultaneous more-than-1-MiB streams are each captured to exactly the
/// expected last 1 MiB, whatever the other stream carried.
#[test]
fn programmer_streams_captures_the_last_mib_of_simultaneous_streams() {
    let cap = hand_daemon::repl::CAPTURE_CAP;
    let stdout_body = stream_body("stdout head-", "stdout tail", cap + 100);
    let stderr_body = stream_body("stderr head-", "stderr tail", cap + 500);
    let sandbox = Sandbox::new("download-programmer-streams-mib");
    bench(&sandbox, json!([programmer()]));
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_controlled_download(
        &sandbox,
        &[
            (
                "HAND_FAKE_STDOUT_FILE",
                stream_file(&sandbox, "child-stdout", &stdout_body),
            ),
            (
                "HAND_FAKE_STDERR_FILE",
                stream_file(&sandbox, "child-stderr", &stderr_body),
            ),
        ],
        &["--json"],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = report(&output);
    let stdout_kept = String::from_utf8_lossy(&stdout_body[stdout_body.len() - cap..]);
    let stderr_kept = String::from_utf8_lossy(&stderr_body[stderr_body.len() - cap..]);
    assert_eq!(
        value["stdout"],
        json!(stdout_kept),
        "exactly the last 1 MiB"
    );
    assert_eq!(
        value["stderr"],
        json!(stderr_kept),
        "exactly the last 1 MiB"
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// A failing child's message quotes the exact last 2000 bytes of each non-empty
/// stream and nothing before them.
#[test]
fn programmer_streams_failure_quotes_the_last_2000_bytes_of_each_stream() {
    let stdout_body = stream_body(
        "stdout head-",
        "stdout failure tail\n",
        hand_daemon::repl::CAPTURE_CAP + 100,
    );
    let stderr_body = stream_body(
        "stderr head-",
        "stderr failure tail\n",
        hand_daemon::repl::CAPTURE_CAP + 100,
    );
    let sandbox = Sandbox::new("download-programmer-streams-tails");
    bench(&sandbox, json!([programmer()]));
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_controlled_download(
        &sandbox,
        &[
            ("HAND_FAKE_EXIT_CODE", "7".to_owned()),
            (
                "HAND_FAKE_STDOUT_FILE",
                stream_file(&sandbox, "child-stdout", &stdout_body),
            ),
            (
                "HAND_FAKE_STDERR_FILE",
                stream_file(&sandbox, "child-stderr", &stderr_body),
            ),
        ],
        &[],
    );
    let error = last_error(&output);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty(), "stdout stays empty");
    assert_eq!(error["kind"], json!("device-provision-failed"), "{error}");
    let message = error["message"].as_str().expect("a message");
    assert!(message.contains("status 7"), "the status is named: {error}");
    let stdout_tail = String::from_utf8_lossy(&stdout_body[stdout_body.len() - 2000..]);
    let stderr_tail = String::from_utf8_lossy(&stderr_body[stderr_body.len() - 2000..]);
    assert!(
        message.contains(stdout_tail.as_ref()) && message.contains(stderr_tail.as_ref()),
        "both exact 2000-byte tails are quoted: {error}"
    );
    assert!(
        !message.contains("stdout head-") && !message.contains("stderr head-"),
        "nothing before the tails is quoted: {error}"
    );
    assert_eq!(functions(&stand_in), ["pre_download"]);
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// Text mode streams the child's output to the CLI's stderr as it arrives, while
/// the nine-fact summary stays the only stdout content.
#[test]
fn programmer_streams_text_mode_routes_progress_to_stderr() {
    let sandbox = Sandbox::new("download-programmer-streams-text");
    bench(&sandbox, json!([programmer()]));
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_controlled_download(
        &sandbox,
        &[
            (
                "HAND_FAKE_STDOUT_FILE",
                stream_file(&sandbox, "child-stdout", b"programming progress\n"),
            ),
            (
                "HAND_FAKE_STDERR_FILE",
                stream_file(&sandbox, "child-stderr", b"programming warning\n"),
            ),
        ],
        &[],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let facts = text_facts(&output);
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert!(stderr.contains("programming progress"), "{stderr}");
    assert!(stderr.contains("programming warning"), "{stderr}");
    assert!(!stderr.contains('{'), "text mode writes no JSON: {stderr}");
    assert_eq!(facts.len(), 9, "nine facts: {stdout}");
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// JSON mode prints nothing of the child before completion: the fixture's
/// flushed output and ready marker are observable while the CLI's stdout is
/// still empty, and only the released command prints the object.
#[test]
fn programmer_streams_json_mode_is_silent_until_completion() {
    let body = b"latched stdout body\n";
    let sandbox = Sandbox::new("download-programmer-streams-silence");
    bench(&sandbox, json!([programmer()]));
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let mut command = sandbox.command();
    command
        .env(
            "HAND_FAKE_STDOUT_FILE",
            stream_file(&sandbox, "child-stdout", body),
        )
        .env(
            "HAND_FAKE_READY_MARKER",
            sandbox.root().join("ready").display().to_string(),
        )
        .env(
            "HAND_FAKE_RELEASE_MARKER",
            sandbox.root().join("release").display().to_string(),
        )
        .args(["download", "--json"]);
    let mut child = command.spawn().expect("hand download spawns");
    let deadline = child.execution_deadline();
    while !sandbox.root().join("ready").exists() {
        assert!(
            Instant::now() < deadline,
            "the fixture never reported readiness"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        child
            .incremental_stdout()
            .expect("incremental CLI stdout")
            .is_empty(),
        "JSON mode is silent before completion"
    );
    std::fs::write(sandbox.root().join("release"), b"go").expect("release the latch");
    let output = child.wait_with_output().expect("hand download completes");
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        report(&output)["stdout"],
        json!(String::from_utf8_lossy(body))
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// The programmer reads EOF on the stdin production closes for it, although the
/// CLI's own stdin pipe stays open and unwritten until the command completes.
#[test]
fn programmer_streams_child_reads_eof_on_a_closed_stdin() {
    let sandbox = Sandbox::new("download-programmer-streams-stdin-eof");
    bench(&sandbox, json!([programmer()]));
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let mut command = sandbox.command();
    command
        .env("HAND_FAKE_REQUIRE_STDIN_EOF", "1")
        .args(["download", "--json"])
        .stdin(Stdio::piped());
    let mut child = command.spawn().expect("hand download spawns");
    let stdin = child.stdin.take().expect("the retained CLI stdin writer");
    let mut stdout = child.stdout.take().expect("captured CLI stdout");
    let status = child.wait().expect("hand download completes");
    assert_eq!(
        status.code(),
        Some(0),
        "EOF was reached despite the live CLI stdin"
    );
    let mut captured = Vec::new();
    stdout.read_to_end(&mut captured).expect("drain CLI stdout");
    let report: Value = serde_json::from_slice(&captured).expect("one JSON object");
    assert_eq!(report["exit_code"], json!(0));
    drop(stdin);
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

// ---- failure matrix ----

/// A programmer ended by its own `std::process::abort` reports the Unix signal
/// death, quotes the flushed non-newline tails and still releases exactly once.
#[cfg(unix)]
#[test]
fn programmer_failures_self_signal_reports_the_signal_death() {
    let sandbox = Sandbox::new("download-programmer-failures-signal");
    bench(&sandbox, json!([programmer()]));
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_controlled_download(
        &sandbox,
        &[
            ("HAND_FAKE_SELF_SIGNAL", "abort".to_owned()),
            (
                "HAND_FAKE_STDOUT_FILE",
                stream_file(&sandbox, "child-stdout", b"stdout tail without newline"),
            ),
            (
                "HAND_FAKE_STDERR_FILE",
                stream_file(&sandbox, "child-stderr", b"stderr tail without newline"),
            ),
        ],
        &["--json"],
    );
    let error = failed(
        &output,
        "device-provision-failed",
        &format!(
            "killed by signal {}",
            nix::sys::signal::Signal::SIGABRT as i32
        ),
    );
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains("stdout tail without newline")
            && message.contains("stderr tail without newline"),
        "the flushed non-newline tails are quoted: {error}"
    );
    assert_eq!(
        functions(&stand_in),
        ["pre_download"],
        "the post-hook is skipped after a signalled child"
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// A Windows programmer that exits non-zero is reported by its exit status and
/// never claims a Unix signal death.
#[cfg(windows)]
#[test]
fn programmer_failures_native_status_is_reported_without_a_signal() {
    let sandbox = Sandbox::new("download-programmer-failures-status");
    bench(&sandbox, json!([programmer()]));
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_controlled_download(&sandbox, &[("HAND_FAKE_EXIT_CODE", "3".to_owned())], &[]);
    let error = last_error(&output);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty(), "stdout stays empty");
    assert_eq!(error["kind"], json!("device-provision-failed"), "{error}");
    let message = error["message"].as_str().expect("a message");
    assert!(message.contains("exited with status 3"), "{error}");
    assert!(
        !message.contains("killed by signal"),
        "no signal death is claimed: {error}"
    );
    assert_eq!(
        functions(&stand_in),
        ["pre_download"],
        "the post-hook is skipped after a failed child"
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// A programmer that exits `0` and prints its verdict is a success, and the report
/// is the one an unverified target produces: no member is added for the evidence.
#[test]
fn a_declared_evidence_in_the_output_is_a_success() {
    let sandbox = Sandbox::new("download-success-evidence-present");
    evidence_bench(&sandbox, json!({"stdout": "successfully!"}));
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_controlled_download(
        &sandbox,
        &[(
            "HAND_FAKE_STDOUT_FILE",
            stream_file(
                &sandbox,
                "child-stdout",
                b"Burn blank.bin successfully!\r\nUsed time: 1.0 sec\r\n",
            ),
        )],
        &["--json"],
    );
    assert!(
        output.status.success(),
        "the run succeeds: {:?}",
        last_error(&output)
    );
    let facts = report(&output);
    assert_eq!(facts["exit_code"], json!(0), "{facts}");
    assert_eq!(
        functions(&stand_in),
        ["pre_download", "post_download"],
        "a verified success reaches the post-hook"
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// An exit `0` whose output does not carry the declared text is the same
/// provisioning failure a non-zero exit is, and the post-hook does not run.
#[test]
fn a_declared_evidence_absent_from_the_output_fails_the_download() {
    let sandbox = Sandbox::new("download-success-evidence-absent");
    evidence_bench(&sandbox, json!({"stdout": "successfully!"}));
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_controlled_download(
        &sandbox,
        &[(
            "HAND_FAKE_STDOUT_FILE",
            stream_file(
                &sandbox,
                "child-stdout",
                b"No uart device connected: g_uart_conn_state = 0\r\n",
            ),
        )],
        &[],
    );
    let error = last_error(&output);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty(), "stdout stays empty");
    assert_eq!(error["kind"], json!("device-provision-failed"), "{error}");
    let message = error["message"].as_str().expect("a message");
    assert!(message.contains("`main`"), "the target is named: {error}");
    assert!(message.contains("stdout"), "the stream is named: {error}");
    assert!(
        message.contains("successfully!"),
        "the text sought is named: {error}"
    );
    assert!(
        message.contains("status 0"),
        "the agreeing exit status is named: {error}"
    );
    assert!(
        message.contains("No uart device connected"),
        "the tool's own words are quoted: {error}"
    );
    assert_eq!(
        functions(&stand_in),
        ["pre_download"],
        "the post-hook is skipped when the evidence is missing"
    );
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// The evidence is credited only while it is the programmer's last word: the same
/// exit `0`, with the verdict buried under later output, is a failure.
#[test]
fn a_declared_evidence_buried_by_later_output_fails_the_download() {
    let sandbox = Sandbox::new("download-success-evidence-buried");
    evidence_bench(&sandbox, json!({"stdout": "successfully!"}));
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let mut body = b"Burn blank.bin successfully!\r\n".to_vec();
    body.extend(std::iter::repeat_n(b'.', 4096));
    body.extend_from_slice(b"\r\n");
    let output = run_controlled_download(
        &sandbox,
        &[(
            "HAND_FAKE_STDOUT_FILE",
            stream_file(&sandbox, "child-stdout", &body),
        )],
        &[],
    );
    let error = last_error(&output);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(error["kind"], json!("device-provision-failed"), "{error}");
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.contains("successfully!")),
        "the verdict left the tail and is not credited: {error}"
    );
    assert_eq!(functions(&stand_in), ["pre_download"]);
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}

/// A target that declares no evidence keeps the exit status as the only fact that
/// decides its run: an exit `0` with unrelated output still succeeds.
#[test]
fn a_target_without_evidence_is_not_compared() {
    let sandbox = Sandbox::new("download-no-success-evidence");
    bench(&sandbox, json!([programmer()]));
    let stand_in = ControlStandIn::start_with_download(&sandbox, happy(ran("hook")));

    let output = run_controlled_download(
        &sandbox,
        &[(
            "HAND_FAKE_STDOUT_FILE",
            stream_file(&sandbox, "child-stdout", b"anything at all\r\n"),
        )],
        &["--json"],
    );
    assert!(
        output.status.success(),
        "no declared evidence means nothing is compared: {:?}",
        last_error(&output)
    );
    assert_eq!(report(&output)["exit_code"], json!(0));
    release_once(&stand_in);
    sandbox.shutdown().unwrap();
}
