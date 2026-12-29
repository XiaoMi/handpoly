//! `hand call`: the CLI calls one function and reports its facts.
//!
//! Every case uses the stand-in daemon, so the request shape, the forwarded
//! failure kinds and both output modes are exercised end to end without a board,
//! a REPL or a serial port. The daemon's own decision - which script the function
//! comes from, when it must be delivered, how the exchanges are framed and bounded,
//! how stdout is decoded - is proven where it lives; what this file pins is that
//! the command asks for exactly one call and forwards what it was told, unchanged.
//! The parser cases prove a bad function or `--device` is rejected before an
//! endpoint exists.
//!
//! The call's destination is the directory the command runs from: every case writes
//! `.hand/plugin.json` and the script it names into the scratch root, the directory
//! `Sandbox::command` makes the process's working directory, and asserts that the
//! request forwards that directory as an absolute path. The daemon pairs the
//! document with the model of the package it caches - a rule proven in the daemon's
//! own suite - so the stand-in holds a real board package whose model matches the
//! request's document ([`board_package`], built by the daemon's own builder from a
//! board-source document under `.hand/board-source`). No case claims the CLI
//! validates that pairing, or that it reads the package at all: the answer is the
//! daemon's, and `device.read` is held only so the fixture describes a board that
//! really stores the bytes its answer is about.

// Every case drives a stand-in daemon over this platform's endpoint (tests/common).

mod common;

use common::HW_ID;

use common::{stderr_json, ControlAnswer, ControlStandIn, Sandbox};
use hand_contracts::Bytes;
use hand_daemon::channel::config::prepare;
use serde_json::{json, Value};

const PACKAGE_PATH: &str = "/product/plugin.pkg";

/// The model every fixture's document declares, and therefore the model the board's
/// package carries.
const MODEL: &str = "lock";

/// The board's own script, so a board copy has distinct bytes to deliver.
const BOARD_SCRIPT: &str = "def step():\n    print('board')\n";

