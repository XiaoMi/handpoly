use super::{
    ChannelDeclaration, DecodeError, Decoded, DescribeRefusal, DescribeResult, Endpoint,
    EndpointDevice, Entry, ErrorKind, GetResult, ListResult, MpRuntime, PingResult, PutResult,
    RemoveResult, Request, Response, ResponseBody, StreamFrame, StreamFrameKind, StreamFrames,
    StreamOpenResult, StreamWriteResult, Transport, UartParity, UartSettings, WireError,
    BLOCK_BYTES,
};
use crate::cbor::{self, Value};
use crate::cobs;
use crate::frame;

fn keys(value: &Value) -> Vec<String> {
    value
        .entries()
        .expect("a map")
        .iter()
        .map(|(key, _)| match key {
            Value::Text(text) => text.clone(),
            other => panic!("a text key, got {other:?}"),
        })
        .collect()
}

fn ping_value() -> Value {
    PingResult {
        protocol: 1,
        firmware: "0.1.0+fixture".into(),
        hw_id: "DD8FF4B190955835".into(),
        uptime: 4_296_201_863,
        mp_runtime: MpRuntime { heartbeat: 4242 },
    }
    .to_value()
}

/// Every request builder writes its method and its members in the order the
/// specification lists them, an absent `params` means no arguments, and the
/// payload decodes back to the same request.
#[test]
fn requests_carry_their_methods_and_members_in_spec_order() {
    let put = Request::fs_put(1, "/product/actions.py", 8000, 0, &[0xAA; 4]);
    for (case, request, method, params) in [
        ("ping", Request::ping(1), "ping", None),
        (
            "fs.put",
            put.clone(),
            "fs.put",
            Some(vec![
                ("path", Value::Text("/product/actions.py".into())),
                ("size", Value::Int(8000)),
                ("offset", Value::Int(0)),
                ("data", Value::Bytes(vec![0xAA; 4])),
            ]),
        ),
        (
            "fs.get",
            Request::fs_get(2, "/product/actions.py", 4096, 3904),
            "fs.get",
            Some(vec![
                ("path", Value::Text("/product/actions.py".into())),
                ("offset", Value::Int(4096)),
                ("len", Value::Int(3904)),
            ]),
        ),
        (
            "fs.list without a prefix",
            Request::fs_list(3, None),
            "fs.list",
            None,
        ),
        (
            "fs.list with a prefix",
            Request::fs_list(3, Some("/product/")),
            "fs.list",
            Some(vec![("prefix", Value::Text("/product/".into()))]),
        ),
        (
            "fs.remove",
            Request::fs_remove(4, "/product/actions.py"),
            "fs.remove",
            Some(vec![("path", Value::Text("/product/actions.py".into()))]),
        ),
    ] {
        assert_eq!(
            request.method, method,
            "case {case}: the literal method name"
        );
        let value = request.to_value();
        match params {
            None => {
                assert_eq!(request.params, None, "case {case}: no arguments");
                assert_eq!(
                    keys(&value),
                    ["id", "method"],
                    "case {case}: the envelope omits `params`"
                );
            }
            Some(params) => {
                assert_eq!(
                    keys(&value),
                    ["id", "method", "params"],
                    "case {case}: the envelope members"
                );
                let carried = value.get("params").expect("params member");
                let names: Vec<&str> = params.iter().map(|(name, _)| *name).collect();
                assert_eq!(
                    keys(carried),
                    names,
                    "case {case}: the params members in spec order"
                );
                for (name, expected) in params {
                    assert_eq!(
                        carried.get(name),
                        Some(&expected),
                        "case {case}: the `{name}` member"
                    );
                }
            }
        }
        assert_eq!(
            Request::decode(&value),
            Ok(request),
            "case {case}: the request round-trips"
        );
    }
}

