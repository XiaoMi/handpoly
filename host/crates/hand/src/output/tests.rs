use std::io::Write;

use crate::test_support::{OTHER_HW_ID, SERIAL0};
use hand_contracts::{
    CallSource, ChannelData, ChannelDataParams, ChannelLeaseParams, ChannelLeasePhase,
    ChannelReadResult, DeviceRunResult, ErrorKind,
};
use hand_daemon::channel::config::ChannelEntryFile;
use hand_daemon::plugin_package::{Layout, Section, CHANNELS_TYPE, MANIFEST_TYPE, SCRIPT_TYPE};
use hand_daemon::{FlowControl, Parity};

use super::{
    attachment_data_to, attachment_progress_to, call_to, channel_read_to, download_to,
    emit_bytes_to, emit_to, lease_line, plugin_check_to, plugin_info_to, status_report_to,
    write_stdout_bytes, BrokenPipePolicy, SectionJson, StreamOutcome,
};
use crate::download::DownloadResult;
use crate::dump::DumpResult;
use crate::plugin_check::PluginCheck;
use crate::plugin_info::PluginInfo;
use crate::status::{StatusEntry, StatusReading, StatusReport};

type Check = (&'static str, fn(&str));

/// The call's two modes carry the same facts: JSON is one object with exactly
/// the eight members, and the default is `name: value` lines carrying all
/// eight - `truncated` and `injected` included either way - with the function's
/// output after a `stdout:` line and no JSON.
#[test]
fn call_prints_the_eight_facts_in_both_modes() {
    let result = DeviceRunResult {
        hw_id: "05B8FFD649769855".to_owned(),
        function: "step".to_owned(),
        source: CallSource::Local,
        document: "/bench/plugin.json".to_owned(),
        script: "/bench/actions.py".to_owned(),
        stdout: "hello\n".to_owned(),
        truncated: false,
        injected: true,
    };

    let mut json = Vec::new();
    call_to(&mut json, &result, true).expect("a JSON call");
    let text = String::from_utf8(json).expect("UTF-8");
    let value: serde_json::Value = serde_json::from_str(text.trim()).expect("one object");
    let mut keys: Vec<&str> = value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "document",
            "function",
            "hw_id",
            "injected",
            "script",
            "source",
            "stdout",
            "truncated"
        ]
    );
    assert_eq!(value["function"], serde_json::json!("step"));
    assert_eq!(value["source"], serde_json::json!("local"));
    assert_eq!(value["truncated"], serde_json::json!(false));
    assert_eq!(value["injected"], serde_json::json!(true));

    let mut readable = Vec::new();
    call_to(&mut readable, &result, false).expect("a text call");
    let text = String::from_utf8(readable).expect("UTF-8");
    assert_eq!(
        text,
        concat!(
            "  hw_id: 05B8FFD649769855\n",
            "  function: step\n",
            "  source: local\n",
            "  document: /bench/plugin.json\n",
            "  script: /bench/actions.py\n",
            "  truncated: false\n",
            "  injected: true\n",
            "  stdout:\n",
            "hello\n"
        ),
        "the eight facts, then the function's own bytes after a stdout: line"
    );
    assert!(
        serde_json::from_str::<serde_json::Value>(text.trim()).is_err(),
        "the default mode must not print JSON"
    );

    let mut cut = Vec::new();
    call_to(
        &mut cut,
        &DeviceRunResult {
            truncated: true,
            injected: false,
            ..result
        },
        false,
    )
    .expect("a truncated call");
    let cut = String::from_utf8(cut).expect("UTF-8");
    assert!(cut.contains("  truncated: true\n"), "{cut}");
    assert!(cut.contains("  injected: false\n"), "{cut}");
    assert!(
        !cut.contains("truncated: false") && !cut.contains("injected: true"),
        "one value per flag: {cut}"
    );
    assert!(
        cut.find("truncated: true").expect("the flag")
            < cut.find("  stdout:").expect("the payload"),
        "the flags precede the function's output: {cut}"
    );
}