/// One row of a case table: the case label and the case body.
///
/// Each body builds its own sandbox and stand-in and performs its own checked
/// cleanup, so no fixture is shared between cases.
type Check = (&'static str, fn(&str));

/// A successful `device.run` answer.
fn ran(
    source: &str,
    document: &str,
    script: &str,
    stdout: &str,
    truncated: bool,
    injected: bool,
) -> ControlAnswer {
    ControlAnswer::Result(json!({
        "hw_id": HW_ID,
        "function": "step",
        "source": source,
        "document": document,
        "script": script,
        "stdout": stdout,
        "truncated": truncated,
        "injected": injected,
    }))
}

/// A failed `device.run` answer, as the daemon sends it.
fn refused(kind: &str, message: &str) -> ControlAnswer {
    refused_with(kind, message, Value::Null)
}

/// A failed `device.run` answer with an optional hint.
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

/// A stand-in that answers `device.run` with `call` and stores no package.
fn stand_in(sandbox: &Sandbox, call: ControlAnswer) -> ControlStandIn {
    ControlStandIn::start_with_run(
        sandbox,
        ControlAnswer::UnknownMethod,
        ControlAnswer::UnknownMethod,
        ControlAnswer::UnknownMethod,
        call,
    )
}

/// Run `hand call <function> [--device <device>]` in the sandbox.
fn run_call(
    sandbox: &Sandbox,
    function: &str,
    device: Option<&str>,
    json_mode: bool,
) -> std::process::Output {
    let mut args = vec!["call", function];
    if let Some(device) = device {
        args.push("--device");
        args.push(device);
    }
    if json_mode {
        args.push("--json");
    }
    sandbox.run(&args)
}

/// The request's own document and script, written in `sandbox`'s scratch root.
///
/// The scratch root is the directory `hand call` runs from, so these are the files
/// the daemon would read under the `cwd` the command forwards. The CLI never opens
/// them; the daemon does. The document declares [`MODEL`], the model the board's
/// package carries, so the pairing a real daemon performs is the one these fixtures
/// describe.
fn local_document(sandbox: &Sandbox, script: &str) -> (String, String) {
    let directory = sandbox.root().join(".hand");
    std::fs::create_dir_all(&directory).expect("a document directory");
    let document = directory.join("plugin.json");
    std::fs::write(
        &document,
        json!({"model": MODEL, "script": "actions.py"}).to_string(),
    )
    .expect("a plugin document");
    let path = directory.join("actions.py");
    std::fs::write(&path, script).expect("a script");
    (document.display().to_string(), path.display().to_string())
}

/// The package a board stores for `model`, built by the daemon's own builder.
///
/// The board source lives under `.hand/board-source`, beside - never on top of - the
/// request's own `.hand/plugin.json`, so a case can leave that document malformed or
/// absent and the board package still be a real one. `device setup` builds these
/// bytes from a document of the same shape; nothing here writes the format by hand,
/// and the model the builder reports is the model the document declared.
fn board_package(sandbox: &Sandbox, model: &str, script: &str) -> Vec<u8> {
    let directory = sandbox.root().join(".hand").join("board-source");
    std::fs::create_dir_all(&directory).expect("a board-source directory");
    let document = directory.join("plugin.json");
    std::fs::write(
        &document,
        json!({"model": model, "script": "actions.py"}).to_string(),
    )
    .expect("a board-source document");
    std::fs::write(directory.join("actions.py"), script).expect("a board-source script");
    let prepared = prepare(&document).expect("the daemon's own rules accept the board source");
    assert_eq!(
        prepared.model(),
        model,
        "the package carries the model the document declares"
    );
    prepared.package().to_vec()
}

/// A stand-in whose board really stores a package for `model` at the published path.
///
/// `device.read` is answered with those bytes, because a board holding them is what
/// the scripted `device.run` answer is about. Holding them is the whole of their
/// part: [`assert_only_the_call_crossed`] proves the command asks for `device.run`
/// and never for the read.
fn board_stand_in(
    sandbox: &Sandbox,
    model: &str,
    script: &str,
    call: ControlAnswer,
) -> ControlStandIn {
    let package = board_package(sandbox, model, script);
    let read = ControlAnswer::Result(json!({
        "hw_id": HW_ID,
        "path": PACKAGE_PATH,
        "data": Bytes::from_bytes(&package),
    }));
    ControlStandIn::start_with_run(
        sandbox,
        ControlAnswer::UnknownMethod,
        ControlAnswer::UnknownMethod,
        read,
        call,
    )
}

/// The `device.run` requests the stand-in received, in the order they arrived.
fn call_requests(stand_in: &ControlStandIn) -> Vec<Value> {
    stand_in
        .requests()
        .into_iter()
        .filter(|request| request["method"] == json!("device.run"))
        .collect()
}

/// The one `device.run` request the stand-in received.
fn call_request(stand_in: &ControlStandIn) -> Value {
    let requests = call_requests(stand_in);
    assert_eq!(requests.len(), 1, "one call crossed the wire: {requests:?}");
    requests.into_iter().next().expect("one call request")
}

/// The directory `params` carried, checked to be `sandbox`'s scratch root.
fn assert_carried_cwd(params: &Value, sandbox: &Sandbox, case: &str) {
    let cwd = params["cwd"]
        .as_str()
        .expect("the request carries the directory the command ran from");
    let carried = std::path::Path::new(cwd);
    assert!(
        carried.is_absolute(),
        "{case}: a forwarded cwd is absolute: {cwd:?}"
    );
    assert_eq!(
        std::fs::canonicalize(carried).expect("the carried directory exists"),
        std::fs::canonicalize(sandbox.root()).expect("the scratch root exists"),
        "{case}: the request carries the directory the command ran from: {cwd:?}"
    );
}

/// Assert the one `device.run` request: every member exactly - the forwarded `cwd`
/// included - and the directory itself, which is `sandbox`'s scratch root.
fn assert_call(stand_in: &ControlStandIn, sandbox: &Sandbox, case: &str, expected: Value) {
    let params = call_request(stand_in)["params"].clone();
    assert_carried_cwd(&params, sandbox, case);
    let mut rest = params;
    rest.as_object_mut()
        .expect("params is an object")
        .remove("cwd");
    assert_eq!(rest, expected, "{case}: the request's members");
}

/// Assert the most recent `device.run` request the stand-in received, for a
/// fixture that sends several calls against one daemon.
fn assert_last_call(stand_in: &ControlStandIn, sandbox: &Sandbox, case: &str, expected: Value) {
    let params = call_requests(stand_in)
        .into_iter()
        .next_back()
        .expect("a request")["params"]
        .clone();
    assert_carried_cwd(&params, sandbox, case);
    let mut rest = params;
    rest.as_object_mut()
        .expect("params is an object")
        .remove("cwd");
    assert_eq!(rest, expected, "{case}: the request's members");
}

/// No `device.read` and no other board method crossed the wire: the CLI resolves no
/// script and reads no package of its own, even though the stand-in holds a real one.
fn assert_only_the_call_crossed(stand_in: &ControlStandIn, calls: usize, case: &str) {
    let methods: Vec<String> = stand_in
        .requests()
        .iter()
        .filter_map(|request| request["method"].as_str())
        .filter(|method| method.starts_with("device."))
        .map(str::to_owned)
        .collect();
    assert_eq!(
        methods,
        vec!["device.run"; calls],
        "{case}: only the calls, and no read or provision beside them"
    );
}

/// A local script reports its function, source, both host paths and the function's
/// output, in one object carrying exactly the eight fixed members.
fn a_local_script_reports_its_function_source_paths_and_output(case: &str) {
    let sandbox = Sandbox::new("call-local-script");
    let (document, script) = local_document(&sandbox, "def step():\n    print('local')\n");
    let stand_in = board_stand_in(
        &sandbox,
        MODEL,
        BOARD_SCRIPT,
        ran("local", &document, &script, "local\n", false, true),
    );

    let output = run_call(&sandbox, "step", Some(HW_ID), true);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: hand call failed: {}",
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
            "function": "step",
            "source": "local",
            "document": &document,
            "script": &script,
            "stdout": "local\n",
            "truncated": false,
            "injected": true,
        }),
        "{case}: the eight facts are the whole object"
    );
    assert!(
        output.stderr.is_empty(),
        "{case}: a call warns about nothing: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_call(
        &stand_in,
        &sandbox,
        case,
        json!({"device": HW_ID, "function": "step"}),
    );
    assert_only_the_call_crossed(&stand_in, 1, case);
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// The board copy reports `source: board` with both paths naming the published
/// package.
fn a_board_copy_reports_the_published_path_twice(case: &str) {
    let sandbox = Sandbox::new("call-board-copy");
    let stand_in = board_stand_in(
        &sandbox,
        MODEL,
        BOARD_SCRIPT,
        ran("board", PACKAGE_PATH, PACKAGE_PATH, "board\n", false, false),
    );

    let output = run_call(&sandbox, "step", Some(HW_ID), true);
    assert_eq!(output.status.code(), Some(0), "{case}: {output:?}");
    let value: Value = serde_json::from_slice(&output.stdout).expect("one JSON object");
    assert_eq!(value["function"], json!("step"), "{case}: {value}");
    assert_eq!(value["source"], json!("board"), "{case}: {value}");
    assert_eq!(value["document"], json!(PACKAGE_PATH), "{case}: {value}");
    assert_eq!(value["script"], json!(PACKAGE_PATH), "{case}: {value}");
    assert_eq!(value["stdout"], json!("board\n"), "{case}: {value}");
    assert_eq!(value["injected"], json!(false), "{case}: {value}");
    assert_call(
        &stand_in,
        &sandbox,
        case,
        json!({"device": HW_ID, "function": "step"}),
    );
    assert_only_the_call_crossed(&stand_in, 1, case);
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// Text mode prints the same eight facts as `name: value` lines - `truncated` and
/// `injected` included whether or not the cap cut the output - with the function's
/// output after a `stdout:` line, and no JSON.
fn text_mode_prints_the_same_facts(case: &str) {
    let sandbox = Sandbox::new("call-text-mode");
    let (document, script) = local_document(&sandbox, "def step():\n    print('hello')\n");
    let stand_in = board_stand_in(
        &sandbox,
        MODEL,
        BOARD_SCRIPT,
        ran("local", &document, &script, "hello\n", false, true),
    );

    let output = run_call(&sandbox, "step", Some(HW_ID), false);
    assert_eq!(output.status.code(), Some(0), "{case}: {output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected = concat!(
        "  hw_id: 05B8FFD649769855\n",
        "  function: step\n",
        "  source: local\n",
        "  document: %DOCUMENT%\n",
        "  script: %SCRIPT%\n",
        "  truncated: false\n",
        "  injected: true\n",
        "  stdout:\n",
        "hello\n"
    )
    .replace("%DOCUMENT%", &document)
    .replace("%SCRIPT%", &script);
    assert_eq!(
        stdout.as_ref(),
        expected.as_str(),
        "{case}: the default mode prints all eight facts and then the bytes"
    );
    assert!(
        serde_json::from_str::<Value>(stdout.trim()).is_err(),
        "{case}: the default mode must not print JSON: {stdout:?}"
    );
    assert!(
        output.stderr.is_empty(),
        "{case}: a successful call writes nothing to stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_only_the_call_crossed(&stand_in, 1, case);
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// A truncated call says so in both modes and still succeeds.
fn a_truncated_call_reports_the_cut_in_both_modes(case: &str) {
    let sandbox = Sandbox::new("call-truncated");
    let stand_in = board_stand_in(
        &sandbox,
        MODEL,
        BOARD_SCRIPT,
        ran("board", PACKAGE_PATH, PACKAGE_PATH, "cut", true, false),
    );

    let output = run_call(&sandbox, "step", Some(HW_ID), true);
    assert_eq!(output.status.code(), Some(0), "{case} (--json): {output:?}");
    let value: Value = serde_json::from_slice(&output.stdout).expect("one JSON object");
    assert_eq!(value["truncated"], json!(true), "{case}: {value}");
    assert_eq!(value["injected"], json!(false), "{case}: {value}");
    assert_eq!(value["stdout"], json!("cut"), "{case}: {value}");

    let output = run_call(&sandbox, "step", Some(HW_ID), false);
    assert_eq!(output.status.code(), Some(0), "{case} (text): {output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("  truncated: true\n"),
        "{case}: the cut is reported in text mode too: {stdout:?}"
    );
    assert!(
        stdout.contains("  injected: false\n"),
        "{case}: the injection is reported in text mode too: {stdout:?}"
    );
    assert_only_the_call_crossed(&stand_in, 2, case);
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// A call whose stdout is not valid UTF-8 reports the replaced reading, because the
/// daemon decoded it lossily before answering.
fn a_reply_that_was_not_utf8_reports_the_replaced_reading(case: &str) {
    // The bytes `\xff\xfeA\n` as the daemon's lossy decode answers them.
    let decoded = "\u{fffd}\u{fffd}A\n";
    let sandbox = Sandbox::new("call-lossy-reply");
    let (document, script) = local_document(&sandbox, "def step():\n    print('A')\n");
    let stand_in = board_stand_in(
        &sandbox,
        MODEL,
        BOARD_SCRIPT,
        ran("local", &document, &script, decoded, false, true),
    );

    let output = run_call(&sandbox, "step", Some(HW_ID), true);
    assert_eq!(output.status.code(), Some(0), "{case} (--json): {output:?}");
    let value: Value = serde_json::from_slice(&output.stdout).expect("one JSON object");
    assert_eq!(
        value["stdout"],
        json!(decoded),
        "{case}: the replaced reading is what a call reports, not the bytes"
    );

    let output = run_call(&sandbox, "step", Some(HW_ID), false);
    assert_eq!(output.status.code(), Some(0), "{case} (text): {output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains(decoded),
        "{case}: text mode carries the same reading: {:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_only_the_call_crossed(&stand_in, 2, case);
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// Both modes report the same facts for every `device.run` answer: a local script,
/// a board copy, the text rendering, a truncated call and a lossy reply.
#[test]
fn a_call_reports_the_daemons_answer_in_both_modes() {
    let cases: [Check; 5] = [
        (
            "a local script",
            a_local_script_reports_its_function_source_paths_and_output,
        ),
        ("the text rendering", text_mode_prints_the_same_facts),
        (
            "a board copy",
            a_board_copy_reports_the_published_path_twice,
        ),
        (
            "a truncated call",
            a_truncated_call_reports_the_cut_in_both_modes,
        ),
        (
            "a lossy reply",
            a_reply_that_was_not_utf8_reports_the_replaced_reading,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// One refusal, answered by a stand-in of its own: the kind and message the daemon
/// decided reach stderr unchanged, with stdout empty.
fn a_refusal_keeps_the_kind_the_daemon_decided(case: &str, kind: &str, message: &str) {
    let sandbox = Sandbox::new("call-refused");
    let stand_in = stand_in(&sandbox, refused(kind, message));

    let output = run_call(&sandbox, "step", Some(HW_ID), true);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a refused call fails: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty(), "{case}: no stdout on failure");
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!(kind), "{case}: {error}");
    assert_eq!(error["message"], json!(message), "{case}: {error}");
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// A hint the daemon attached survives the forwarding, so the operator keeps the
/// next step a missing package suggests.
fn a_hint_the_daemon_attached_survives(case: &str) {
    let sandbox = Sandbox::new("call-hint");
    let stand_in = stand_in(
        &sandbox,
        refused_with(
            "config-invalid",
            "cannot call `step` on board 05B8FFD649769855: the board stores no /product/plugin.pkg",
            json!("run `hand device setup --from <FILE> --device 05B8FFD649769855` to publish it"),
        ),
    );

    let output = run_call(&sandbox, "step", Some(HW_ID), true);
    assert_eq!(output.status.code(), Some(1), "{case}: a hint: {output:?}");
    let error = stderr_json(&output);
    let hint = error["hint"].as_str().expect("a hint");
    assert!(
        hint.contains("hand device setup --from <FILE> --device 05B8FFD649769855"),
        "{case}: a hint: {hint}"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// Every call failure keeps the kind the daemon decided, with empty stdout, and a
/// hint the daemon attached survives the forwarding.
#[test]
fn every_refused_call_keeps_the_daemons_kind_and_hint() {
    let cases: [(&str, &str, &str); 6] = [
        (
            "expired",
            "channel-client-too-slow",
            "the 5 s call budget expired and the exchange was interrupted",
        ),
        (
            "ambiguous",
            "channel-attribution-ambiguous",
            "more than one board enumerates a control port: front-lock, 1111111111111111; this \
             request names none of them",
        ),
        (
            "no-interface",
            "channel-offline",
            "board 05B8FFD649769855 enumerates no MicroPython REPL interface (USB interface 0)",
        ),
        (
            "unopenable",
            "channel-offline",
            "cannot open the REPL port /dev/ttyACM0: the port is occupied",
        ),
        (
            "unknown-board",
            "channel-not-found",
            "no control port enumerates for board 05B8FFD649769855",
        ),
        (
            "absent-package",
            "config-invalid",
            "cannot call `step` on board 05B8FFD649769855: the board stores no /product/plugin.pkg",
        ),
    ];
    for (case, kind, message) in cases {
        a_refusal_keeps_the_kind_the_daemon_decided(case, kind, message);
    }
    a_broken_local_document_is_refused("a broken local document");
    a_hint_the_daemon_attached_survives("a forwarded hint");
}

/// A local document that cannot be loaded is the daemon's `config-invalid` naming
/// the file the request's directory carried.
fn a_broken_local_document_is_refused(case: &str) {
    let sandbox = Sandbox::new("call-broken-document");
    let directory = sandbox.root().join(".hand");
    std::fs::create_dir_all(&directory).expect("a document directory");
    let document = directory.join("plugin.json");
    std::fs::write(&document, "{ \"model\": ").expect("a malformed document");
    let message = format!(
        "cannot parse the plugin document {}: expected value at line 1 column 3",
        document.display()
    );
    // The board still holds a real package: the refusal is the request's own
    // document's fault, not a board that stores nothing.
    let stand_in = board_stand_in(
        &sandbox,
        MODEL,
        BOARD_SCRIPT,
        refused("config-invalid", &message),
    );

    let output = run_call(&sandbox, "step", Some(HW_ID), true);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a broken document fails the call: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty(), "{case}: no stdout on failure");
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("config-invalid"), "{case}: {error}");
    let forwarded = error["message"].as_str().expect("a message");
    assert!(
        forwarded.contains(&document.display().to_string()),
        "{case}: the failure names the request's own document: {forwarded}"
    );
    assert_call(
        &stand_in,
        &sandbox,
        case,
        json!({"device": HW_ID, "function": "step"}),
    );
    assert_only_the_call_crossed(&stand_in, 1, case);
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// A raised script keeps its traceback in one `config-invalid`.
fn a_raised_script_keeps_its_traceback(case: &str) {
    let sandbox = Sandbox::new("call-raised-script");
    let (_document, script) =
        local_document(&sandbox, "def step():\n    raise ValueError('bad')\n");
    let stand_in = stand_in(
        &sandbox,
        refused(
            "config-invalid",
            &format!(
                "the script {script} on board 05B8FFD649769855 raised:\n\
                 Traceback (most recent call last):\nValueError: bad\n"
            ),
        ),
    );

    // A raised script exits non-zero, prints nothing on stdout, and carries the
    // traceback in one `config-invalid` on stderr.
    for json_mode in [true, false] {
        let output = run_call(&sandbox, "step", Some(HW_ID), json_mode);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{case}: a raised script is a failure in both modes: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{case}: a failed call prints nothing on stdout"
        );
        let error = stderr_json(&output);
        assert_eq!(error["kind"], json!("config-invalid"), "{case}: {error}");
        let message = error["message"].as_str().expect("a message");
        assert!(
            message.contains("ValueError: bad"),
            "{case}: the traceback travels with the failure: {message}"
        );
        assert!(
            message.contains(&script),
            "{case}: the failure names the source the bytes came from: {message}"
        );
    }
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// A raised function names the function rather than the script.
fn a_raised_function_names_the_function(case: &str) {
    let sandbox = Sandbox::new("call-raised-function");
    let stand_in = stand_in(
        &sandbox,
        refused(
            "config-invalid",
            "the function `step` on board 05B8FFD649769855 raised:\n\
             Traceback (most recent call last):\nValueError: bad\n",
        ),
    );

    let output = run_call(&sandbox, "step", Some(HW_ID), true);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a raised function: {output:?}"
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a raised function prints nothing on stdout"
    );
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("config-invalid"), "{case}: {error}");
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains("the function `step`"),
        "{case}: the failure names the function: {message}"
    );
    assert!(
        !message.contains("actions.py"),
        "{case}: the failure does not name the script: {message}"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// A spelling that only looks like a malformed hardware ID reaches the daemon and
/// keeps the failure kind it answers.
fn a_lowercase_hardware_id_reaches_the_daemon(case: &str) {
    let sandbox = Sandbox::new("call-lowercase-id");
    let stand_in = stand_in(
        &sandbox,
        refused(
            "channel-not-found",
            "no board matches `05b8ffd649769855`: it is neither a configured alias nor an \
             enumerated hw_id",
        ),
    );

    let output = run_call(&sandbox, "step", Some("05b8ffd649769855"), true);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: the daemon refuses it, not the parser: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a refused call prints nothing on stdout"
    );
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("channel-not-found"), "{case}: {error}");
    let message = error["message"].as_str().expect("a message");
    assert!(message.contains("05b8ffd649769855"), "{case}: {message}");
    assert_call(
        &stand_in,
        &sandbox,
        case,
        json!({"device": "05b8ffd649769855", "function": "step"}),
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// A Python keyword is shape-valid, so the parser forwards it and the board's
/// `SyntaxError` fails the call as `config-invalid`.
fn a_keyword_reaches_the_board_and_fails_there(case: &str) {
    let sandbox = Sandbox::new("call-keyword");
    let stand_in = stand_in(
        &sandbox,
        refused(
            "config-invalid",
            "the function `for` on board 05B8FFD649769855 raised:\n\
             Traceback (most recent call last):\nSyntaxError: invalid syntax\n",
        ),
    );

    let output = run_call(&sandbox, "for", Some(HW_ID), true);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a keyword is not an argument error: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a keyword prints no stdout"
    );
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("config-invalid"), "{case}: {error}");
    let message = error["message"].as_str().expect("a message");
    assert!(message.contains("SyntaxError"), "{case}: {message}");
    assert_call(
        &stand_in,
        &sandbox,
        case,
        json!({"device": HW_ID, "function": "for"}),
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// A raised script or function keeps its traceback in one `config-invalid`, and a
/// spelling the parser does not screen - a keyword, or something shaped like a
/// hardware ID - reaches the daemon unchanged.
#[test]
fn a_daemons_own_rejection_reaches_the_operator_unchanged() {
    let cases: [Check; 4] = [
        ("a raised script", a_raised_script_keeps_its_traceback),
        ("a raised function", a_raised_function_names_the_function),
        (
            "a lowercase hardware ID",
            a_lowercase_hardware_id_reaches_the_daemon,
        ),
        ("a keyword", a_keyword_reaches_the_board_and_fails_there),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// A daemon older than the method is `ipc-unavailable` naming `device.run`, with
/// the step that reaches a daemon able to serve it.
#[test]
fn an_older_daemon_is_ipc_unavailable_naming_the_method() {
    let sandbox = Sandbox::new("call-old-daemon");
    // The default stand-in answers `unknown-method` for `device.run`.
    let _stand_in = stand_in(&sandbox, ControlAnswer::UnknownMethod);

    let output = run_call(&sandbox, "step", Some(HW_ID), true);
    assert_eq!(
        output.status.code(),
        Some(1),
        "an old daemon leaves the call unfinished: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty(), "a failure prints no stdout");
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("ipc-unavailable"), "{error}");
    let message = error["message"].as_str().expect("a message");
    assert!(message.contains("device.run"), "{message}");
    let hint = error["hint"].as_str().expect("a hint");
    assert!(hint.contains("hand daemon stop"), "{hint}");
    sandbox.shutdown().expect("checked test cleanup");
}

/// An empty `--device` is an argument error: no endpoint is created, so no daemon
/// was involved.
fn an_empty_device_fails_before_any_daemon(case: &str) {
    let sandbox = Sandbox::new("call-empty-device");

    let output = run_call(&sandbox, "step", Some(""), true);
    assert_eq!(
        output.status.code(),
        Some(2),
        "{case}: hand call step --device \"\" must be an argument error: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a parser rejection prints no stdout"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A function that is not a Python identifier is an argument error: no endpoint is
/// created, so no daemon was involved.
fn a_malformed_function_fails_before_any_daemon(case: &str) {
    let sandbox = Sandbox::new("call-malformed-function");

    for function in ["", "1step", "a step", "a-step", "étapes"] {
        let output = run_call(&sandbox, function, Some(HW_ID), true);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{case}: hand call {function:?} must be an argument error: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{case}: hand call {function:?} prints no stdout"
        );
        let _ = function;
    }
    sandbox.shutdown().expect("checked test cleanup");
}

/// An empty `--device` and a function that is not a Python identifier are both
/// argument errors: no endpoint is created, so no daemon was involved.
#[test]
fn a_rejected_invocation_fails_before_any_daemon() {
    let cases: [Check; 2] = [
        ("an empty device", an_empty_device_fails_before_any_daemon),
        (
            "a malformed function",
            a_malformed_function_fails_before_any_daemon,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// A call that names no board sends the function alone, so the daemon's default
/// decides the board.
#[test]
fn a_call_without_a_device_sends_no_selector() {
    let sandbox = Sandbox::new("call-no-device");
    let (document, script) = local_document(&sandbox, "def step():\n    print('hello')\n");
    let stand_in = board_stand_in(
        &sandbox,
        MODEL,
        BOARD_SCRIPT,
        ran("local", &document, &script, "hello\n", false, true),
    );

    let output = run_call(&sandbox, "step", None, true);
    assert_eq!(
        output.status.code(),
        Some(0),
        "hand call failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_call(
        &stand_in,
        &sandbox,
        "no selector",
        json!({"function": "step"}),
    );
    assert_only_the_call_crossed(&stand_in, 1, "no selector");
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// Run `hand call <function> [args...] [--device <device>] [--json]` in the
/// sandbox, with `args` spelled as the operator would type them.
fn run_call_args(sandbox: &Sandbox, args: &[&str], json_mode: bool) -> std::process::Output {
    let mut argv = vec!["call"];
    argv.extend_from_slice(args);
    if json_mode {
        argv.push("--json");
    }
    sandbox.run(&argv)
}

/// Positional arguments travel in `device.run` in positional order, typed by the
/// scalar ladder, and a call that names none still sends no `args` member.
#[test]
fn positional_arguments_travel_in_device_run() {
    let case = "positional arguments travel";
    let sandbox = Sandbox::new("call-args-wire");
    let (document, script) = local_document(&sandbox, "def set_relay(a, b):\n    print('set')\n");
    let stand_in = board_stand_in(
        &sandbox,
        MODEL,
        BOARD_SCRIPT,
        ran("local", &document, &script, "set\n", false, true),
    );

    let output = run_call_args(
        &sandbox,
        &["set_relay", "1", "true", "--device", HW_ID],
        true,
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: hand call failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_last_call(
        &stand_in,
        &sandbox,
        case,
        json!({"device": HW_ID, "function": "set_relay", "args": [1, true]}),
    );

    let output = run_call_args(
        &sandbox,
        &["set_relay", "0x10", "-0.25", "null", "'dfu'"],
        true,
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: the ladder runs without --device: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_last_call(
        &stand_in,
        &sandbox,
        case,
        json!({"function": "set_relay", "args": [16, -0.25, null, "'dfu'"]}),
    );

    let output = run_call_args(&sandbox, &["step"], true);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: a zero-argument call still succeeds: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let last = call_requests(&stand_in)
        .into_iter()
        .next_back()
        .expect("a request");
    assert!(
        last["params"].get("args").is_none(),
        "{case}: a zero-argument call sends no args member: {last}"
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// Negative decimal numbers pass without `--`, and after `--` every argument -
/// hyphenated strings included - runs the same scalar ladder.
#[test]
fn negative_numbers_need_no_separator_and_the_separator_runs_the_ladder() {
    let case = "negatives and the separator";
    let sandbox = Sandbox::new("call-args-separator");
    let stand_in = stand_in(
        &sandbox,
        ran("board", PACKAGE_PATH, PACKAGE_PATH, "ok\n", false, false),
    );

    let output = run_call_args(
        &sandbox,
        &["calibrate", "-5", "-0.25", "--device", HW_ID],
        true,
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: negative numbers need no --: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_last_call(
        &stand_in,
        &sandbox,
        case,
        json!({"device": HW_ID, "function": "calibrate", "args": [-5, -0.25]}),
    );

    let output = run_call_args(
        &sandbox,
        &["send_flag", "--json", "--", "--device", "-v", "-1e-3"],
        false,
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: everything after -- runs the ladder: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_last_call(
        &stand_in,
        &sandbox,
        case,
        json!({"function": "send_flag", "args": ["--device", "-v", -0.001]}),
    );
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

/// A daemon that refuses non-empty `args` as `invalid-request` predates `args`:
/// the command reports `ipc-unavailable` naming `device.run` with the restart
/// hint, while a zero-argument call keeps the daemon's own kind.
#[test]
fn an_invalid_request_on_args_is_ipc_unavailable_naming_the_method() {
    let case = "invalid-request on args";
    let sandbox = Sandbox::new("call-args-old-daemon");
    let old_daemon = stand_in(
        &sandbox,
        refused(
            "invalid-request",
            "invalid parameters for `device.run`: unknown field `args`, expected one of \
             `device`, `function`, `cwd`",
        ),
    );

    let output = run_call_args(&sandbox, &["set_relay", "1", "--device", HW_ID], true);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a refused parameterized call fails: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty(), "{case}: no stdout on failure");
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("ipc-unavailable"), "{case}: {error}");
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains("device.run") && message.contains("arguments"),
        "{case}: the mapping names the method and the arguments: {message}"
    );
    let hint = error["hint"].as_str().expect("a hint");
    assert!(hint.contains("hand daemon stop"), "{case}: {hint}");
    drop(old_daemon);

    let plain = Sandbox::new("call-args-old-daemon-zero");
    let _plain_stand_in = stand_in(&plain, ControlAnswer::UnknownMethod);
    let output = run_call_args(&plain, &["step"], true);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a zero-argument call still fails: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let error = stderr_json(&output);
    assert_eq!(
        error["kind"],
        json!("ipc-unavailable"),
        "{case}: an unknown method keeps its mapping: {error}"
    );
    plain.shutdown().expect("checked test cleanup");
    sandbox.shutdown().expect("checked test cleanup");
}

/// Two directories on one daemon each forward their own absolute directory, so the
/// daemon pairs each one's document separately instead of the daemon choosing a
/// host-wide one.
///
/// One stand-in answers both calls, because the endpoint is one: what differs
/// between the two requests is the directory each command ran from. The scripted
/// answer is the daemon's, so this case proves the forwarding, not a resolution -
/// the document-to-package pairing is proven in the daemon's own suite.
#[test]
fn each_directory_forwards_its_own_cwd() {
    let case = "two directories on one daemon";
    let first = Sandbox::new("call-two-roots-first");
    let second = Sandbox::new("call-two-roots-second");
    let (document, script) = local_document(&first, "def step():\n    print('one')\n");
    local_document(&second, "def step():\n    print('two')\n");
    let stand_in = board_stand_in(
        &first,
        MODEL,
        BOARD_SCRIPT,
        ran("local", &document, &script, "one\n", false, true),
    );

    let output = run_call(&first, "step", Some(HW_ID), true);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case} (first): {}",
        String::from_utf8_lossy(&output.stderr)
    );

    // The second directory runs against the same endpoint: its own scratch root
    // and working directory resolve the one slot the stand-in holds.
    let output = second
        .command()
        .args(["call", "step", "--device", HW_ID, "--json"])
        .output()
        .expect("hand call runs");
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case} (second): {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let requests = call_requests(&stand_in);
    assert_eq!(requests.len(), 2, "{case}: one call from each directory");
    assert_carried_cwd(&requests[0]["params"], &first, case);
    assert_carried_cwd(&requests[1]["params"], &second, case);
    assert_ne!(
        requests[0]["params"]["cwd"], requests[1]["params"]["cwd"],
        "{case}: the two requests carry different directories"
    );
    assert_only_the_call_crossed(&stand_in, 2, case);

    drop(stand_in);
    first.shutdown().expect("checked test cleanup");
    second.shutdown().expect("checked test cleanup");
}
