use super::{
    render_call_expression, Bytes, CallArg, CallSource, Device, DeviceList, DeviceProvisionParams,
    DeviceProvisionResult, DeviceReadParams, DeviceReadResult, DeviceRunParams, DeviceRunResult,
    DeviceStatusEntry, DeviceStatusParams, DeviceStatusResult, MpRuntimeStatus,
};

#[cfg(unix)]
const CWD: &str = "/work/product";
#[cfg(windows)]
const CWD: &str = "C:\\work\\product";

fn device(dut: &str, hw_id: &str, online: bool, configured: bool) -> Device {
    Device {
        dut: dut.to_owned(),
        hw_id: hw_id.to_owned(),
        online,
        configured,
    }
}

/// A device is one object of exactly four keys, and its list is one object
/// whose only top-level member is `devices`; a fifth field would silently
/// change what every script reads.
#[test]
fn device_contract_shapes_are_exact() {
    let encoded = serde_json::to_string(&device("front-lock", "05B8FFD649769855", true, true))
        .expect("a device serializes");
    let list = DeviceList::new(vec![device(
        "05B8FFD649769855",
        "05B8FFD649769855",
        true,
        false,
    )]);
    let listed = serde_json::to_string(&list).expect("a list serializes");
    for (case, actual, expected) in [
        (
            "a device",
            encoded.clone(),
            concat!(
                r#"{"dut":"front-lock","hw_id":"05B8FFD649769855","#,
                r#""online":true,"configured":true}"#
            ),
        ),
        (
            "a device list",
            listed.clone(),
            concat!(
                r#"{"devices":[{"dut":"05B8FFD649769855","#,
                r#""hw_id":"05B8FFD649769855","online":true,"configured":false}]}"#
            ),
        ),
    ] {
        assert_eq!(actual, expected, "case {case}: the exact JSON on the wire");
    }

    let value: serde_json::Value = serde_json::from_str(&encoded).expect("valid JSON");
    let object = value.as_object().expect("a device is an object");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["configured", "dut", "hw_id", "online"],
        "case a device: exactly four keys"
    );
    let decoded: DeviceList = serde_json::from_str(&listed).expect("a list parses");
    assert_eq!(decoded, list, "case a device list: the list round-trips");
}

