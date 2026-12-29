mod common;

use common::HW_ID;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::{stderr_json, Sandbox};
use hand_contracts::{
    ChannelData, JSONRPC_VERSION, METHOD_CHANNEL_LIST, METHOD_CHANNEL_READ, METHOD_CHANNEL_SEND,
    METHOD_DAEMON_STATUS,
};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

type Check = (&'static str, fn(&str));

#[derive(Debug, Clone)]
struct Call {
    method: String,
    params: Option<Value>,
}

#[derive(Debug, Clone)]
enum Answer {
    Result(Value),
    Error(Value),
}

struct ChannelStandIn {
    _server: common::StandInServer,
    calls: Arc<Mutex<Vec<Call>>>,
}

impl ChannelStandIn {
    fn start(sandbox: &Sandbox, answers: Vec<Answer>) -> Self {
        let endpoint = sandbox.endpoint().display();
        let answers = Arc::new(answers);
        let next = Arc::new(AtomicUsize::new(0));
        let calls = Arc::new(Mutex::new(Vec::new()));
        let server_calls = Arc::clone(&calls);
        let server = common::StandInServer::start(sandbox, move |connection| {
            let endpoint = endpoint.clone();
            let answers = Arc::clone(&answers);
            let next = Arc::clone(&next);
            let calls = Arc::clone(&server_calls);
            async move {
                serve_one(connection, &endpoint, answers.as_slice(), &next, &calls).await;
            }
        });
        Self {
            _server: server,
            calls,
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().expect("an unpoisoned call log").clone()
    }
}

async fn serve_one(
    connection: hand_daemon::Connection,
    endpoint: &str,
    answers: &[Answer],
    next: &AtomicUsize,
    calls: &Mutex<Vec<Call>>,
) {
    let (read_half, mut writer) = tokio::io::split(connection);
    let mut reader = BufReader::new(read_half);
    let mut line = String::new();
    if reader.read_line(&mut line).await.is_err() {
        return;
    }
    let request: Value = match serde_json::from_str(&line) {
        Ok(request) => request,
        Err(_) => return,
    };
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let response = if method == METHOD_DAEMON_STATUS {
        json!({
            "jsonrpc": JSONRPC_VERSION,
            "id": 1,
            "result": {
                "running": true,
                "pid": 4242,
                "started_at": "2026-01-01T00:00:00Z",
                "endpoint": endpoint,
                "protocol": 1,
                "connections": 1
            }
        })
    } else {
        let params = request.get("params").cloned();
        calls.lock().expect("an unpoisoned call log").push(Call {
            method: method.clone(),
            params,
        });
        let index = next.fetch_add(1, Ordering::SeqCst);
        let answer = answers.get(index).or_else(|| answers.last()).cloned();
        match answer {
            Some(Answer::Result(result)) => json!({
                "jsonrpc": JSONRPC_VERSION,
                "id": 1,
                "result": result
            }),
            Some(Answer::Error(error)) => json!({
                "jsonrpc": JSONRPC_VERSION,
                "id": 1,
                "error": error
            }),
            None => json!({
                "jsonrpc": JSONRPC_VERSION,
                "id": 1,
                "error": {"code": -32603, "message": "no scripted answer"}
            }),
        }
    };
    let mut encoded = response.to_string();
    encoded.push('\n');
    let _ = writer.write_all(encoded.as_bytes()).await;
    let _ = writer.flush().await;
}

fn entry(dut: &str, channel: &str, alias: Option<&str>, port: Option<&str>, state: &str) -> Value {
    json!({
        "dut": dut,
        "channel": channel,
        "alias": alias,
        "port": port,
        "transport": "uart",
        "state": state,
        "tx_bytes_per_sec": (state == "capturing").then_some(512),
        "rx_bytes_per_sec": (state == "capturing").then_some(3072),
    })
}

fn read_result(dut: &str, channel: &str, bytes: &[u8]) -> Value {
    json!({
        "dut": dut,
        "channel": channel,
        "data": ChannelData::from_bytes(bytes).as_str()
    })
}

fn send_result(dut: &str, channel: &str, sent: usize) -> Value {
    json!({"dut": dut, "channel": channel, "sent": sent})
}

fn table_cells(line: &str) -> Vec<String> {
    line.split(['|', '│'])
        .map(str::trim)
        .filter(|cell| !cell.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `ls --json` is exactly one `channels` object with locator-ordered rows, null
/// aliases, string or null `port` members, canonical names and no extra members.
/// The daemon names rows by model or `hw_id`; the CLI renders whatever `dut` it
/// was given, so one row here is named by the board's `hw_id`.
fn channel_ls_json_is_exact_and_locator_ordered(case: &str) {
    let sandbox = &Sandbox::new("channel_ls_json_is_exact_and_locator_ord");
    let unsorted = vec![
        entry("front-lock", "serial:3", Some("console"), None, "offline"),
        entry(HW_ID, "serial:0", None, Some("/dev/ttyUSB0"), "capturing"),
        entry(
            "front-lock",
            "swd:0",
            None,
            Some("/dev/cu.usbmodem05B8FFD649769855"),
            "offline",
        ),
        entry("front-lock", "serial:2", None, None, "offline"),
        entry(
            "front-lock",
            "serial:1",
            Some("burn"),
            Some("COM5"),
            "capturing",
        ),
    ];
    let stand_in =
        ChannelStandIn::start(sandbox, vec![Answer::Result(json!({"channels": unsorted}))]);

    let value = sandbox.json(&["channel", "ls", "--json"]);
    assert_eq!(
        value,
        json!({"channels": [
            entry(HW_ID, "serial:0", None, Some("/dev/ttyUSB0"), "capturing"),
            entry("front-lock", "serial:1", Some("burn"), Some("COM5"), "capturing"),
            entry("front-lock", "serial:2", None, None, "offline"),
            entry("front-lock", "serial:3", Some("console"), None, "offline"),
            entry(
                "front-lock",
                "swd:0",
                None,
                Some("/dev/cu.usbmodem05B8FFD649769855"),
                "offline"
            ),
        ]}),
        "{case}: the CLI sorts rows by canonical locator and prints the daemon's exact shape"
    );
    for row in value["channels"].as_array().expect("a channels array") {
        let mut keys = row
            .as_object()
            .expect("a row object")
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "alias",
                "channel",
                "dut",
                "port",
                "rx_bytes_per_sec",
                "state",
                "transport",
                "tx_bytes_per_sec"
            ],
            "{case}: each row carries exactly the eight members"
        );
    }

    let calls = stand_in.calls();
    assert_eq!(calls.len(), 1, "{case}: one channel request per invocation");
    assert_eq!(calls[0].method, METHOD_CHANNEL_LIST, "{case}");
    assert!(
        calls[0].params.is_none(),
        "{case}: an omitted --device sends no params member: {:?}",
        calls[0].params
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// `--device` is accepted and forwarded as the only list parameter.
fn channel_ls_forwards_the_device(case: &str) {
    let sandbox = &Sandbox::new("channel_ls_forwards_the_device");
    let stand_in = ChannelStandIn::start(sandbox, vec![Answer::Result(json!({"channels": []}))]);

    let value = sandbox.json(&["channel", "ls", "--device", HW_ID, "--json"]);
    assert_eq!(value, json!({"channels": []}), "{case}: {value}");
    let calls = stand_in.calls();
    assert_eq!(calls.len(), 1, "{case}: one channel request per invocation");
    assert_eq!(calls[0].method, METHOD_CHANNEL_LIST, "{case}");
    assert_eq!(
        calls[0].params,
        Some(json!({"dut": HW_ID})),
        "{case}: the selector is the only list parameter"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// An empty list is success in both modes, and the table names the eight headers
/// while replacing absent aliases and ports with `-` and non-capturing rates
/// with `N/A`.
fn channel_ls_empty_list_and_table_shape(case: &str) {
    let sandbox = &Sandbox::new("channel_ls_empty_list_and_table_shape");
    let rows = vec![
        entry(
            HW_ID,
            "serial:1",
            Some("burn"),
            Some("/dev/ttyUSB0"),
            "capturing",
        ),
        entry(HW_ID, "serial:0", None, None, "offline"),
    ];
    let stand_in = ChannelStandIn::start(
        sandbox,
        vec![
            Answer::Result(json!({"channels": []})),
            Answer::Result(json!({"channels": rows})),
        ],
    );

    let empty = sandbox.run(&["channel", "ls"]);
    assert_eq!(empty.status.code(), Some(0), "{case}: {empty:?}");
    assert_eq!(
        String::from_utf8_lossy(&empty.stdout).trim(),
        "No channels found.",
        "{case}: an empty list is not a failure"
    );

    let table = sandbox.run(&["channel", "ls"]);
    assert_eq!(
        table.status.code(),
        Some(0),
        "{case}: channel ls failed: {}",
        String::from_utf8_lossy(&table.stderr)
    );
    let table = String::from_utf8_lossy(&table.stdout);
    assert!(
        serde_json::from_str::<Value>(table.trim()).is_err(),
        "{case}: the default mode must not print JSON: {table:?}"
    );
    let header = table
        .lines()
        .find(|line| line.contains("DUT"))
        .expect("a header line");
    assert_eq!(
        table_cells(header),
        [
            "DUT",
            "CHANNEL",
            "ALIAS",
            "PORT",
            "TRANSPORT",
            "STATE",
            "TX",
            "RX"
        ],
        "{case}: the header names PORT between ALIAS and TRANSPORT"
    );
    let serial0 = table
        .lines()
        .find(|line| line.contains("serial:0"))
        .expect("the serial:0 row");
    assert!(
        serial0.contains(HW_ID)
            && serial0.contains("offline")
            && serial0.contains("serial")
            && serial0.contains("N/A")
            && !serial0.contains("burn"),
        "{case}: the serial:0 row carries the hw_id as its DUT, transport, state and N/A rates, \
         with no alias: {serial0}"
    );
    let serial1 = table
        .lines()
        .find(|line| line.contains("serial:1"))
        .expect("the serial:1 row");
    assert!(
        serial1.contains("burn")
            && serial1.contains("capturing")
            && serial1.contains("512 B/s")
            && serial1.contains("3.0 KiB/s"),
        "{case}: the serial:1 row carries its alias, state and formatted rates: {serial1}"
    );
    assert_eq!(
        table_cells(serial1)[3],
        "/dev/ttyUSB0",
        "{case}: the PORT column prints an OS port name verbatim: {serial1}"
    );
    assert_eq!(
        table_cells(serial0)[3],
        "-",
        "{case}: the PORT column prints - when a row has no port: {serial0}"
    );
    assert!(
        table.find("serial:0").expect("a position") < table.find("serial:1").expect("a position"),
        "{case}: rows are locator-ordered: {table}"
    );
    assert_eq!(
        stand_in.calls().len(),
        2,
        "{case}: one channel request per invocation"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// The list reads no document, so it never carries a `warning` member: even a
/// stale daemon that still computes one has it dropped, in both modes, with
/// stderr quiet.
fn channel_ls_never_carries_a_warning_member(case: &str) {
    let sandbox = &Sandbox::new("channel_ls_never_carries_a_warning_membe");
    let rows = vec![entry(
        "front-lock",
        "serial:0",
        Some("burn"),
        Some("/dev/ttyACM0"),
        "capturing",
    )];
    let stale = json!({"channels": rows, "warning": "a configuration file changed on disk"});
    let stand_in = ChannelStandIn::start(
        sandbox,
        vec![Answer::Result(stale.clone()), Answer::Result(stale)],
    );

    let value = sandbox.json(&["channel", "ls", "--json"]);
    assert_eq!(
        value,
        json!({"channels": rows}),
        "{case}: the object carries only channels, no warning member: {value}"
    );
    let keys: Vec<&str> = value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        ["channels"],
        "{case}: the result carries no other member: {value}"
    );

    let output = sandbox.run(&["channel", "ls"]);
    assert_eq!(output.status.code(), Some(0), "{case}: {output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("DUT") && stdout.contains("serial:0") && stdout.contains("burn"),
        "{case}: the table still renders: {stdout}"
    );
    assert!(
        serde_json::from_str::<Value>(stdout.trim()).is_err(),
        "{case}: the default mode must not print JSON: {stdout:?}"
    );
    assert!(
        output.stderr.is_empty(),
        "{case}: stderr carries no warning: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        stand_in.calls().len(),
        2,
        "{case}: one request per invocation"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// The default read sends the 4k tail, writes the decoded bytes exactly and adds
/// no newline.
fn channel_read_defaults_to_4k_and_writes_raw_bytes(case: &str) {
    let sandbox = &Sandbox::new("channel_read_defaults_to_4k_and_writes_r");
    let bytes = b"\x00\xff\nA";
    let stand_in = ChannelStandIn::start(
        sandbox,
        vec![Answer::Result(read_result("front-lock", "serial:0", bytes))],
    );

    let output = sandbox.run(&["channel", "read", "serial:0"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: channel read failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout, bytes,
        "{case}: raw mode writes exactly the selected bytes, with no added newline"
    );
    let calls = stand_in.calls();
    assert_eq!(calls.len(), 1, "{case}: one channel request per invocation");
    assert_eq!(calls[0].method, METHOD_CHANNEL_READ, "{case}");
    assert_eq!(
        calls[0].params,
        Some(json!({"channel": "serial:0", "tail": "4k"})),
        "{case}: the default tail is the 4k one"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// JSON read keeps the caller's tail spelling, still reports the canonical
/// channel for an alias, and prints exactly `dut`, `channel` and base64 `data`.
/// `--device` is the accepted selector spelling.
fn channel_read_json_uses_canonical_name_and_exact_shape(case: &str) {
    let sandbox = &Sandbox::new("channel_read_json_uses_canonical_name_an");
    let stand_in = ChannelStandIn::start(
        sandbox,
        vec![Answer::Result(read_result(
            "front-lock",
            "serial:0",
            b"\x00\xff",
        ))],
    );

    let value = sandbox.json(&[
        "channel", "read", "burn", "--device", HW_ID, "--tail", "2M", "--json",
    ]);
    assert_eq!(
        value,
        json!({"dut": "front-lock", "channel": "serial:0", "data": "AP8="}),
        "{case}: the rendering names the canonical channel and nothing else"
    );
    let calls = stand_in.calls();
    assert_eq!(
        calls[0].params,
        Some(json!({"dut": HW_ID, "channel": "burn", "tail": "2M"})),
        "{case}: the CLI forwards the caller's channel spelling and tail form"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// `--tail all` is forwarded and an empty payload is success with empty stdout.
fn channel_read_all_accepts_an_empty_payload(case: &str) {
    let sandbox = &Sandbox::new("channel_read_all_accepts_an_empty_payloa");
    let stand_in = ChannelStandIn::start(
        sandbox,
        vec![Answer::Result(read_result("front-lock", "serial:2", b""))],
    );

    let output = sandbox.run(&["channel", "read", "serial:2", "--tail", "all"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: channel read failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: an empty payload writes nothing: {:?}",
        output.stdout
    );
    assert_eq!(
        stand_in.calls()[0].params,
        Some(json!({"channel": "serial:2", "tail": "all"})),
        "{case}: the caller's tail form crosses the wire"
    );

    let json_value = sandbox.json(&["channel", "read", "serial:2", "--tail", "all", "--json"]);
    assert_eq!(
        json_value,
        json!({"dut": "front-lock", "channel": "serial:2", "data": ""}),
        "{case}: an empty payload is one object with empty data"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A daemon payload that is not valid base64 is a structured local failure with
/// no partial stdout, in both output modes.
fn channel_read_rejects_malformed_daemon_data_without_partial_output(case: &str) {
    let sandbox = &Sandbox::new("channel_read_rejects_malformed_daemon_da");
    let _stand_in = ChannelStandIn::start(
        sandbox,
        vec![Answer::Result(json!({
            "dut": "front-lock",
            "channel": "serial:0",
            "data": "not base64!"
        }))],
    );
    for args in [
        &["channel", "read", "serial:0"][..],
        &["channel", "read", "serial:0", "--json"][..],
    ] {
        let output = sandbox.run(args);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{case}: hand {args:?} must fail: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{case}: hand {args:?} leaves stdout empty"
        );
        let error = stderr_json(&output);
        assert_eq!(error["kind"], json!("ipc-unavailable"), "{case}: {error}");
    }
    sandbox.shutdown().expect("checked test cleanup");
}

fn channel_send_text_reports_the_actual_byte_count(case: &str) {
    let sandbox = &Sandbox::new("channel_send_text_reports_the_actual_byt");
    let stand_in = ChannelStandIn::start(
        sandbox,
        vec![
            Answer::Result(send_result("front-lock", "serial:0", 3)),
            Answer::Result(send_result("front-lock", "serial:0", 3)),
        ],
    );

    let value = sandbox.json(&["channel", "send", "burn", "AT", "--device", HW_ID, "--json"]);
    assert_eq!(
        value,
        json!({"dut": "front-lock", "channel": "serial:0", "sent": 3}),
        "{case}: the daemon's count is reported"
    );

    let calls = stand_in.calls();
    assert_eq!(calls.len(), 1, "{case}: one channel request per invocation");
    assert_eq!(calls[0].method, METHOD_CHANNEL_SEND, "{case}");
    assert_eq!(
        calls[0].params,
        Some(json!({
            "dut": HW_ID,
            "channel": "burn",
            "data": "QVQ=",
            "append_line_ending": true
        })),
        "{case}: text is UTF-8 base64 and asks the daemon to append the line ending"
    );

    let output = sandbox.run(&["channel", "send", "burn", "AT", "--device", HW_ID]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: channel send failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        text, "  dut: front-lock\n  channel: serial:0\n  sent: 3\n",
        "{case}: the default mode is indented text, not JSON"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

fn channel_send_raw_is_unmodified_and_reports_the_count(case: &str) {
    let sandbox = &Sandbox::new("channel_send_raw_is_unmodified_and_repor");
    let stand_in = ChannelStandIn::start(
        sandbox,
        vec![Answer::Result(send_result("front-lock", "serial:0", 4))],
    );

    let value = sandbox.json(&["channel", "send", "serial:0", "--raw", "01030D0A", "--json"]);
    assert_eq!(
        value,
        json!({"dut": "front-lock", "channel": "serial:0", "sent": 4}),
        "{case}: the daemon's count is reported"
    );
    assert_eq!(
        stand_in.calls()[0].params,
        Some(json!({
            "channel": "serial:0",
            "data": ChannelData::from_bytes(&[1, 3, 13, 10]).as_str(),
            "append_line_ending": false
        })),
        "{case}: raw bytes are unchanged and never gain a line ending"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

fn channel_send_structured_failure_leaves_stdout_empty(case: &str) {
    let sandbox = &Sandbox::new("channel_send_structured_failure_leaves_s");
    let detail = "the channel is offline: port busy";
    let stand_in = ChannelStandIn::start(
        sandbox,
        vec![Answer::Error(json!({
            "code": -32000,
            "message": "channel offline",
            "data": {
                "kind": "channel-offline",
                "message": detail,
                "hint": "wait for capture to resume"
            }
        }))],
    );
    for args in [
        &["channel", "send", "serial:0", "AT"][..],
        &["channel", "send", "serial:0", "AT", "--json"][..],
    ] {
        let output = sandbox.run(args);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{case}: hand {args:?} must fail: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{case}: hand {args:?} leaves stdout empty"
        );
        let error = stderr_json(&output);
        assert_eq!(error["kind"], json!("channel-offline"), "{case}: {error}");
        assert_eq!(error["message"], json!(detail), "{case}: {error}");
        assert_eq!(
            error["hint"],
            json!("wait for capture to resume"),
            "{case}: {error}"
        );
    }
    drop(stand_in);
    sandbox.shutdown().expect("checked test cleanup");
}

fn channel_ls_row_without_rate_members(case: &str) {
    let sandbox = &Sandbox::new("channel_ls_row_without_rate_members");
    let bare = json!({
        "dut": HW_ID,
        "channel": "serial:0",
        "alias": null,
        "transport": "uart",
        "state": "capturing"
    });
    let stand_in = ChannelStandIn::start(
        sandbox,
        vec![
            Answer::Result(json!({"channels": [bare.clone()]})),
            Answer::Result(json!({"channels": [bare]})),
        ],
    );

    let value = sandbox.json(&["channel", "ls", "--json"]);
    assert_eq!(
        value["channels"][0]["tx_bytes_per_sec"],
        Value::Null,
        "{case}: an absent tx rate is null in JSON"
    );
    assert_eq!(
        value["channels"][0]["rx_bytes_per_sec"],
        Value::Null,
        "{case}: an absent rx rate is null in JSON"
    );
    assert_eq!(
        value["channels"][0]["port"],
        Value::Null,
        "{case}: an absent port is null in JSON"
    );

    let table = sandbox.run(&["channel", "ls"]);
    assert_eq!(table.status.code(), Some(0), "{case}: {table:?}");
    let table = String::from_utf8_lossy(&table.stdout);
    assert!(
        table.contains("PORT"),
        "{case}: the table header names PORT: {table}"
    );
    let row = table
        .lines()
        .find(|line| line.contains("serial:0"))
        .expect("the serial:0 row");
    let na_count = row.split("N/A").count() - 1;
    assert_eq!(na_count, 2, "{case}: N/A appears in both TX and RX: {row}");
    assert_eq!(
        table_cells(row)[3],
        "-",
        "{case}: an absent port prints - in the PORT column: {row}"
    );
    assert_eq!(stand_in.calls().len(), 2, "{case}");
    sandbox.shutdown().expect("checked test cleanup");
}

/// A row carrying a member this build does not know still renders in both
/// modes, dropping the unknown member from JSON and keeping `port`.
fn channel_ls_row_with_an_unknown_member_renders_in_both_modes(case: &str) {
    let sandbox = &Sandbox::new("channel_ls_row_with_unknown_member");
    let mut scripted = entry(
        "front-lock",
        "serial:0",
        Some("burn"),
        Some("/dev/ttyACM1"),
        "capturing",
    );
    scripted["endpoint"] = json!({"kind": "usb", "interface": 2});
    let expected = entry(
        "front-lock",
        "serial:0",
        Some("burn"),
        Some("/dev/ttyACM1"),
        "capturing",
    );
    let stand_in = ChannelStandIn::start(
        sandbox,
        vec![
            Answer::Result(json!({"channels": [scripted.clone()]})),
            Answer::Result(json!({"channels": [scripted]})),
        ],
    );

    let value = sandbox.json(&["channel", "ls", "--json"]);
    assert_eq!(
        value,
        json!({"channels": [expected]}),
        "{case}: the unknown member is ignored and port renders unchanged: {value}"
    );

    let output = sandbox.run(&["channel", "ls"]);
    assert_eq!(output.status.code(), Some(0), "{case}: {output:?}");
    let table = String::from_utf8_lossy(&output.stdout);
    let row = table
        .lines()
        .find(|line| line.contains("serial:0"))
        .expect("the serial:0 row");
    assert_eq!(
        table_cells(row)[3],
        "/dev/ttyACM1",
        "{case}: the PORT column still renders: {row}"
    );
    assert!(
        !table.contains("endpoint"),
        "{case}: the unknown member adds no column: {table}"
    );
    assert!(output.stderr.is_empty(), "{case}: stderr stays quiet");
    assert_eq!(stand_in.calls().len(), 2, "{case}");
    sandbox.shutdown().expect("checked test cleanup");
}

/// Every `channel ls` scripted answer is rendered in both modes, the list never
/// carries a `warning` member, an unknown row member is ignored, and `--device`
/// is the forwarded selector.
#[test]
fn channel_ls_renders_the_daemons_answer_in_both_modes() {
    let cases: [Check; 6] = [
        (
            "the exact locator-ordered object",
            channel_ls_json_is_exact_and_locator_ordered,
        ),
        ("the forwarded --device", channel_ls_forwards_the_device),
        (
            "the empty list and the table shape",
            channel_ls_empty_list_and_table_shape,
        ),
        (
            "no warning member",
            channel_ls_never_carries_a_warning_member,
        ),
        (
            "a row without rate members",
            channel_ls_row_without_rate_members,
        ),
        (
            "a row with an unknown member",
            channel_ls_row_with_an_unknown_member_renders_in_both_modes,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// Every `channel read` answer is rendered as its bytes or as one object, and a
/// payload this build cannot decode never leaves partial output behind.
#[test]
fn channel_read_renders_bytes_or_one_object() {
    let cases: [Check; 4] = [
        (
            "the default 4k tail",
            channel_read_defaults_to_4k_and_writes_raw_bytes,
        ),
        (
            "the JSON rendering of an alias",
            channel_read_json_uses_canonical_name_and_exact_shape,
        ),
        (
            "an empty payload",
            channel_read_all_accepts_an_empty_payload,
        ),
        (
            "a payload that is not base64",
            channel_read_rejects_malformed_daemon_data_without_partial_output,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// Every `channel send` shape: text with its line ending, raw bytes unchanged, and
/// a structured failure that keeps its kind, message and hint.
#[test]
fn channel_send_forwards_text_raw_or_the_failure() {
    channel_send_text_reports_the_actual_byte_count("text");
    channel_send_raw_is_unmodified_and_reports_the_count("raw");
    channel_send_structured_failure_leaves_stdout_empty("a structured failure");
}

/// The removed `channel set` command and the removed `--dut` spelling are parser
/// refusals: exit `2`, no stdout, no structured error kind and no daemon started,
/// whatever files or boards exist.
#[test]
fn the_removed_channel_set_command_and_the_dut_flag_are_refused() {
    let sandbox = &Sandbox::new("channel_set_and_dut_are_removed");
    let cases: [(&str, &[&str]); 3] = [
        (
            "the removed channel set command",
            &["channel", "set", "serial:0", "--baud", "9600"],
        ),
        (
            "the removed --dut on ls",
            &["channel", "ls", "--dut", "front-lock"],
        ),
        (
            "the removed --dut on read",
            &["channel", "read", "serial:0", "--dut", "front-lock"],
        ),
    ];
    for (case, args) in cases {
        let output = sandbox.run(args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{case}: hand {args:?} must be an argument error: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{case}: hand {args:?} prints no stdout"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            serde_json::from_str::<Value>(stderr.trim()).is_err(),
            "{case}: hand {args:?} carries no structured kind: {stderr}"
        );
    }

    let output = sandbox.run(&["channel", "set", "serial:0", "--baud", "9600"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("unrecognized subcommand"),
        "the parser names the removed command: {stderr}"
    );
    let output = sandbox.run(&["channel", "ls", "--dut", "front-lock"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--dut"),
        "the parser names the removed flag: {stderr}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A five-channel board and a one-channel board both render their exact declared
/// rows in locator order, and an undeclared well-formed locator or a malformed
/// locator exits 1 with structured `channel-not-found` naming the board's
/// declared locators and addressing no channel.
#[test]
fn channel_cli_covers_five_channel_one_channel_and_not_found_refusals() {
    let sandbox = &Sandbox::new("channel_declared_sets_and_not_found");
    let stand_in = ChannelStandIn::start(
        sandbox,
        vec![
            Answer::Result(json!({
                "channels": [
                    {"dut": "hand_rp2354b", "channel": "serial:0", "alias": null, "transport": "uart", "state": "capturing"},
                    {"dut": "hand_rp2354b", "channel": "serial:1", "alias": null, "transport": "uart", "state": "capturing"},
                    {"dut": "hand_rp2354b", "channel": "serial:2", "alias": null, "transport": "uart", "state": "capturing"},
                    {"dut": "hand_rp2354b", "channel": "serial:3", "alias": null, "transport": "uart", "state": "capturing"},
                    {"dut": "hand_rp2354b", "channel": "swd:0", "alias": null, "transport": "uart", "state": "capturing"},
                ]
            })),
            Answer::Result(json!({
                "channels": [
                    {"dut": "mcu_only", "channel": "swd:0", "alias": null, "transport": "uart", "state": "capturing"},
                ]
            })),
            Answer::Error(json!({
                "code": -32000,
                "message": "channel not found",
                "data": {
                    "kind": "channel-not-found",
                    "message": "unknown channel `serial:0`: this board has swd:0",
                },
            })),
            Answer::Error(json!({
                "code": -32000,
                "message": "channel not found",
                "data": {
                    "kind": "channel-not-found",
                    "message": "unknown channel `serial:00`: this board has swd:0",
                },
            })),
        ],
    );

    let five = sandbox.json(&["channel", "ls", "--json"]);
    let names: Vec<&str> = five["channels"]
        .as_array()
        .expect("channels array")
        .iter()
        .map(|row| row["channel"].as_str().expect("channel str"))
        .collect();
    assert_eq!(
        names,
        ["serial:0", "serial:1", "serial:2", "serial:3", "swd:0"]
    );

    let one = sandbox.json(&["channel", "ls", "--json"]);
    let rows = one["channels"].as_array().expect("channels array");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["channel"], "swd:0");

    for (selector, needle) in [("serial:0", "swd:0"), ("serial:00", "swd:0")] {
        let output = sandbox.run(&["channel", "read", selector]);
        assert_eq!(output.status.code(), Some(1), "{selector}: {output:?}");
        assert!(output.stdout.is_empty(), "{selector}: empty stdout");
        let error = stderr_json(&output);
        assert_eq!(error["kind"], "channel-not-found", "{selector}: {error}");
        assert!(
            error["message"].as_str().unwrap_or("").contains(needle),
            "{selector}: {error}"
        );
    }

    let calls = stand_in.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[2].method, METHOD_CHANNEL_READ);
    assert_eq!(
        calls[2].params,
        Some(json!({"channel": "serial:0", "tail": "4k"}))
    );
    assert_eq!(calls[3].method, METHOD_CHANNEL_READ);
    assert_eq!(
        calls[3].params,
        Some(json!({"channel": "serial:00", "tail": "4k"}))
    );
    sandbox.shutdown().expect("checked test cleanup");
}