/// Every result writer writes its members in the order the specification
/// lists them, a listing keeps the order it received, and the value decodes
/// back to the same result.
#[test]
fn results_carry_their_members_in_spec_order() {
    let put = PutResult {
        next_offset: 4096,
        complete: false,
    };
    let get = GetResult {
        data: vec![0x00, 0xFF, 0x10],
        size: 8000,
        next_offset: 4096,
    };
    let listing = ListResult {
        entries: vec![
            Entry {
                path: "/product/actions.py".into(),
                size: 8000,
            },
            Entry {
                path: "/product/alias".into(),
                size: 120,
            },
        ],
    };
    let put_value = put.to_value();
    let get_value = get.to_value();
    let list_value = listing.to_value();
    let remove_value = RemoveResult.to_value();

    for (case, value, expected) in [
        ("fs.put", put_value.clone(), vec!["next_offset", "complete"]),
        (
            "fs.get",
            get_value.clone(),
            vec!["data", "size", "next_offset"],
        ),
        ("fs.list", list_value.clone(), vec!["entries"]),
        ("fs.remove", remove_value.clone(), Vec::new()),
    ] {
        assert_eq!(
            keys(&value),
            expected,
            "case {case}: the result members in spec order"
        );
    }
    assert_eq!(
        remove_value,
        Value::Map(Vec::new()),
        "case fs.remove: the result is an empty map"
    );
    let Some(Value::Array(items)) = list_value.get("entries") else {
        panic!("case fs.list: `entries` is an array");
    };
    assert_eq!(
        keys(&items[0]),
        ["path", "size"],
        "case fs.list: an entry carries path and size"
    );
    assert_eq!(
        items
            .iter()
            .map(Entry::decode)
            .collect::<Result<Vec<_>, _>>(),
        Ok(listing.entries.clone()),
        "case fs.list: the entries keep the order they received"
    );

    assert_eq!(
        PutResult::decode(&put_value),
        Ok(put),
        "case fs.put: the result round-trips"
    );
    assert_eq!(
        GetResult::decode(&get_value),
        Ok(get),
        "case fs.get: the result round-trips"
    );
    assert_eq!(
        ListResult::decode(&list_value),
        Ok(listing),
        "case fs.list: the result round-trips"
    );
    assert_eq!(
        RemoveResult::decode(&remove_value),
        Ok(RemoveResult),
        "case fs.remove: the empty map decodes"
    );
}