/// An absent selector is omitted rather than null, so a client that names no
/// board sends one member; a member this contract does not declare - a
/// pre-change client's `hw_id` above all - is a decode error rather than a
/// silently absent selector.
#[test]
fn optional_selectors_are_omitted_rather_than_null() {
    let wire = |device: Option<&str>, cwd: &str| {
        let escaped = cwd.replace('\\', "\\\\");
        match device {
            Some(device) => {
                format!(r#"{{"device":"{device}","function":"step","cwd":"{escaped}"}}"#)
            }
            None => format!(r#"{{"function":"step","cwd":"{escaped}"}}"#),
        }
    };
    for (case, actual, expected) in [
        (
            "device.run names a board",
            serde_json::to_string(&DeviceRunParams {
                device: Some("front-lock".to_owned()),
                function: "step".to_owned(),
                args: Vec::new(),
                cwd: CWD.to_owned(),
            })
            .expect("params serialize"),
            wire(Some("front-lock"), CWD),
        ),
        (
            "device.run names no board",
            serde_json::to_string(&DeviceRunParams {
                device: None,
                function: "step".to_owned(),
                args: Vec::new(),
                cwd: CWD.to_owned(),
            })
            .expect("params serialize"),
            wire(None, CWD),
        ),
        (
            "device.status names no board",
            serde_json::to_string(&DeviceStatusParams { dut: None }).expect("params serialize"),
            "{}".to_owned(),
        ),
        (
            "device.status names a board",
            serde_json::to_string(&DeviceStatusParams {
                dut: Some("front-lock".to_owned()),
            })
            .expect("params serialize"),
            r#"{"dut":"front-lock"}"#.to_owned(),
        ),
    ] {
        assert_eq!(
            actual, expected,
            "case {case}: an absent selector carries no member"
        );
    }

    let named = DeviceRunParams {
        device: Some("front-lock".to_owned()),
        function: "step".to_owned(),
        args: Vec::new(),
        cwd: CWD.to_owned(),
    };
    let decoded: DeviceRunParams =
        serde_json::from_str(&wire(Some("front-lock"), CWD)).expect("params parse");
    assert_eq!(
        decoded.device.as_deref(),
        Some("front-lock"),
        "case device.run names a board: the selector decodes"
    );
    assert_eq!(
        decoded.cwd, CWD,
        "case device.run names a board: the working directory decodes"
    );
    assert_eq!(
        decoded, named,
        "case device.run names a board: the params round-trip"
    );
    let decoded: DeviceRunParams = serde_json::from_str(&wire(None, CWD)).expect("params parse");
    assert_eq!(
        decoded.device, None,
        "case device.run names no board: the selector stays absent"
    );

    assert!(
        serde_json::from_str::<DeviceRunParams>(
            r#"{"hw_id":"05B8FFD649769855","function":"step","cwd":"/work"}"#
        )
        .is_err(),
        "case the pre-change spelling: refused, never read as an absent selector"
    );

    assert!(
        serde_json::from_str::<DeviceRunParams>(r#"{"function":"step","cwd":"work/product"}"#)
            .is_err(),
        "case a relative cwd: refused as a decode error"
    );
    assert!(
        serde_json::from_str::<DeviceRunParams>(r#"{"function":"step"}"#).is_err(),
        "case an absent cwd: refused as a decode error"
    );

    let decoded: DeviceStatusParams = serde_json::from_str("{}").expect("omitted parameters parse");
    assert_eq!(
        decoded.dut, None,
        "case device.status names no board: the selector stays absent"
    );
}

/// The answer carries exactly the eight members the CLI prints, with `source`
/// spelled `local` or `board`, and `truncated` and `injected` present either
/// way.
#[test]
fn device_run_shape_is_exact() {
    let result = DeviceRunResult {
        hw_id: "05B8FFD649769855".to_owned(),
        function: "step".to_owned(),
        source: CallSource::Local,
        document: "/home/hand/plugin.json".to_owned(),
        script: "/home/hand/actions.py".to_owned(),
        stdout: "hello\n".to_owned(),
        truncated: false,
        injected: true,
    };
    let encoded = serde_json::to_string(&result).expect("a result serializes");
    assert_eq!(
        encoded,
        concat!(
            r#"{"hw_id":"05B8FFD649769855","function":"step","#,
            r#""source":"local","#,
            r#""document":"/home/hand/plugin.json","#,
            r#""script":"/home/hand/actions.py","stdout":"hello\n","#,
            r#""truncated":false,"injected":true}"#
        )
    );
    let decoded: DeviceRunResult = serde_json::from_str(&encoded).expect("a result parses");
    assert_eq!(decoded, result);

    let board = DeviceRunResult {
        source: CallSource::Board,
        document: "/product/plugin.pkg".to_owned(),
        script: "/product/plugin.pkg".to_owned(),
        stdout: String::new(),
        truncated: true,
        injected: false,
        ..result
    };
    let encoded = serde_json::to_string(&board).expect("a board result serializes");
    assert!(
        encoded.contains(r#""source":"board""#),
        "the board copy is spelled `board`: {encoded}"
    );
    assert!(
        encoded.contains(r#""truncated":true"#),
        "`truncated` is always present: {encoded}"
    );
    assert!(
        encoded.contains(r#""injected":false"#),
        "`injected` is always present: {encoded}"
    );
    assert_eq!(CallSource::Local.as_str(), "local");
    assert_eq!(CallSource::Board.as_str(), "board");
}

/// Package bytes must survive the base64 carrier byte for byte, including
/// the bytes JSON cannot carry directly, and a blank package round-trips.
#[test]
fn device_bytes_round_trip_binary_bytes() {
    let payload = Bytes::from_bytes(&[0x00, 0xff, 0x0a, 0x80, b'A']);
    assert_eq!(payload.as_str(), "AP8KgEE=");
    assert_eq!(
        payload.decode().expect("valid base64"),
        [0x00, 0xff, 0x0a, 0x80, b'A']
    );
    assert_eq!(
        Bytes::from_bytes(&[]).decode().expect("valid base64"),
        Vec::<u8>::new()
    );
    let encoded = serde_json::to_string(&payload).expect("a payload serializes");
    assert_eq!(encoded, r#""AP8KgEE=""#, "the wire carries base64 text");
    let decoded: Bytes = serde_json::from_str(&encoded).expect("a payload parses");
    assert_eq!(decoded, payload);

    let malformed: Bytes = serde_json::from_str(r#""not base64!""#).expect("any string parses");
    assert_eq!(malformed.decode(), None);
}

/// A reachable entry carries exactly the live members the CLI prints, in the
/// order it prints them, and no `error`; an unreachable one omits every live
/// member and carries the reason, so the two shapes cannot be mixed on the
/// wire.
#[test]
fn device_status_entries_carry_only_the_members_their_reachability_supports() {
    let reachable = DeviceStatusResult {
        devices: vec![DeviceStatusEntry {
            dut: "front-lock".to_owned(),
            hw_id: "05B8FFD649769855".to_owned(),
            online: true,
            configured: true,
            reachable: true,
            protocol: Some(0),
            firmware: Some("0.1.0+fixture".to_owned()),
            uptime: Some(4_296_201_863),
            mp_runtime: Some(MpRuntimeStatus { heartbeat: 4242 }),
            error: None,
        }],
    };
    let unreachable = DeviceStatusEntry {
        dut: "ghost-lock".to_owned(),
        hw_id: "1111111111111111".to_owned(),
        online: false,
        configured: true,
        reachable: false,
        protocol: None,
        firmware: None,
        uptime: None,
        mp_runtime: None,
        error: Some("no control port enumerated".to_owned()),
    };
    let unreachable_json = serde_json::to_string(&unreachable).expect("an entry serializes");
    for (case, actual, expected) in [
        (
            "a reachable entry",
            serde_json::to_string(&reachable).expect("a status result serializes"),
            concat!(
                r#"{"devices":[{"dut":"front-lock","hw_id":"05B8FFD649769855","#,
                r#""online":true,"configured":true,"reachable":true,"#,
                r#""protocol":0,"firmware":"0.1.0+fixture","uptime":4296201863,"#,
                r#""mp_runtime":{"heartbeat":4242}}]}"#
            )
            .to_owned(),
        ),
        (
            "an unreachable entry",
            unreachable_json.clone(),
            concat!(
                r#"{"dut":"ghost-lock","hw_id":"1111111111111111","online":false,"#,
                r#""configured":true,"reachable":false,"#,
                r#""error":"no control port enumerated"}"#
            )
            .to_owned(),
        ),
    ] {
        assert_eq!(actual, expected, "case {case}: the exact JSON on the wire");
    }
    assert!(
        !unreachable_json.contains("null"),
        "case an unreachable entry: an absent member is omitted: {unreachable_json}"
    );
}

/// The provision shapes are exact - the request carries `hw_id`, `path` and
/// base64 `data` (the setup's `document` member is optional and absent here),
/// the answer `hw_id`, `path` and integer `size` - and so is
/// the read answer, which carries `hw_id`, `path` and base64 `data` and no
/// size of its own. The read request's selector is pinned in
/// `device_read_shapes_are_exact`.
#[test]
fn device_provision_and_read_shapes_are_exact() {
    let provision = DeviceProvisionParams {
        hw_id: "05B8FFD649769855".to_owned(),
        path: "/product/plugin.pkg".to_owned(),
        data: Bytes::from_bytes(b"HPKG"),
        document: None,
    };
    let provision_result = DeviceProvisionResult {
        hw_id: "05B8FFD649769855".to_owned(),
        path: "/product/plugin.pkg".to_owned(),
        size: 4,
    };
    let read_result = DeviceReadResult {
        hw_id: "05B8FFD649769855".to_owned(),
        path: "/product/plugin.pkg".to_owned(),
        data: Bytes::from_bytes(b"HPKG"),
    };
    for (case, actual, expected) in [
        (
            "provision params",
            serde_json::to_string(&provision).expect("params serialize"),
            concat!(
                r#"{"hw_id":"05B8FFD649769855","path":"/product/plugin.pkg","#,
                r#""data":"SFBLRw=="}"#
            ),
        ),
        (
            "provision result",
            serde_json::to_string(&provision_result).expect("a result serializes"),
            concat!(
                r#"{"hw_id":"05B8FFD649769855","path":"/product/plugin.pkg","#,
                r#""size":4}"#
            ),
        ),
        (
            "read result",
            serde_json::to_string(&read_result).expect("a result serializes"),
            concat!(
                r#"{"hw_id":"05B8FFD649769855","path":"/product/plugin.pkg","#,
                r#""data":"SFBLRw=="}"#
            ),
        ),
    ] {
        assert_eq!(actual, expected, "case {case}: the exact JSON on the wire");
    }

    let decoded: DeviceProvisionParams =
        serde_json::from_str(&serde_json::to_string(&provision).expect("params"))
            .expect("params parse");
    assert_eq!(
        decoded.data.decode().expect("base64"),
        b"HPKG",
        "case provision params: the base64 data decodes to the package bytes"
    );
    assert!(
        serde_json::from_str::<DeviceProvisionParams>(
            r#"{"hw_id":"05B8FFD649769855","path":"/product/plugin.pkg"}"#
        )
        .is_err(),
        "case provision params: a missing `data` member is refused"
    );
    let decoded: DeviceProvisionParams = serde_json::from_str(
        r#"{"hw_id":"05B8FFD649769855","path":"/product/plugin.pkg","data":"SFBLRw==","document":"/tmp/plugin.json"}"#,
    )
    .expect("params with the setup's document parse");
    assert_eq!(
        decoded.document.as_deref(),
        Some("/tmp/plugin.json"),
        "case provision params: the document the setup judges is carried on the wire"
    );

    let decoded: DeviceReadResult =
        serde_json::from_str(&serde_json::to_string(&read_result).expect("a result"))
            .expect("a result parses");
    assert_eq!(
        decoded.data.decode().expect("base64"),
        b"HPKG",
        "case read result: the base64 data decodes to the file bytes"
    );
    assert_eq!(
        decoded, read_result,
        "case read result: the answer round-trips"
    );
}

/// The read request's shapes are exact: the selector is an optional `device`
/// beside `path`, an absent selector is omitted rather than null, and a member
/// this contract does not declare - a pre-change client's `hw_id` above all -
/// is a decode error rather than a silently absent selector. The answer's
/// shape is pinned beside the provision shapes, which share its members.
#[test]
fn device_read_shapes_are_exact() {
    let named = DeviceReadParams {
        device: Some("05B8FFD649769855".to_owned()),
        path: "/product/plugin.pkg".to_owned(),
    };
    assert_eq!(
        serde_json::to_string(&named).expect("params serialize"),
        concat!(
            r#"{"device":"05B8FFD649769855","#,
            r#""path":"/product/plugin.pkg"}"#
        ),
        "case a named selector: the exact JSON on the wire"
    );
    let decoded: DeviceReadParams =
        serde_json::from_str(&serde_json::to_string(&named).unwrap()).expect("params parse");
    assert_eq!(
        decoded, named,
        "case a named selector: the request round-trips with no other member"
    );

    let absent = DeviceReadParams {
        device: None,
        path: "/product/plugin.pkg".to_owned(),
    };
    assert_eq!(
        serde_json::to_string(&absent).expect("params serialize"),
        r#"{"path":"/product/plugin.pkg"}"#,
        "case an absent selector: it carries no member"
    );
    let decoded: DeviceReadParams =
        serde_json::from_str(r#"{"path":"/product/plugin.pkg"}"#).expect("params parse");
    assert_eq!(
        decoded.device, None,
        "case an absent selector: it decodes as absent, never as null"
    );

    assert!(
        serde_json::from_str::<DeviceReadParams>(
            r#"{"hw_id":"05B8FFD649769855","path":"/product/plugin.pkg"}"#
        )
        .is_err(),
        "case the pre-change spelling: refused, never read as an absent selector"
    );
    assert!(
        serde_json::from_str::<DeviceReadParams>(
            r#"{"device":"05B8FFD649769855","path":"/product/plugin.pkg","cwd":"/work"}"#
        )
        .is_err(),
        "case a cwd member: refused, because a read carries no working directory"
    );
}

/// Both result shapes sort by `dut` first and `hw_id` second, whatever the
/// input order, because host enumeration and configuration order are both
/// outside this contract.
#[test]
fn device_result_sorting_is_by_dut_then_hw_id() {
    let expected = [
        ("a", "0000000000000001"),
        ("a", "0000000000000003"),
        ("b", "0000000000000002"),
    ];

    let sorted = DeviceList::new(vec![
        device("b", "0000000000000002", true, false),
        device("a", "0000000000000003", true, false),
        device("a", "0000000000000001", false, true),
    ])
    .sorted();
    let duts: Vec<(&str, &str)> = sorted
        .devices
        .iter()
        .map(|device| (device.dut.as_str(), device.hw_id.as_str()))
        .collect();
    assert_eq!(
        duts, expected,
        "case a device list: sorted by dut then hw_id"
    );

    let status = |dut: &str, hw_id: &str| DeviceStatusEntry {
        dut: dut.to_owned(),
        hw_id: hw_id.to_owned(),
        online: true,
        configured: false,
        reachable: false,
        protocol: None,
        firmware: None,
        uptime: None,
        mp_runtime: None,
        error: Some("no control port enumerated".to_owned()),
    };
    let sorted = DeviceStatusResult {
        devices: vec![
            status("b", "0000000000000002"),
            status("a", "0000000000000003"),
            status("a", "0000000000000001"),
        ],
    }
    .sorted();
    let rows: Vec<(&str, &str)> = sorted
        .devices
        .iter()
        .map(|entry| (entry.dut.as_str(), entry.hw_id.as_str()))
        .collect();
    assert_eq!(
        rows, expected,
        "case a status result: sorted by dut then hw_id"
    );
}

/// An empty `args` sends the exact wire payload a pre-`args` build sent: no
/// member exists for an older daemon to refuse, and its absence decodes as
/// empty rather than as a missing field error.
#[test]
fn device_run_args_are_omitted_when_empty() {
    let escaped = CWD.replace('\\', "\\\\");
    let params = DeviceRunParams {
        device: None,
        function: "step".to_owned(),
        args: Vec::new(),
        cwd: CWD.to_owned(),
    };
    let encoded = serde_json::to_string(&params).expect("params serialize");
    assert_eq!(
        encoded,
        format!(r#"{{"function":"step","cwd":"{escaped}"}}"#),
        "no args member travels for a zero-argument call"
    );
    let decoded: DeviceRunParams = serde_json::from_str(&encoded).expect("params parse");
    assert!(
        decoded.args.is_empty(),
        "an omitted args member decodes as empty"
    );
    let with_device = format!(r#"{{"device":"front-lock","function":"step","cwd":"{escaped}"}}"#);
    let decoded: DeviceRunParams = serde_json::from_str(&with_device).expect("params parse");
    assert!(
        decoded.args.is_empty(),
        "a request that names no args decodes with none"
    );
}

/// Scalar args travel as one JSON array and round-trip with their types
/// intact: integers stay integers, floats stay floats, strings stay strings.
#[test]
fn device_run_scalar_args_round_trip() {
    let args = vec![
        CallArg::Null,
        CallArg::Bool(true),
        CallArg::Bool(false),
        CallArg::Int(-5),
        CallArg::Float(-0.25),
        CallArg::Str("dfu".to_owned()),
    ];
    let escaped = CWD.replace('\\', "\\\\");
    let params = DeviceRunParams {
        device: None,
        function: "configure".to_owned(),
        args: args.clone(),
        cwd: CWD.to_owned(),
    };
    let encoded = serde_json::to_string(&params).expect("params serialize");
    assert!(
        encoded.contains(r#""args":[null,true,false,-5,-0.25,"dfu"]"#),
        "the scalars travel as one JSON array: {encoded}"
    );
    let decoded: DeviceRunParams = serde_json::from_str(&encoded).expect("params parse");
    assert_eq!(decoded.args, args, "the scalars round-trip");
    let wire =
        format!(r#"{{"function":"configure","args":[1,true,null,-0.5,"dfu"],"cwd":"{escaped}"}}"#);
    let decoded: DeviceRunParams = serde_json::from_str(&wire).expect("params parse");
    assert_eq!(
        decoded.args,
        [
            CallArg::Int(1),
            CallArg::Bool(true),
            CallArg::Null,
            CallArg::Float(-0.5),
            CallArg::Str("dfu".to_owned()),
        ],
        "the wire scalars decode with the types the request named"
    );
}

/// A JSON array or object inside `args` is a decode error naming the scalar
/// rule, so a composite argument never reaches a board as rendered code.
#[test]
fn device_run_rejects_non_scalar_args_at_decode_time() {
    let escaped = CWD.replace('\\', "\\\\");
    let wire = |args: &str| format!(r#"{{"function":"step","args":{args},"cwd":"{escaped}"}}"#);
    for (case, args) in [
        ("an array element", r#"[[1]]"#),
        ("an object element", r#"[{"a":1}]"#),
    ] {
        let error = serde_json::from_str::<DeviceRunParams>(&wire(args))
            .expect_err("a non-scalar arg is a decode error");
        assert!(
            error
                .to_string()
                .contains("a call argument must be a JSON scalar"),
            "case {case}: the refusal names the scalar rule: {error}"
        );
    }
}

/// Every scalar renders its deterministic Python literal, and a call
/// expression joins them in positional order: quotes, backslashes, the
/// whitespace escapes and the raw-REPL control bytes all render as ASCII
/// escapes inside single quotes, so no framing byte can travel in a string.
#[test]
fn call_arguments_render_as_python_literals_and_call_expressions() {
    assert_eq!(CallArg::Null.render_python(), "None");
    assert_eq!(CallArg::Bool(true).render_python(), "True");
    assert_eq!(CallArg::Bool(false).render_python(), "False");
    assert_eq!(CallArg::Int(-5).render_python(), "-5");
    assert_eq!(CallArg::Float(-0.25).render_python(), "-0.25");
    assert_eq!(CallArg::Float(1000.0).render_python(), "1000.0");
    assert_eq!(CallArg::Str("dfu".to_owned()).render_python(), "'dfu'");
    assert_eq!(CallArg::Str("it's".to_owned()).render_python(), "'it\\'s'");
    assert_eq!(CallArg::Str("a\\b".to_owned()).render_python(), "'a\\\\b'");
    assert_eq!(CallArg::Str("a\nb".to_owned()).render_python(), "'a\\nb'");
    assert_eq!(CallArg::Str("a\rb".to_owned()).render_python(), "'a\\rb'");
    assert_eq!(CallArg::Str("a\tb".to_owned()).render_python(), "'a\\tb'");
    assert_eq!(
        CallArg::Str("\u{1}\u{2}\u{3}\u{4}".to_owned()).render_python(),
        "'\\x01\\x02\\x03\\x04'"
    );
    assert_eq!(
        CallArg::Str("\u{0}\u{7f}".to_owned()).render_python(),
        "'\\x00\\x7f'"
    );
    assert_eq!(render_call_expression("step", &[]), "step()");
    let mixed = [
        CallArg::Int(1),
        CallArg::Bool(true),
        CallArg::Float(-0.5),
        CallArg::Null,
        CallArg::Str("dfu".to_owned()),
    ];
    assert_eq!(
        render_call_expression("configure", &mixed),
        "configure(1, True, -0.5, None, 'dfu')"
    );
}