/// Every lifecycle notice renders one English line with exactly the facts its
/// phase carries.
#[test]
fn lease_progress_names_the_channel_phase_and_holder() {
    let cases = [
        (
            ChannelLeasePhase::Lent {
                holder: "download".to_owned(),
            },
            "serial:0 lent to download; waiting for the lease to end (Ctrl-A Ctrl-C detaches)",
        ),
        (
            ChannelLeasePhase::Released,
            "serial:0 lease ended; waiting for capture to resume automatically",
        ),
        (ChannelLeasePhase::Resumed, "serial:0 capture resumed"),
    ];
    for (phase, expected) in cases {
        let params = ChannelLeaseParams {
            dut: "front-lock".to_owned(),
            channel: SERIAL0,
            phase,
        };
        assert_eq!(lease_line(&params), expected, "{params:?}");
    }
}

/// A holder is operator text on one terminal line: its control characters are
/// escaped rather than obeyed.
#[test]
fn a_holder_cannot_forge_a_second_progress_line() {
    let params = ChannelLeaseParams {
        dut: "front-lock".to_owned(),
        channel: SERIAL0,
        phase: ChannelLeasePhase::Lent {
            holder: "down\nload\u{1b}[31m".to_owned(),
        },
    };
    let line = lease_line(&params);
    assert!(
        !line.contains('\n'),
        "a newline in the holder cannot start another line: {line}"
    );
    assert!(
        !line.contains('\u{1b}'),
        "an escape byte in the holder cannot reach the terminal: {line}"
    );
    assert!(
        line.contains(r"down\nload\u{1b}[31m"),
        "the holder stays recognisable in its escaped form: {line}"
    );
    assert_eq!(line.lines().count(), 1, "{line}");
}

/// A progress line is prefixed by the injected timestamp at second
/// resolution, ends with one newline, and is flushed as a complete line.
#[test]
fn progress_lines_are_timestamped_and_flushed() {
    let mut written = Vec::new();
    attachment_progress_to(
        &mut written,
        "2026-11-09T08:12:31Z",
        "serial:0 capture resumed",
    )
    .expect("a progress line");
    assert_eq!(
        String::from_utf8(written).expect("UTF-8"),
        "2026-11-09T08:12:31Z serial:0 capture resumed\n"
    );
}

/// A stderr that cannot be written is a local failure, not a silent drop and
/// never a panic.
#[test]
fn a_failed_progress_write_is_an_internal_error() {
    let error = attachment_progress_to(
        &mut FailingWriter,
        "2026-11-09T08:12:31Z",
        "serial:0 capture resumed",
    )
    .expect_err("a closed stderr is reported");
    let payload = error.payload();
    assert_eq!(payload.kind, ErrorKind::Internal);
    assert!(payload.message.contains("stderr"), "{}", payload.message);
}

struct FailingWriter;

impl Write for FailingWriter {
    fn write(&mut self, _buffer: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "stderr is gone",
        ))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The check reports every section the builder produced: an unknown type