/// `board.describe` encodes and decodes in the fixed key order, omits absent
/// optional members (never `null`), round-trips against `describe.req.bin` and
/// `describe.res.bin`, and ignores unknown members at every map level.
#[test]
fn board_describe_round_trips_in_fixed_order_and_ignores_unknown_members() {
    let req = Request::board_describe(1);
    let req_value = req.to_value();
    assert_eq!(keys(&req_value), ["id", "method"]);
    assert_eq!(req_value.get("id"), Some(&Value::Int(1)));
    assert_eq!(
        req_value.get("method"),
        Some(&Value::Text("board.describe".into()))
    );
    assert_eq!(Request::decode(&req_value), Ok(req.clone()));
    let req_frame = std::fs::read(
        hand_test_support::fixtures::control_link_fixtures().join("describe.req.bin"),
    )
    .expect("describe.req.bin is readable");
    assert_eq!(
        frame::encode(&req.encode()).expect("request encodes"),
        req_frame,
        "describe.req.bin matches byte for byte"
    );

    let describe = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".into(),
        channels: vec![
            ChannelDeclaration {
                channel: "serial:0".into(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Attached,
                    interface: 0,
                    vid: Some(6790),
                    pid: Some(21973),
                    serial: None,
                },
            },
            ChannelDeclaration {
                channel: "swd:0".into(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Board,
                    interface: 4,
                    vid: None,
                    pid: None,
                    serial: None,
                },
            },
        ],
    };
    let res_value = describe.to_value();
    assert_eq!(keys(&res_value), ["board", "channels", "refused"]);
    assert_eq!(
        res_value.get("refused"),
        Some(&Value::Array(Vec::new())),
        "nothing refused is an empty array, not an absent member"
    );
    let Some(Value::Array(items)) = res_value.get("channels") else {
        panic!("channels is an array");
    };
    assert_eq!(keys(&items[0]), ["channel", "transport", "endpoint"]);
    assert_eq!(keys(&items[1]), ["channel", "transport", "endpoint"]);
    assert_eq!(
        keys(items[0].get("endpoint").expect("endpoint is a map")),
        ["type", "device", "interface", "vid", "pid"]
    );
    assert_eq!(
        keys(items[1].get("endpoint").expect("endpoint is a map")),
        ["type", "device", "interface"]
    );

    let res_frame = std::fs::read(
        hand_test_support::fixtures::control_link_fixtures().join("describe.res.bin"),
    )
    .expect("describe.res.bin is readable");
    assert_eq!(
        frame::encode(&Response::result(1, res_value).encode()).expect("response encodes"),
        res_frame,
        "describe.res.bin matches byte for byte"
    );

    let res_payload = cobs::decode(&res_frame[1..res_frame.len() - 1]).expect("COBS decodes");
    let decoded_envelope =
        Response::decode(&cbor::decode(&res_payload).expect("CBOR")).expect("envelope decodes");
    let Decoded::Response(response) = decoded_envelope else {
        panic!("addressed response");
    };
    let ResponseBody::Result(result_val) = response.body else {
        panic!("result body");
    };
    assert_eq!(DescribeResult::decode(&result_val), Ok(describe.clone()));

    let minimal_usb = ChannelDeclaration {
        channel: "serial:1".into(),
        transport: Transport::Uart,
        endpoint: Endpoint::Usb {
            device: EndpointDevice::Attached,
            interface: 0,
            vid: Some(6790),
            pid: Some(21973),
            serial: None,
        },
    };
    let minimal_val = minimal_usb.to_value();
    assert_eq!(
        keys(minimal_val.get("endpoint").expect("endpoint is a map")),
        ["type", "device", "interface", "vid", "pid"]
    );
    assert!(
        !cbor::encode(&minimal_val).contains(&0xf6),
        "no CBOR null byte"
    );
    assert_eq!(ChannelDeclaration::decode(&minimal_val), Ok(minimal_usb));

    let full_usb = ChannelDeclaration {
        channel: "serial:1".into(),
        transport: Transport::Uart,
        endpoint: Endpoint::Usb {
            device: EndpointDevice::Attached,
            interface: 2,
            vid: Some(6790),
            pid: Some(21973),
            serial: Some("ABC123".into()),
        },
    };
    let full_val = full_usb.to_value();
    assert_eq!(
        keys(full_val.get("endpoint").expect("endpoint is a map")),
        ["type", "device", "interface", "vid", "pid", "serial"]
    );
    assert_eq!(ChannelDeclaration::decode(&full_val), Ok(full_usb));

    let board_only = ChannelDeclaration {
        channel: "swd:0".into(),
        transport: Transport::Uart,
        endpoint: Endpoint::Usb {
            device: EndpointDevice::Board,
            interface: 6,
            vid: None,
            pid: None,
            serial: None,
        },
    };
    let board_val = board_only.to_value();
    assert_eq!(
        keys(board_val.get("endpoint").expect("endpoint is a map")),
        ["type", "device", "interface"]
    );
    assert_eq!(ChannelDeclaration::decode(&board_val), Ok(board_only));

    let empty = DescribeResult {
        refused: Vec::new(),
        board: "mcu_only".into(),
        channels: Vec::new(),
    };
    let empty_val = empty.to_value();
    assert_eq!(keys(&empty_val), ["board", "channels", "refused"]);
    assert_eq!(empty_val.get("channels"), Some(&Value::Array(Vec::new())));
    assert_eq!(DescribeResult::decode(&empty_val), Ok(empty));

    let envelope_with_unknown = Value::Map(vec![
        (Value::Text("id".into()), Value::Int(1)),
        (Value::Text("future_env".into()), Value::Bool(true)),
        (
            Value::Text("result".into()),
            Value::Map(vec![
                (
                    Value::Text("board".into()),
                    Value::Text("hand_rp2354b".into()),
                ),
                (Value::Text("future_res".into()), Value::Int(99)),
                (
                    Value::Text("channels".into()),
                    Value::Array(vec![
                        Value::Map(vec![
                            (
                                Value::Text("channel".into()),
                                Value::Text("serial:0".into()),
                            ),
                            (Value::Text("transport".into()), Value::Text("uart".into())),
                            (
                                Value::Text("endpoint".into()),
                                Value::Map(vec![
                                    (Value::Text("type".into()), Value::Text("usb".into())),
                                    (Value::Text("device".into()), Value::Text("attached".into())),
                                    (Value::Text("interface".into()), Value::Int(0)),
                                    (Value::Text("vid".into()), Value::Int(6790)),
                                    (Value::Text("pid".into()), Value::Int(21973)),
                                    (Value::Text("future_decl".into()), Value::Text("x".into())),
                                ]),
                            ),
                            (Value::Text("future_decl".into()), Value::Text("x".into())),
                        ]),
                        Value::Map(vec![
                            (Value::Text("channel".into()), Value::Text("swd:0".into())),
                            (Value::Text("transport".into()), Value::Text("uart".into())),
                            (
                                Value::Text("endpoint".into()),
                                Value::Map(vec![
                                    (Value::Text("type".into()), Value::Text("usb".into())),
                                    (Value::Text("device".into()), Value::Text("board".into())),
                                    (Value::Text("interface".into()), Value::Int(4)),
                                    (Value::Text("future_self".into()), Value::Null),
                                ]),
                            ),
                            (Value::Text("future_self".into()), Value::Null),
                        ]),
                    ]),
                ),
                (
                    Value::Text("refused".into()),
                    Value::Array(vec![Value::Map(vec![
                        (
                            Value::Text("channel".into()),
                            Value::Text("serial:9".into()),
                        ),
                        (Value::Text("reason".into()), Value::Text("future".into())),
                        (Value::Text("future_self".into()), Value::Null),
                    ])]),
                ),
            ]),
        ),
    ]);
    let Decoded::Response(decoded) =
        Response::decode(&envelope_with_unknown).expect("envelope ignores unknown")
    else {
        panic!("addressed response");
    };
    let ResponseBody::Result(decoded_res) = decoded.body else {
        panic!("result body");
    };
    let mut with_unknown = describe.clone();
    with_unknown.refused = vec![DescribeRefusal {
        channel: "serial:9".into(),
        reason: "future".into(),
    }];
    assert_eq!(
        DescribeResult::decode(&decoded_res).expect("result and declarations ignore unknown"),
        with_unknown
    );
}

/// A refusal carries `channel` then `reason` in that order, decodes back to the
/// same refusal, and a missing `refused` array is refused, never defaulted.
#[test]
fn refusals_round_trip_in_order_and_a_missing_refused_member_is_refused() {
    let refusal = DescribeRefusal {
        channel: "serial:4".into(),
        reason: "pin 16 is reserved for the DUT UART".into(),
    };
    let value = refusal.to_value();
    assert_eq!(keys(&value), ["channel", "reason"]);
    assert_eq!(DescribeRefusal::decode(&value), Ok(refusal.clone()));

    let result = DescribeResult {
        board: "hand_rp2354b".into(),
        channels: Vec::new(),
        refused: vec![refusal],
    };
    assert_eq!(DescribeResult::decode(&result.to_value()), Ok(result));

    let bare = Value::Map(vec![
        (
            Value::Text("board".into()),
            Value::Text("hand_rp2354b".into()),
        ),
        (Value::Text("channels".into()), Value::Array(Vec::new())),
    ]);
    let error = DescribeResult::decode(&bare).expect_err("refused is required");
    assert!(
        error.to_string().contains("`refused` must be an array"),
        "{error}"
    );
}

/// A declaration carries only the members this version defines, and its known
/// keys must appear in the listed order at both map levels.
#[test]
fn declarations_refuse_wrong_members_and_key_order() {
    let declaration = |endpoint: Value| {
        Value::Map(vec![
            (Value::Text("channel".into()), Value::Text("swd:0".into())),
            (Value::Text("transport".into()), Value::Text("uart".into())),
            (Value::Text("endpoint".into()), endpoint),
        ])
    };
    let board_endpoint = Value::Map(vec![
        (Value::Text("type".into()), Value::Text("usb".into())),
        (Value::Text("device".into()), Value::Text("board".into())),
        (Value::Text("interface".into()), Value::Int(6)),
    ]);

    for (case, endpoint, fragment) in [
        (
            "an endpoint of an unknown type",
            Value::Map(vec![
                (Value::Text("type".into()), Value::Text("gpio".into())),
                (Value::Text("device".into()), Value::Text("board".into())),
                (Value::Text("interface".into()), Value::Int(6)),
            ]),
            "`type` must be `usb`",
        ),
        (
            "an endpoint of an unknown device",
            Value::Map(vec![
                (Value::Text("type".into()), Value::Text("usb".into())),
                (Value::Text("device".into()), Value::Text("self".into())),
                (Value::Text("interface".into()), Value::Int(6)),
            ]),
            "`device` must be `board` or `attached`",
        ),
        (
            "an endpoint without an interface",
            Value::Map(vec![
                (Value::Text("type".into()), Value::Text("usb".into())),
                (Value::Text("device".into()), Value::Text("board".into())),
            ]),
            "`interface`",
        ),
        (
            "a board device carrying vid",
            Value::Map(vec![
                (Value::Text("type".into()), Value::Text("usb".into())),
                (Value::Text("device".into()), Value::Text("board".into())),
                (Value::Text("interface".into()), Value::Int(6)),
                (Value::Text("vid".into()), Value::Int(6790)),
            ]),
            "a `board` device carries no `vid`",
        ),
        (
            "an attached device without vid",
            Value::Map(vec![
                (Value::Text("type".into()), Value::Text("usb".into())),
                (Value::Text("device".into()), Value::Text("attached".into())),
                (Value::Text("interface".into()), Value::Int(0)),
                (Value::Text("pid".into()), Value::Int(21973)),
            ]),
            "`vid`",
        ),
        (
            "an attached device without pid",
            Value::Map(vec![
                (Value::Text("type".into()), Value::Text("usb".into())),
                (Value::Text("device".into()), Value::Text("attached".into())),
                (Value::Text("interface".into()), Value::Int(0)),
                (Value::Text("vid".into()), Value::Int(6790)),
            ]),
            "`pid`",
        ),
    ] {
        match ChannelDeclaration::decode(&declaration(endpoint)) {
            Err(DecodeError::InvalidParams(message)) => assert!(
                message.contains(fragment),
                "case {case}: the message names `{fragment}`: {message}"
            ),
            other => panic!("case {case}: expected invalid-params, got {other:?}"),
        }
    }

    let wrong_transport = Value::Map(vec![
        (
            Value::Text("channel".into()),
            Value::Text("serial:0".into()),
        ),
        (Value::Text("transport".into()), Value::Text("spi".into())),
        (Value::Text("endpoint".into()), board_endpoint.clone()),
    ]);
    match ChannelDeclaration::decode(&wrong_transport) {
        Err(DecodeError::InvalidParams(message)) => {
            assert!(
                message.contains("`transport` must be one this version defines")
                    && message.contains("serial:0"),
                "the message names the channel and the transport: {message}"
            );
        }
        other => panic!("expected invalid-params, got {other:?}"),
    }

    let reordered = Value::Map(vec![
        (Value::Text("transport".into()), Value::Text("uart".into())),
        (Value::Text("endpoint".into()), board_endpoint.clone()),
        (Value::Text("channel".into()), Value::Text("swd:0".into())),
    ]);
    match ChannelDeclaration::decode(&reordered) {
        Err(DecodeError::InvalidParams(message)) => assert!(
            message.contains("keys must appear in the order"),
            "the declaration names the order: {message}"
        ),
        other => panic!("expected invalid-params, got {other:?}"),
    }

    let reordered_endpoint = declaration(Value::Map(vec![
        (Value::Text("interface".into()), Value::Int(6)),
        (Value::Text("device".into()), Value::Text("board".into())),
        (Value::Text("type".into()), Value::Text("usb".into())),
    ]));
    match ChannelDeclaration::decode(&reordered_endpoint) {
        Err(DecodeError::InvalidParams(message)) => assert!(
            message.contains("endpoint: keys must appear in the order"),
            "the endpoint names the order: {message}"
        ),
        other => panic!("expected invalid-params, got {other:?}"),
    }

    let non_map_endpoint = Value::Map(vec![
        (Value::Text("channel".into()), Value::Text("swd:0".into())),
        (Value::Text("transport".into()), Value::Text("uart".into())),
        (Value::Text("endpoint".into()), Value::Int(6)),
    ]);
    match ChannelDeclaration::decode(&non_map_endpoint) {
        Err(DecodeError::InvalidParams(message)) => assert!(
            message.contains("`endpoint` must be a map"),
            "the message names the endpoint: {message}"
        ),
        other => panic!("expected invalid-params, got {other:?}"),
    }
}