/// keeps its type, offset and length instead of disappearing, and only its
/// role name is absent.
#[test]
fn plugin_check_reports_every_section_even_unnamed() {
    let named = Section {
        kind: MANIFEST_TYPE,
        offset: 40,
        length: 110,
    };
    let unnamed = Section {
        kind: 4,
        offset: 152,
        length: 4,
    };
    let channels = Section {
        kind: CHANNELS_TYPE,
        offset: 240,
        length: 43,
    };

    let named_json = serde_json::to_string(&SectionJson::from(&named)).expect("named section");
    assert_eq!(
        named_json,
        r#"{"type":1,"name":"manifest","offset":40,"length":110}"#
    );
    let unnamed_json =
        serde_json::to_string(&SectionJson::from(&unnamed)).expect("unnamed section");
    assert_eq!(unnamed_json, r#"{"type":4,"offset":152,"length":4}"#);
    let channels_json =
        serde_json::to_string(&SectionJson::from(&channels)).expect("channels section");
    assert_eq!(
        channels_json,
        r#"{"type":3,"name":"channels","offset":240,"length":43}"#
    );

    let text = super::section_line(&unnamed);
    assert!(text.contains("type 4"), "{text}");
    assert!(text.contains("offset 152"), "{text}");
    assert!(text.contains("length 4"), "{text}");
    assert!(
        super::section_line(&channels).contains("name channels"),
        "the channel section names its role: {}",
        super::section_line(&channels)
    );
    assert!(
        !text.contains("name"),
        "an unknown type has no role: {text}"
    );
    assert!(super::section_line(&named).contains("name manifest"));
}

/// `plugin check` renders its declared facts, optional version, channel entries
/// and shared package layout in both JSON and text modes.
#[test]
fn plugin_check_renders_json_and_text_modes() {
    let empty_channels = PluginCheck {
        document: std::path::PathBuf::from("/bench/plugin.json"),
        model: "lock".to_owned(),
        version: None,
        script: std::path::PathBuf::from("/bench/actions.py"),
        script_bytes: 87,
        script_outside: false,
        channels: Vec::new(),
        carriers: Vec::new(),
        package: Layout {
            total_bytes: 239,
            sections: vec![
                Section {
                    kind: MANIFEST_TYPE,
                    offset: 40,
                    length: 110,
                },
                Section {
                    kind: SCRIPT_TYPE,
                    offset: 152,
                    length: 87,
                },
                Section {
                    kind: CHANNELS_TYPE,
                    offset: 240,
                    length: 43,
                },
            ],
        },
    };

    let mut json = Vec::new();
    plugin_check_to(&mut json, &empty_channels, true).expect("JSON check");
    assert_eq!(
        String::from_utf8(json).expect("UTF-8").trim(),
        concat!(
            r#"{"document":"/bench/plugin.json","model":"lock","version":null,"#,
            r#""script":{"path":"/bench/actions.py","bytes":87,"outside":false},"#,
            r#""channels":[],"carriers":[],"package":{"total_bytes":239,"sections":["#,
            r#"{"type":1,"name":"manifest","offset":40,"length":110},"#,
            r#"{"type":2,"name":"script","offset":152,"length":87},"#,
            r#"{"type":3,"name":"channels","offset":240,"length":43}]}}"#
        )
    );

    let mut text = Vec::new();
    plugin_check_to(&mut text, &empty_channels, false).expect("text check");
    assert_eq!(
        String::from_utf8(text).expect("UTF-8"),
        concat!(
            "  document: /bench/plugin.json\n",
            "  model: lock\n",
            "  version: -\n",
            "  script.path: /bench/actions.py\n",
            "  script.bytes: 87\n",
            "  script.outside: false\n",
            "  channels: none\n",
            "  carriers: none\n",
            "  package.total_bytes: 239\n",
            "  package.section: type 1 name manifest offset 40 length 110\n",
            "  package.section: type 2 name script offset 152 length 87\n",
            "  package.section: type 3 name channels offset 240 length 43\n",
        )
    );

    let entry = ChannelEntryFile {
        channel: "serial:0".to_owned(),
        alias: Some("front".to_owned()),
        baud_rate: Some(921_600),
        data_bits: Some(8),
        parity: Some(Parity::None),
        stop_bits: Some(1),
        flow_control: Some(FlowControl::Hardware),
        line_ending: Some("\r\n".to_owned()),
        buffer_bytes: Some(4096),
    };
    let carriers = vec![
        serde_json::json!({
            "channel": "serial:0", "device": "attached",
            "vid": 41802, "pid": 54321, "interface": 2
        }),
        serde_json::json!({
            "channel": "serial:4", "device": "board",
            "peripheral": "uart", "tx": 4, "rx": 5
        }),
    ];
    let populated = PluginCheck {
        version: Some("1.2.3".to_owned()),
        script_outside: true,
        channels: vec![serde_json::to_value(&entry).expect("channel entry")],
        carriers,
        ..empty_channels
    };
    let mut json = Vec::new();
    plugin_check_to(&mut json, &populated, true).expect("JSON check with carriers");
    let json = String::from_utf8(json).expect("UTF-8");
    assert!(
        json.contains(r#""carriers":[{"channel":"serial:0","device":"attached","#),
        "the attached entry is reported first: {json}"
    );
    assert!(
        json.contains(r#""channel":"serial:4","device":"board","peripheral":"uart","tx":4,"rx":5"#),
        "the board entry keeps its device members: {json}"
    );
    assert!(
        json.contains(r#""carriers":[{"channel""#)
            && json.find(r#""carriers":"#).unwrap() < json.find(r#""package":"#).unwrap(),
        "carriers precede the package: {json}"
    );

    let mut text = Vec::new();
    plugin_check_to(&mut text, &populated, false).expect("text check with channels");
    let text = String::from_utf8(text).expect("UTF-8");
    assert!(text.contains("  version: 1.2.3\n"), "{text}");
    assert!(text.contains("  script.outside: true\n"), "{text}");
    assert!(
        text.contains(
            "  channel: channel=serial:0 alias=front baud_rate=921600 data_bits=8 parity=none stop_bits=1 flow_control=hardware line_ending=\r\n buffer_bytes=4096\n"
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "  carrier: channel=serial:0 device=attached vid=41802 pid=54321 interface=2\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("  carrier: channel=serial:4 device=board peripheral=uart tx=4 rx=5\n"),
        "{text}"
    );
}

/// `plugin info` renders the board identity and shared package layout in both
/// JSON and text modes.
#[test]
fn plugin_info_renders_json_and_text_modes() {
    let result = PluginInfo {
        hw_id: "05B8FFD649769855".to_owned(),
        path: "/product/plugin.pkg".to_owned(),
        package: Layout {
            total_bytes: 239,
            sections: vec![
                Section {
                    kind: MANIFEST_TYPE,
                    offset: 40,
                    length: 110,
                },
                Section {
                    kind: CHANNELS_TYPE,
                    offset: 152,
                    length: 43,
                },
            ],
        },
    };

    let mut json = Vec::new();
    plugin_info_to(&mut json, &result, true).expect("JSON info");
    assert_eq!(
        String::from_utf8(json).expect("UTF-8").trim(),
        concat!(
            r#"{"hw_id":"05B8FFD649769855","path":"/product/plugin.pkg","#,
            r#""package":{"total_bytes":239,"sections":["#,
            r#"{"type":1,"name":"manifest","offset":40,"length":110},"#,
            r#"{"type":3,"name":"channels","offset":152,"length":43}]}}"#
        )
    );

    let mut text = Vec::new();
    plugin_info_to(&mut text, &result, false).expect("text info");
    assert_eq!(
        String::from_utf8(text).expect("UTF-8"),
        concat!(
            "  hw_id: 05B8FFD649769855\n",
            "  path: /product/plugin.pkg\n",
            "  package.total_bytes: 239\n",
            "  package.section: type 1 name manifest offset 40 length 110\n",
            "  package.section: type 3 name channels offset 152 length 43\n",
        )
    );
}

/// `channel read` prints one JSON object or raw bytes without a newline,
/// ignores a closed pipe in raw mode, and rejects malformed base64 before
/// writing anything.
#[test]
fn channel_read_renders_both_modes_and_rejects_malformed_base64() {
    let result = ChannelReadResult {
        dut: "front-lock".to_owned(),
        channel: SERIAL0,
        data: ChannelData::from_bytes(&[0x00, 0xff]),
    };

    let mut json = Vec::new();
    channel_read_to(&mut json, &result, true).expect("JSON read");
    assert_eq!(
        String::from_utf8(json).expect("UTF-8").trim(),
        r#"{"dut":"front-lock","channel":"serial:0","data":"AP8="}"#
    );

    let mut raw = Vec::new();
    channel_read_to(&mut raw, &result, false).expect("raw read");
    assert_eq!(raw, [0x00, 0xff]);

    let empty = ChannelReadResult {
        data: ChannelData::from_bytes(&[]),
        ..result.clone()
    };
    let mut empty_out = Vec::new();
    channel_read_to(&mut empty_out, &empty, false).expect("empty raw read");
    assert!(empty_out.is_empty());

    let (reader, mut writer) = std::io::pipe().expect("a pipe");
    drop(reader);
    channel_read_to(&mut writer, &result, false).expect("closed pipe is not an error");

    let malformed = ChannelReadResult {
        data: serde_json::from_str(r#""not base64!""#).expect("channel data"),
        ..result
    };
    for json_mode in [true, false] {
        let mut out = Vec::new();
        let error = channel_read_to(&mut out, &malformed, json_mode).expect_err("bad base64");
        assert!(out.is_empty(), "malformed data writes nothing");
        assert_eq!(error.payload().kind, ErrorKind::IpcUnavailable);
    }
}

/// `write_stdout_bytes` respects the broken-pipe policy and formats other I/O
/// errors with the caller's context.
#[test]
fn write_stdout_bytes_honors_policy_and_error_context() {
    struct BrokenPipeWriter;
    impl Write for BrokenPipeWriter {
        fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "gone"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    struct OtherErrorWriter;
    impl Write for OtherErrorWriter {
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

    let mut pipe = BrokenPipeWriter;
    assert_eq!(
        write_stdout_bytes(&mut pipe, b"x", "cannot write", BrokenPipePolicy::Ignore)
            .expect("ignored"),
        StreamOutcome::Written
    );
    assert_eq!(
        write_stdout_bytes(&mut pipe, b"x", "cannot write", BrokenPipePolicy::Detach)
            .expect("detached"),
        StreamOutcome::Closed
    );

    let mut denied = OtherErrorWriter;
    let error = write_stdout_bytes(
        &mut denied,
        b"x",
        "cannot write the manual to stdout",
        BrokenPipePolicy::Ignore,
    )
    .expect_err("non-broken-pipe fails");
    assert_eq!(error.payload().kind, ErrorKind::Internal);
    assert!(
        error
            .payload()
            .message
            .starts_with("cannot write the manual to stdout: "),
        "{}",
        error.payload().message
    );
}

/// A reader that is already gone is not a command failure, and the test does
/// not race the write: the read end is dropped before the first byte.
fn a_write_to_an_already_closed_reader_is_not_an_error(case: &str) {
    let (reader, mut writer) = std::io::pipe().expect("a pipe");
    drop(reader);
    let outcome = emit_to(&mut writer, "{\"running\":true}");
    assert!(
        outcome.is_ok(),
        "{case}: a closed pipe must not fail the command: {outcome:?}"
    );
}

/// Attachment JSONL carries exactly the notification object, one line, and
/// leaves raw recording bytes alone.
fn attachment_jsonl_is_one_exact_object_per_payload(case: &str) {
    let params = ChannelDataParams {
        dut: "front-lock".to_owned(),
        channel: SERIAL0,
        data: ChannelData::from_bytes(&[0x00, 0xff, 0x0a]),
    };
    let mut json = Vec::new();
    let outcome = attachment_data_to(&mut json, &params, &[0x00, 0xff, 0x0a], true).expect("JSONL");
    assert_eq!(outcome, StreamOutcome::Written, "{case}");
    assert_eq!(
        json, b"{\"dut\":\"front-lock\",\"channel\":\"serial:0\",\"data\":\"AP8K\"}\n",
        "{case}: one exact object"
    );

    let mut raw = Vec::new();
    let outcome = attachment_data_to(&mut raw, &params, &[0x00, 0xff, 0x0a], false).expect("raw");
    assert_eq!(outcome, StreamOutcome::Written, "{case}: raw");
    assert_eq!(raw, [0x00, 0xff, 0x0a], "{case}: raw mode adds no newline");
}

/// A closed attachment reader detaches instead of turning into a failure.
fn attachment_data_ignores_a_closed_reader(case: &str) {
    let params = ChannelDataParams {
        dut: "front-lock".to_owned(),
        channel: SERIAL0,
        data: ChannelData::from_bytes(b"x"),
    };
    let (reader, mut writer) = std::io::pipe().expect("a pipe");
    drop(reader);
    let outcome =
        attachment_data_to(&mut writer, &params, b"x", false).expect("a closed pipe detaches");
    assert_eq!(
        outcome,
        StreamOutcome::Closed,
        "{case}: a closed attachment reader detaches"
    );
}

/// Raw channel bytes follow the same closed-pipe rule and add no newline.
fn raw_bytes_add_no_newline_and_ignore_a_closed_reader(case: &str) {
    let mut written = Vec::new();
    emit_bytes_to(&mut written, b"\x00\xff\n").expect("an in-memory write");
    assert_eq!(written, b"\x00\xff\n", "{case}: no added newline");

    let (reader, mut writer) = std::io::pipe().expect("a pipe");
    drop(reader);
    let outcome = emit_bytes_to(&mut writer, b"\x00\xff");
    assert!(
        outcome.is_ok(),
        "{case}: a closed pipe must not fail a raw read: {outcome:?}"
    );
}

/// The two output writers print exactly the payload they were given - one JSONL
/// object, raw bytes with no newline - and a reader that is already gone is a
/// quiet detach rather than a command failure, for every writer.
#[test]
fn every_output_writer_keeps_its_bytes_and_ignores_a_closed_reader() {
    let cases: [Check; 4] = [
        (
            "a closed line reader",
            a_write_to_an_already_closed_reader_is_not_an_error,
        ),
        (
            "one JSONL object per payload",
            attachment_jsonl_is_one_exact_object_per_payload,
        ),
        (
            "a closed attachment reader",
            attachment_data_ignores_a_closed_reader,
        ),
        (
            "raw bytes without a newline",
            raw_bytes_add_no_newline_and_ignore_a_closed_reader,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

fn reachable_entry(dut: &str, hw_id: &str) -> StatusEntry {
    StatusEntry {
        dut: dut.to_owned(),
        hw_id: hw_id.to_owned(),
        online: true,
        configured: false,
        reading: StatusReading::Reachable {
            protocol: 0,
            firmware: "0.1.0+fixture".to_owned(),
            uptime: 4_296_201_863,
            heartbeat: 4242,
        },
    }
}

fn unreachable_entry(dut: &str, hw_id: &str, error: &str) -> StatusEntry {
    StatusEntry {
        dut: dut.to_owned(),
        hw_id: hw_id.to_owned(),
        online: true,
        configured: false,
        reading: StatusReading::Unreachable {
            error: error.to_owned(),
        },
    }
}

fn render_status(report: &StatusReport, json: bool) -> (String, String) {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    status_report_to(&mut stdout, &mut stderr, report, json).expect("the report renders");
    (
        String::from_utf8(stdout).expect("stdout is UTF-8"),
        String::from_utf8(stderr).expect("stderr is UTF-8"),
    )
}

/// JSON is one object whose `devices` array keeps the report's order: the
/// fixture is already canonical, so this pins pass-through rather than a
/// renderer sort. Unreachable entries omit every live member.
fn status_json_passes_the_report_order_through_and_omits_live_members(case: &str) {
    let report = StatusReport {
        devices: vec![
            unreachable_entry("alpha-lock", OTHER_HW_ID, "no control port enumerated"),
            reachable_entry("zeta-lock", "2222222222222222"),
        ],
    };
    let (stdout, stderr) = render_status(&report, true);
    assert_eq!(
        stderr.lines().count(),
        1,
        "{case}: one reason line: {stderr:?}"
    );
    assert!(stderr.contains("alpha-lock"), "{case}: {stderr}");

    let value: serde_json::Value = serde_json::from_str(&stdout).expect("one JSON object");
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
        "{case}: the report order is passed through"
    );
    let unreachable = devices[0].as_object().expect("an entry object");
    let mut keys: Vec<&str> = unreachable.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["configured", "dut", "error", "hw_id", "online", "reachable"],
        "{case}: {unreachable:?}"
    );
    assert_eq!(
        unreachable["error"],
        serde_json::json!("no control port enumerated"),
        "{case}"
    );
    assert_eq!(unreachable["reachable"], serde_json::json!(false), "{case}");

    let reachable = devices[1].as_object().expect("an entry object");
    let mut keys: Vec<&str> = reachable.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "configured",
            "dut",
            "firmware",
            "hw_id",
            "mp_runtime",
            "online",
            "protocol",
            "reachable",
            "uptime",
        ],
        "{case}: {reachable:?}"
    );
    assert_eq!(
        reachable["mp_runtime"]["heartbeat"],
        serde_json::json!(4242),
        "{case}"
    );
    assert!(
        reachable.get("error").is_none(),
        "{case}: a reachable entry omits the reason"
    );
}

/// The table names the unreachable row, keeps the report on stdout, and puts
/// one non-JSON reason line on stderr.
fn status_table_annotates_an_unreachable_board(case: &str) {
    let report = StatusReport {
        devices: vec![
            reachable_entry("bench-lock", OTHER_HW_ID),
            unreachable_entry(
                "ghost-lock",
                "2222222222222222",
                "no control port enumerated",
            ),
        ],
    };
    let (stdout, stderr) = render_status(&report, false);

    for header in ["DUT", "HW_ID", "FIRMWARE", "UPTIME", "HEARTBEAT"] {
        assert!(
            stdout.contains(header),
            "{case}: the table has {header}: {stdout}"
        );
    }
    let ghost = stdout
        .lines()
        .find(|line| line.contains("ghost-lock"))
        .expect("the unreachable row");
    assert!(ghost.contains("unreachable"), "{case}: {ghost}");
    assert_eq!(
        ghost.matches("| -").count(),
        2,
        "{case}: uptime and heartbeat: {ghost}"
    );
    assert!(
        stdout.contains("0.1.0+fixture"),
        "{case}: the reachable row carries firmware: {stdout}"
    );

    assert_eq!(
        stderr.lines().count(),
        1,
        "{case}: one reason line: {stderr:?}"
    );
    assert!(stderr.contains("ghost-lock"), "{case}: {stderr}");
    assert!(
        stderr.contains("no control port enumerated"),
        "{case}: {stderr}"
    );
    assert!(
        !stderr.trim_start().starts_with('{'),
        "{case}: a reason line is not a JSON error object: {stderr}"
    );
}

/// An empty report still renders exactly the documented shape.
fn status_empty_report_is_one_empty_array_or_one_header_table(case: &str) {
    let report = StatusReport {
        devices: Vec::new(),
    };
    let (json, stderr) = render_status(&report, true);
    assert_eq!(json.trim(), r#"{"devices":[]}"#, "{case}: {json}");
    assert!(stderr.is_empty(), "{case}: {stderr:?}");

    let (table, stderr) = render_status(&report, false);
    assert!(table.contains("DUT"), "{case}: {table}");
    assert!(stderr.is_empty(), "{case}: {stderr:?}");
}

/// Both modes print the report the renderer was given: ordered JSON that omits
/// the live members of an unreachable entry, a table that annotates that row
/// and keeps its reason on stderr, and the empty report's documented shape.
#[test]
fn status_renders_both_modes_for_full_and_empty_reports() {
    let cases: [Check; 3] = [
        (
            "the ordered JSON",
            status_json_passes_the_report_order_through_and_omits_live_members,
        ),
        (
            "the annotated table",
            status_table_annotates_an_unreachable_board,
        ),
        (
            "the empty report",
            status_empty_report_is_one_empty_array_or_one_header_table,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// The dump's two modes carry the same six facts in the same order: JSON is one
/// object with `hw_id`, `path`, `directory`, `document`, `script` and `size`, and
/// the default is `name: value` lines carrying exactly those six.
#[test]
fn device_dump_prints_the_six_facts_in_order() {
    let result = DumpResult {
        hw_id: "05B8FFD649769855".to_owned(),
        path: "/product/plugin.pkg".to_owned(),
        directory: std::path::PathBuf::from("/export"),
        document: std::path::PathBuf::from("/export/plugin.json"),
        script: std::path::PathBuf::from("/export/actions.py"),
        size: 239,
    };

    let mut json = Vec::new();
    super::device_dump_to(&mut json, &result, true).expect("a JSON dump");
    let json = String::from_utf8(json).expect("UTF-8");
    assert_eq!(
        json.trim(),
        concat!(
            r#"{"hw_id":"05B8FFD649769855","path":"/product/plugin.pkg","#,
            r#""directory":"/export","document":"/export/plugin.json","#,
            r#""script":"/export/actions.py","size":239}"#
        ),
        "one object, six members in the documented order"
    );

    let mut text = Vec::new();
    super::device_dump_to(&mut text, &result, false).expect("a text dump");
    let text = String::from_utf8(text).expect("UTF-8");
    assert_eq!(
        text,
        concat!(
            "  hw_id: 05B8FFD649769855\n",
            "  path: /product/plugin.pkg\n",
            "  directory: /export\n",
            "  document: /export/plugin.json\n",
            "  script: /export/actions.py\n",
            "  size: 239\n"
        ),
        "the same six facts as indented text, not JSON"
    );
    assert!(
        serde_json::from_str::<serde_json::Value>(text.trim()).is_err(),
        "the default mode must not print JSON"
    );
}

/// The selected target is the third member and a text line, always as a name.
#[test]
fn download_reports_the_selected_target_third() {
    let result = DownloadResult {
        dut: "front-lock".to_owned(),
        hw_id: "05B8FFD649769855".to_owned(),
        target: "app".to_owned(),
        channel: Some("serial:0".to_owned()),
        port: Some("/dev/ttyUSB9".to_owned()),
        image: std::path::PathBuf::from("/fw/app.bin"),
        pre_download: Some("prepare".to_owned()),
        post_download: None,
        exit_code: 0,
        stdout: String::new(),
        stderr: String::new(),
    };
    let mut json = Vec::new();
    download_to(&mut json, &result, true).expect("a JSON download");
    let json = String::from_utf8(json).expect("UTF-8");
    let mut text = Vec::new();
    download_to(&mut text, &result, false).expect("a text download");
    let text = String::from_utf8(text).expect("UTF-8");

    let object: serde_json::Value = serde_json::from_str(json.trim()).expect("one object");
    let members: Vec<&str> = object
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
        "eleven members, target third"
    );
    assert_eq!(object["target"], serde_json::json!("app"));
    assert!(text.contains("  target: app\n"), "{text}");
    assert_eq!(text.lines().count(), 9, "nine facts in text mode: {text}");
}

/// The image the daemon resolved comes back verbatim on Windows. The human
/// line prints the path a reader knows, while `--json` keeps the canonical
/// spelling a script may pass on to the programmer.
#[cfg(windows)]
#[test]
fn download_prints_the_image_without_the_verbatim_prefix() {
    let result = DownloadResult {
        dut: "front-lock".to_owned(),
        hw_id: "05B8FFD649769855".to_owned(),
        target: "app".to_owned(),
        channel: Some("serial:0".to_owned()),
        port: Some("COM7".to_owned()),
        image: std::path::PathBuf::from(r"\\?\C:\state\hand\app.bin"),
        pre_download: None,
        post_download: None,
        exit_code: 0,
        stdout: String::new(),
        stderr: String::new(),
    };

    let mut text = Vec::new();
    download_to(&mut text, &result, false).expect("a text download");
    let text = String::from_utf8(text).expect("UTF-8");
    assert!(
        text.contains("  image: C:\\state\\hand\\app.bin\n"),
        "the human line drops the prefix: {text}"
    );
    assert!(!text.contains(r"\\?\"), "no prefix remains: {text}");

    let mut json = Vec::new();
    download_to(&mut json, &result, true).expect("a JSON download");
    let text = String::from_utf8(json).expect("UTF-8");
    assert!(
        text.contains(r#""image":"\\\\?\\C:\\state\\hand\\app.bin""#),
        "the JSON value keeps the canonical path: {text}"
    );
}

/// A target that borrowed no HAND UART has no channel or port to report: the
/// JSON members are `null` in their documented positions and the human lines
/// print the absent marker, so nothing invents a port, rate or locator.
#[test]
fn download_reports_an_absent_channel_and_port_without_a_value() {
    let result = DownloadResult {
        dut: "front-lock".to_owned(),
        hw_id: "05B8FFD649769855".to_owned(),
        target: "app".to_owned(),
        channel: None,
        port: None,
        image: std::path::PathBuf::from("/fw/app.bin"),
        pre_download: None,
        post_download: None,
        exit_code: 0,
        stdout: String::new(),
        stderr: String::new(),
    };
    let mut json = Vec::new();
    download_to(&mut json, &result, true).expect("a JSON download");
    let json = String::from_utf8(json).expect("UTF-8");
    let mut text = Vec::new();
    download_to(&mut text, &result, false).expect("a text download");
    let text = String::from_utf8(text).expect("UTF-8");

    let object: serde_json::Value = serde_json::from_str(json.trim()).expect("one object");
    let members: Vec<&str> = object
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
        "eleven members in their documented order"
    );
    assert_eq!(object["channel"], serde_json::Value::Null, "{json}");
    assert_eq!(object["port"], serde_json::Value::Null, "{json}");
    assert!(text.contains("  channel: -\n"), "{text}");
    assert!(text.contains("  port: -\n"), "{text}");
    assert_eq!(text.lines().count(), 9, "nine facts in text mode: {text}");
}