/// The stream methods carry their members in the order the specification lists
/// them, and the stream results decode back.
#[test]
fn stream_methods_carry_their_members_and_results_round_trip() {
    let open = Request::stream_open(2, 0);
    let open_value = open.to_value();
    assert_eq!(keys(&open_value), ["id", "method", "params"]);
    let open_params = open_value.get("params").expect("params member");
    assert_eq!(keys(open_params), ["stream"]);
    assert_eq!(open_params.get("stream"), Some(&Value::Int(0)));
    assert_eq!(Request::decode(&open_value), Ok(open.clone()));

    let close_value = Request::stream_close(3, 1).to_value();
    assert_eq!(keys(close_value.get("params").expect("params")), ["stream"]);

    let settings = UartSettings {
        baud_rate: 115_200,
        data_bits: 8,
        parity: UartParity::Even,
        stop_bits: 2,
    };
    let configure_value = Request::stream_configure(4, 1, &settings).to_value();
    let configure_params = configure_value.get("params").expect("params member");
    assert_eq!(
        keys(configure_params),
        ["stream", "baud_rate", "data_bits", "parity", "stop_bits"]
    );
    assert_eq!(configure_params.get("stream"), Some(&Value::Int(1)));
    assert_eq!(
        configure_params.get("parity"),
        Some(&Value::Text("even".into()))
    );
    assert_eq!(
        UartSettings::decode(configure_params),
        Ok(settings),
        "the coding members are the params map itself"
    );
    assert_eq!(
        Request::decode(&configure_value),
        Ok(Request::stream_configure(4, 1, &settings))
    );

    let write = Request::stream_write(5, 1, b"abc");
    let write_value = write.to_value();
    let write_params = write_value.get("params").expect("params member");
    assert_eq!(keys(write_params), ["stream", "data"]);
    assert_eq!(
        write_params.get("data"),
        Some(&Value::Bytes(b"abc".to_vec()))
    );
    assert_eq!(Request::decode(&write_value), Ok(write));

    let open_result = StreamOpenResult {
        transport: Transport::Uart,
        frames: StreamFrames::Bytes,
    };
    let open_result_value = open_result.to_value();
    assert_eq!(keys(&open_result_value), ["transport", "frames"]);
    assert_eq!(
        StreamOpenResult::decode(&open_result_value),
        Ok(open_result)
    );

    let write_result_value = StreamWriteResult { accepted: 40 }.to_value();
    assert_eq!(keys(&write_result_value), ["accepted"]);
    assert_eq!(
        StreamWriteResult::decode(&write_result_value),
        Ok(StreamWriteResult { accepted: 40 })
    );
}

/// A control endpoint carries `type` and `stream` in that order and nothing
/// else; a usb endpoint refuses `stream`; a control endpoint refuses every usb
/// member. The shape round-trips through the declaration.
#[test]
fn control_endpoints_carry_stream_alone_and_refuse_usb_members() {
    let control = Endpoint::Control { stream: 0 };
    let value = control.to_value();
    assert_eq!(keys(&value), ["type", "stream"]);
    assert_eq!(value.get("type"), Some(&Value::Text("control".into())));
    assert_eq!(value.get("stream"), Some(&Value::Int(0)));
    assert_eq!(Endpoint::decode(&value), Ok(control.clone()));
    let declaration = ChannelDeclaration {
        channel: "uart:0".into(),
        transport: Transport::Uart,
        endpoint: control,
    };
    assert_eq!(
        ChannelDeclaration::decode(&declaration.to_value()),
        Ok(declaration)
    );

    let declaration_with = |extra_name: &str| {
        Value::Map(vec![
            (Value::Text("type".into()), Value::Text("control".into())),
            (Value::Text(extra_name.into()), Value::Int(6)),
            (Value::Text("stream".into()), Value::Int(0)),
        ])
    };
    for (case, value) in [
        (
            "a control endpoint carrying interface",
            declaration_with("interface"),
        ),
        (
            "a control endpoint carrying device",
            declaration_with("device"),
        ),
        ("a control endpoint carrying vid", declaration_with("vid")),
        (
            "a control endpoint carrying serial",
            declaration_with("serial"),
        ),
    ] {
        match Endpoint::decode(&value) {
            Err(DecodeError::InvalidParams(message)) => assert!(
                message.contains("a `control` endpoint carries no"),
                "case {case}: the message names the refusal: {message}"
            ),
            other => panic!("case {case}: expected invalid-params, got {other:?}"),
        }
    }

    let usb_with_stream = Value::Map(vec![
        (Value::Text("type".into()), Value::Text("usb".into())),
        (Value::Text("device".into()), Value::Text("board".into())),
        (Value::Text("interface".into()), Value::Int(6)),
        (Value::Text("stream".into()), Value::Int(0)),
    ]);
    match Endpoint::decode(&usb_with_stream) {
        Err(DecodeError::InvalidParams(message)) => assert!(
            message.contains("a `usb` endpoint carries no `stream`"),
            "the message names the refusal: {message}"
        ),
        other => panic!("expected invalid-params, got {other:?}"),
    }

    let unknown_type = Value::Map(vec![
        (Value::Text("type".into()), Value::Text("gpio".into())),
        (Value::Text("stream".into()), Value::Int(0)),
    ]);
    match Endpoint::decode(&unknown_type) {
        Err(DecodeError::InvalidParams(message)) => assert!(
            message.contains("`type` must be `usb` or `control`"),
            "the message names both types: {message}"
        ),
        other => panic!("expected invalid-params, got {other:?}"),
    }

    let without_stream = Value::Map(vec![(
        Value::Text("type".into()),
        Value::Text("control".into()),
    )]);
    match Endpoint::decode(&without_stream) {
        Err(DecodeError::InvalidParams(message)) => assert!(
            message.contains("`stream`"),
            "the message names the missing member: {message}"
        ),
        other => panic!("expected invalid-params, got {other:?}"),
    }

    let reordered = Value::Map(vec![
        (Value::Text("stream".into()), Value::Int(0)),
        (Value::Text("type".into()), Value::Text("control".into())),
    ]);
    match Endpoint::decode(&reordered) {
        Err(DecodeError::InvalidParams(message)) => assert!(
            message.contains("endpoint: keys must appear in the order"),
            "the endpoint names the order: {message}"
        ),
        other => panic!("expected invalid-params, got {other:?}"),
    }
}

/// A stream frame carries `method`, `stream` and `data` in that order and no
/// `id`; a payload with a usable id never decodes as one, and a map outside the
/// frame shape stays unaddressable.
#[test]
fn stream_frames_carry_method_stream_data_and_no_id() {
    let frame = StreamFrame {
        stream: 0,
        kind: StreamFrameKind::Data,
        data: b"abc".to_vec(),
    };
    let value = frame.to_value();
    assert_eq!(keys(&value), ["method", "stream", "data"]);
    assert_eq!(
        value.get("method"),
        Some(&Value::Text("stream.data".into()))
    );
    assert_eq!(value.get("id"), None);
    assert_eq!(StreamFrame::decode(&value), Some(frame.clone()));
    assert_eq!(Response::decode(&value), Ok(Decoded::Stream(frame)));

    let record = StreamFrame {
        stream: 3,
        kind: StreamFrameKind::Record,
        data: vec![0x00, 0xFF],
    };
    assert_eq!(
        record.to_value().get("method"),
        Some(&Value::Text("stream.record".into()))
    );
    assert_eq!(StreamFrame::decode(&record.to_value()), Some(record));

    for (case, value, expected_unaddressable) in [
        (
            "an unknown method with no id",
            Value::Map(vec![
                (Value::Text("method".into()), Value::Text("tick".into())),
                (Value::Text("data".into()), Value::Null),
            ]),
            true,
        ),
        (
            "a stream frame without data",
            Value::Map(vec![
                (
                    Value::Text("method".into()),
                    Value::Text("stream.data".into()),
                ),
                (Value::Text("stream".into()), Value::Int(0)),
            ]),
            true,
        ),
        (
            "a stream frame without stream",
            Value::Map(vec![
                (
                    Value::Text("method".into()),
                    Value::Text("stream.data".into()),
                ),
                (Value::Text("data".into()), Value::Bytes(Vec::new())),
            ]),
            true,
        ),
        (
            "a stream frame with a non-map payload",
            Value::Array(Vec::new()),
            false,
        ),
    ] {
        assert_eq!(
            StreamFrame::decode(&value),
            None,
            "case {case}: not a stream frame"
        );
        if expected_unaddressable {
            assert_eq!(
                Response::decode(&value),
                Ok(Decoded::Unaddressable),
                "case {case}: the payload stays unaddressable"
            );
        } else {
            assert!(
                matches!(Response::decode(&value), Err(DecodeError::Malformed(_))),
                "case {case}: the payload is malformed"
            );
        }
    }

    let with_id = Value::Map(vec![
        (Value::Text("id".into()), Value::Int(1)),
        (
            Value::Text("method".into()),
            Value::Text("stream.data".into()),
        ),
        (Value::Text("stream".into()), Value::Int(0)),
        (Value::Text("data".into()), Value::Bytes(b"abc".to_vec())),
    ]);
    assert_eq!(
        Response::decode(&with_id),
        Ok(Decoded::Unaddressable),
        "case a stream frame carrying an id: the response path answers"
    );
}

/// A ping result decodes its five members, ignores an unknown key at every
/// level, and refuses a missing or wrongly typed member as `invalid-params`.
#[test]
fn ping_result_decodes_and_refuses_bad_members() {
    let original = ping_value();
    let mut unknown = original.clone();
    if let Value::Map(entries) = &mut unknown {
        entries.push((Value::Text("future".into()), Value::Int(3)));
        for (key, item) in entries {
            if key == &Value::Text("mp_runtime".into()) {
                if let Value::Map(runtime) = item {
                    runtime.push((Value::Text("cores".into()), Value::Int(2)));
                }
            }
        }
    }
    let mut missing = ping_value();
    if let Value::Map(entries) = &mut missing {
        entries.retain(|(key, _)| key != &Value::Text("uptime".into()));
    }
    let mut wrong_type = ping_value();
    if let Value::Map(entries) = &mut wrong_type {
        for (key, item) in entries {
            if key == &Value::Text("protocol".into()) {
                *item = Value::Text("0".into());
            }
        }
    }

    let decoded = PingResult::decode(&unknown).expect("unknown keys are ignored");
    assert_eq!(
        decoded.uptime, 4_296_201_863,
        "case an unknown key: the known members still decode"
    );
    assert_eq!(
        decoded.mp_runtime.heartbeat, 4242,
        "case an unknown member of mp_runtime: the known counter still decodes"
    );
    assert_eq!(
        cbor::decode(&cbor::encode(&decoded.to_value())),
        Ok(original),
        "case a decoded result: the five known members round-trip"
    );

    for (case, value, fragment) in [
        ("a missing uptime", missing, "uptime"),
        ("a wrongly typed protocol", wrong_type, "protocol"),
    ] {
        match PingResult::decode(&value) {
            Err(DecodeError::InvalidParams(message)) => assert!(
                message.contains(fragment),
                "case {case}: the message names `{fragment}`: {message}"
            ),
            other => panic!("case {case}: expected invalid-params, got {other:?}"),
        }
    }
}

/// The six wire kinds decode as distinct failures, and a board's message
/// survives the wire unchanged.
#[test]
fn the_six_error_kinds_decode_distinctly_with_their_messages() {
    let mut kinds = Vec::new();
    for kind in ErrorKind::ALL {
        let response = Response::error(
            1,
            WireError {
                kind,
                message: format!("{kind} message"),
            },
        );
        let decoded = Response::decode(&response.to_value()).expect("response decodes");
        let Decoded::Response(decoded) = decoded else {
            panic!("case {kind}: an addressed response is decoded");
        };
        let ResponseBody::Error(error) = decoded.body else {
            panic!("case {kind}: an error response carries an error");
        };
        assert_eq!(error.kind, kind, "case {kind}: the kind decodes as itself");
        assert_eq!(
            error.message,
            format!("{kind} message"),
            "case {kind}: the message decodes unchanged"
        );
        kinds.push(error.kind);
    }
    kinds.dedup();
    assert_eq!(
        kinds.len(),
        ErrorKind::ALL.len(),
        "case six kinds: no two kinds decode alike"
    );

    let exact = Response::error(
        1,
        WireError {
            kind: ErrorKind::InvalidParams,
            message: "params: expected a map".into(),
        },
    );
    let decoded = Response::decode(&exact.to_value()).expect("response decodes");
    let Decoded::Response(decoded) = decoded else {
        panic!("case an exact board message: an addressed response is decoded");
    };
    let ResponseBody::Error(error) = decoded.body else {
        panic!("case an exact board message: an error response carries an error");
    };
    assert_eq!(
        error.message, "params: expected a map",
        "case an exact board message: the message survives unchanged"
    );
}

#[test]
fn request_ignores_unknown_keys() {
    let value = Value::Map(vec![
        (Value::Text("id".into()), Value::Int(7)),
        (Value::Text("method".into()), Value::Text("ping".into())),
        (Value::Text("future".into()), Value::Bool(true)),
        (
            Value::Text("params".into()),
            Value::Map(vec![(Value::Text("extra".into()), Value::Null)]),
        ),
    ]);
    let request = Request::decode(&value).expect("unknown keys are ignored");
    assert_eq!(request.id, 7);
    assert_eq!(request.method, "ping");
    assert!(request.params.is_some());
}

#[test]
fn response_without_usable_id_is_unaddressable() {
    let zero = Response::result(0, ping_value()).to_value();
    assert_eq!(Response::decode(&zero), Ok(Decoded::Unaddressable));

    let no_id = Value::Map(vec![(
        Value::Text("result".into()),
        Value::Text("event".into()),
    )]);
    assert_eq!(Response::decode(&no_id), Ok(Decoded::Unaddressable));
}

#[test]
fn a_block_of_data_survives_the_request_round_trip() {
    let data = vec![0x5A; BLOCK_BYTES];
    let request = Request::fs_put(7, "/product/actions.py", 8000, 0, &data);
    let value = request.to_value();
    let params = value.get("params").expect("params member");
    assert_eq!(params.get("data"), Some(&Value::Bytes(data)));
    assert_eq!(
        Request::decode(&cbor::decode(&cbor::encode(&value)).expect("payload decodes")),
        Ok(request)
    );
}

/// One row per result type's wrongly typed member: each is `invalid-params`
/// rather than a malformed frame, because the payload itself is well formed.
#[test]
fn wrongly_typed_result_members_are_invalid_params() {
    for (case, result, fragment) in [
        (
            "fs.put without `complete`",
            PutResult::decode(&Value::Map(vec![(
                Value::Text("next_offset".into()),
                Value::Int(0),
            )]))
            .map(|_| ()),
            "complete",
        ),
        (
            "fs.get with text `data`",
            GetResult::decode(&Value::Map(vec![(
                Value::Text("data".into()),
                Value::Text("bytes".into()),
            )]))
            .map(|_| ()),
            "data",
        ),
        (
            "an entry with a negative `size`",
            Entry::decode(&Value::Map(vec![
                (Value::Text("path".into()), Value::Text("/a".into())),
                (Value::Text("size".into()), Value::Int(-1)),
            ]))
            .map(|_| ()),
            "size",
        ),
        (
            "fs.list with a map `entries`",
            ListResult::decode(&Value::Map(vec![(
                Value::Text("entries".into()),
                Value::Map(Vec::new()),
            )]))
            .map(|_| ()),
            "entries",
        ),
        (
            "fs.remove with a non-map result",
            RemoveResult::decode(&Value::Array(Vec::new())).map(|_| ()),
            "map",
        ),
    ] {
        match result {
            Err(DecodeError::InvalidParams(message)) => assert!(
                message.contains(fragment),
                "case {case}: the message names `{fragment}`: {message}"
            ),
            other => panic!("case {case}: expected invalid-params, got {other:?}"),
        }
    }
}
