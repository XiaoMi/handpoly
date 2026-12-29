use super::{
    is_reserved_channel_name, is_usable_channel_alias, CanonicalChannel, ChannelAttachAck,
    ChannelAttachParams, ChannelData, ChannelDataParams, ChannelEntry, ChannelInputParams,
    ChannelInputRefusedParams, ChannelLeaseParams, ChannelLeasePhase, ChannelLeasePort,
    ChannelLendParams, ChannelLendResult, ChannelList, ChannelReadParams, ChannelReadResult,
    ChannelReleaseParams, ChannelReleaseResult, ChannelSendResult, ChannelState, ChannelTail,
    ChannelTransport, LendDocument,
};
use crate::device::CallSource;
use crate::document::{ChannelEntryFile, Download, FlowControl, Parity, SuccessEvidence, Target};

#[cfg(unix)]
const LEND_CWD: &str = "/work/product";
#[cfg(windows)]
const LEND_CWD: &str = "C:\\work\\product";

fn entry(alias: Option<&str>, state: ChannelState, port: Option<&str>) -> ChannelEntry {
    ChannelEntry {
        dut: "front-lock".to_owned(),
        channel: CanonicalChannel::new("serial", 0),
        alias: alias.map(str::to_owned),
        port: port.map(str::to_owned),
        transport: ChannelTransport::Uart,
        state,
        tx_bytes_per_sec: (state == ChannelState::Capturing).then_some(150),
        rx_bytes_per_sec: (state == ChannelState::Capturing).then_some(300),
    }
}

/// A binary payload must survive the base64 carrier byte for byte, including
/// the bytes JSON cannot carry directly, and text that is not base64 is
/// refused instead of being written partially.
#[test]
fn channel_data_carries_binary_bytes_and_refuses_malformed_text() {
    let binary = ChannelData::from_bytes(&[0x00, 0xff, 0x0a, 0x80, b'A']);
    assert_eq!(binary.as_str(), "AP8KgEE=");
    assert_eq!(
        binary.decode().expect("valid base64"),
        [0x00, 0xff, 0x0a, 0x80, b'A']
    );
    assert_eq!(
        ChannelData::from_bytes(&[]).decode().expect("valid base64"),
        Vec::<u8>::new(),
        "case empty payload: an empty payload round-trips"
    );

    for (case, payload, wire) in [
        ("binary bytes", binary, r#""AP8KgEE=""#),
        ("empty payload", ChannelData::from_bytes(&[]), r#""""#),
    ] {
        let encoded = serde_json::to_string(&payload).expect("a payload serializes");
        assert_eq!(encoded, wire, "case {case}: the wire carries base64 text");
        let decoded: ChannelData = serde_json::from_str(&encoded).expect("a payload parses");
        assert_eq!(decoded, payload, "case {case}: the payload round-trips");
    }

    let malformed: ChannelData =
        serde_json::from_str(r#""not base64!""#).expect("any string parses");
    assert_eq!(
        malformed.decode(),
        None,
        "case malformed text: text that is not base64 is refused"
    );
}

/// The `channel.list` shapes: eight entry keys with `alias` and `port` (a string
/// or null) and a non-capturing row's rates null, one top-level `channels`
/// array, and no other member - the list reads the cached package alone and
/// carries no warning.
#[test]
fn channel_list_shapes_are_exact() {
    for (case, actual, expected) in [
        (
            "entry without an alias",
            serde_json::to_string(&entry(None, ChannelState::Capturing, Some("/dev/ttyUSB0")))
                .expect("an entry"),
            concat!(
                r#"{"dut":"front-lock","channel":"serial:0","alias":null,"#,
                r#""port":"/dev/ttyUSB0","transport":"uart","state":"capturing","#,
                r#""tx_bytes_per_sec":150,"rx_bytes_per_sec":300}"#
            ),
        ),
        (
            "entry with an alias",
            serde_json::to_string(&entry(Some("burn"), ChannelState::Offline, None))
                .expect("an entry"),
            concat!(
                r#"{"dut":"front-lock","channel":"serial:0","alias":"burn","#,
                r#""port":null,"transport":"uart","state":"offline","#,
                r#""tx_bytes_per_sec":null,"rx_bytes_per_sec":null}"#
            ),
        ),
        (
            "empty list",
            serde_json::to_string(&ChannelList::empty()).expect("an empty list serializes"),
            r#"{"channels":[]}"#,
        ),
    ] {
        assert_eq!(actual, expected, "case {case}: the exact JSON on the wire");
    }

    let value: serde_json::Value = serde_json::from_str(
        &serde_json::to_string(&entry(None, ChannelState::Capturing, Some("/dev/ttyUSB0")))
            .expect("an entry"),
    )
    .expect("valid JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "dut": "front-lock",
            "channel": "serial:0",
            "alias": null,
            "port": "/dev/ttyUSB0",
            "transport": "uart",
            "state": "capturing",
            "tx_bytes_per_sec": 150,
            "rx_bytes_per_sec": 300
        }),
        "case entry without an alias: exactly dut, channel, alias, port, transport, state and the two rates"
    );

    let list = ChannelList {
        channels: vec![entry(Some("burn"), ChannelState::Capturing, Some("COM5"))],
    };
    let value: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(&list).expect("a list serializes"))
            .expect("valid JSON");
    assert_eq!(
        value.as_object().expect("an object").keys().count(),
        1,
        "case one entry: a list result has one top-level member"
    );
    assert_eq!(
        value["channels"][0]["channel"], "serial:0",
        "case one entry: the row carries its canonical channel"
    );

    let plain = ChannelList::empty();
    let encoded = serde_json::to_string(&plain).expect("a plain list serializes");
    assert_eq!(encoded, r#"{"channels":[]}"#, "the empty list is exact");

    let decoded: ChannelList = serde_json::from_str(r#"{"channels":[],"warning":"a broken file"}"#)
        .expect("a result with a stray member still decodes");
    assert_eq!(decoded, plain, "the stray member is ignored");
}

/// A row from an older daemon that omits `port` and both rate members decodes
/// them to `None` and re-encodes with all three members written as `null`.
#[test]
fn entry_without_rate_members_decodes_absent_and_encodes_null() {
    let decoded: ChannelEntry = serde_json::from_str(
        r#"{"dut":"front-lock","channel":"serial:0","alias":null,"transport":"uart","state":"capturing"}"#,
    )
    .expect("a row without port and rate members decodes");
    assert_eq!(decoded.port, None);
    assert_eq!(decoded.tx_bytes_per_sec, None);
    assert_eq!(decoded.rx_bytes_per_sec, None);
    assert_eq!(decoded.state, ChannelState::Capturing);
    assert_eq!(
        serde_json::to_string(&decoded).expect("re-encodes"),
        concat!(
            r#"{"dut":"front-lock","channel":"serial:0","alias":null,"#,
            r#""port":null,"transport":"uart","state":"capturing","#,
            r#""tx_bytes_per_sec":null,"rx_bytes_per_sec":null}"#
        )
    );
}

/// A row carrying a member this build does not know decodes with that member
/// ignored, so a newer daemon's extra member never breaks an older reader.
#[test]
fn entry_with_an_unknown_member_decodes_with_it_ignored() {
    let expected = entry(None, ChannelState::Capturing, Some("/dev/ttyACM0"));
    let wire = concat!(
        r#"{"dut":"front-lock","channel":"serial:0","alias":null,"#,
        r#""port":"/dev/ttyACM0","transport":"uart","state":"capturing","#,
        r#""tx_bytes_per_sec":150,"rx_bytes_per_sec":300,"endpoint":{"stream":2}}"#
    );
    let decoded: ChannelEntry = serde_json::from_str(wire).expect("an extra member is ignored");
    assert_eq!(decoded, expected);
    let encoded: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(&decoded).expect("re-encodes"))
            .expect("valid JSON");
    assert!(encoded.get("endpoint").is_none());
}

/// Read, send and attach shapes carry no extra members.
#[test]
fn channel_result_shapes_are_exact() {
    let read = ChannelReadResult {
        dut: "front-lock".to_owned(),
        channel: CanonicalChannel::new("serial", 0),
        data: ChannelData::from_bytes(b"boot"),
    };
    assert_eq!(
        serde_json::to_string(&read).expect("a read result serializes"),
        r#"{"dut":"front-lock","channel":"serial:0","data":"Ym9vdA=="}"#
    );

    let sent = ChannelSendResult {
        dut: "front-lock".to_owned(),
        channel: CanonicalChannel::new("serial", 0),
        sent: 3,
    };
    assert_eq!(
        serde_json::to_string(&sent).expect("a send result serializes"),
        r#"{"dut":"front-lock","channel":"serial:0","sent":3}"#
    );

    let ack = ChannelAttachAck {
        dut: "front-lock".to_owned(),
        channel: CanonicalChannel::new("serial", 0),
    };
    assert_eq!(
        serde_json::to_string(&ack).expect("an attach acknowledgement serializes"),
        r#"{"dut":"front-lock","channel":"serial:0"}"#
    );
}

/// The two notification payloads are the only members each carries.
#[test]
fn channel_notification_params_are_exact() {
    let data = ChannelDataParams {
        dut: "front-lock".to_owned(),
        channel: CanonicalChannel::new("serial", 0),
        data: ChannelData::from_bytes(b"boot"),
    };
    assert_eq!(
        serde_json::to_string(&data).expect("notification params serialize"),
        r#"{"dut":"front-lock","channel":"serial:0","data":"Ym9vdA=="}"#
    );

    let input = ChannelInputParams {
        data: ChannelData::from_bytes(&[0x41, 0x54]),
    };
    assert_eq!(
        serde_json::to_string(&input).expect("notification params serialize"),
        r#"{"data":"QVQ="}"#
    );
}

/// The lease notification is the only place an attachment learns about its
/// channel's lease, so its three wire forms are pinned literally: `holder`
/// accompanies `lent` alone and every phase round-trips.
#[test]
fn channel_lease_notification_shapes_are_exact() {
    let cases = [
        (
            "lent",
            ChannelLeasePhase::Lent {
                holder: "download".to_owned(),
            },
            concat!(
                r#"{"dut":"front-lock","channel":"serial:0","phase":"lent","#,
                r#""holder":"download"}"#
            ),
        ),
        (
            "released",
            ChannelLeasePhase::Released,
            r#"{"dut":"front-lock","channel":"serial:0","phase":"released"}"#,
        ),
        (
            "resumed",
            ChannelLeasePhase::Resumed,
            r#"{"dut":"front-lock","channel":"serial:0","phase":"resumed"}"#,
        ),
    ];
    for (case, phase, wire) in cases {
        assert_eq!(phase.as_str(), case, "case {case}: the phase's wire string");
        let params = ChannelLeaseParams {
            dut: "front-lock".to_owned(),
            channel: CanonicalChannel::new("serial", 0),
            phase: phase.clone(),
        };
        assert_eq!(
            serde_json::to_string(&params).expect("params serialize"),
            wire,
            "case {case}: the exact JSON on the wire"
        );
        let decoded: ChannelLeaseParams = serde_json::from_str(wire).expect("params parse");
        assert_eq!(decoded, params, "case {case}: the payload round-trips");
    }
    assert_eq!(
        serde_json::to_string(&ChannelLeaseParams {
            dut: "front-lock".to_owned(),
            channel: CanonicalChannel::new("swd", 0),
            phase: ChannelLeasePhase::Lent {
                holder: "vendor-tool".to_owned(),
            },
        })
        .expect("params serialize"),
        concat!(
            r#"{"dut":"front-lock","channel":"swd:0","phase":"lent","#,
            r#""holder":"vendor-tool"}"#
        ),
        "case swd:0: the canonical channel travels with the phase"
    );
}

/// A malformed lease notification is refused while decoding, so a phase that
/// is unknown, a `lent` without its holder and a holder on another phase are
/// never read as a lifecycle fact.
#[test]
fn channel_lease_notification_refuses_malformed_payloads() {
    let well_formed = concat!(
        r#"{"dut":"front-lock","channel":"serial:0","phase":"lent","#,
        r#""holder":"download"}"#
    );
    assert!(
        serde_json::from_str::<ChannelLeaseParams>(well_formed).is_ok(),
        "case a well-formed payload: the refusals below are not blanket"
    );
    for (case, wire) in [
        (
            "an unknown phase",
            r#"{"dut":"front-lock","channel":"serial:0","phase":"paused"}"#,
        ),
        (
            "a lent without its holder",
            r#"{"dut":"front-lock","channel":"serial:0","phase":"lent"}"#,
        ),
        (
            "a released with a holder",
            concat!(
                r#"{"dut":"front-lock","channel":"serial:0","phase":"released","#,
                r#""holder":"download"}"#
            ),
        ),
        (
            "a resumed with a holder",
            concat!(
                r#"{"dut":"front-lock","channel":"serial:0","phase":"resumed","#,
                r#""holder":"download"}"#
            ),
        ),
        (
            "a missing phase",
            r#"{"dut":"front-lock","channel":"serial:0"}"#,
        ),
        (
            "a missing channel",
            r#"{"dut":"front-lock","phase":"released"}"#,
        ),
        (
            "a malformed channel",
            r#"{"dut":"front-lock","channel":"serial:00","phase":"released"}"#,
        ),
        (
            "an unknown member",
            concat!(
                r#"{"dut":"front-lock","channel":"serial:0","phase":"released","#,
                r#""lease":"lease-1"}"#
            ),
        ),
        (
            "a null holder on lent",
            concat!(
                r#"{"dut":"front-lock","channel":"serial:0","phase":"lent","#,
                r#""holder":null}"#
            ),
        ),
    ] {
        assert!(
            serde_json::from_str::<ChannelLeaseParams>(wire).is_err(),
            "case {case}: refused while decoding"
        );
    }
}

/// A refusal names its attachment with exactly `dut` and canonical `channel`,
/// so an unexplained member is refused rather than silently dropped.
#[test]
fn channel_input_refused_notification_shape_is_exact() {
    let params = ChannelInputRefusedParams {
        dut: "front-lock".to_owned(),
        channel: CanonicalChannel::new("serial", 0),
    };
    let wire = r#"{"dut":"front-lock","channel":"serial:0"}"#;
    assert_eq!(
        serde_json::to_string(&params).expect("params serialize"),
        wire,
        "a refusal carries only the attachment it names"
    );
    assert_eq!(
        serde_json::from_str::<ChannelInputRefusedParams>(wire).expect("params parse"),
        params,
        "the payload round-trips"
    );
    assert_eq!(
        serde_json::to_string(&ChannelInputRefusedParams {
            dut: "front-lock".to_owned(),
            channel: CanonicalChannel::new("swd", 0),
        })
        .expect("params serialize"),
        r#"{"dut":"front-lock","channel":"swd:0"}"#,
        "the canonical channel travels with the refusal"
    );
}

/// A refusal that is missing or malformed cannot be read as one, so a client
/// never starts a pause over a line it does not understand.
#[test]
fn channel_input_refused_notification_refuses_malformed_payloads() {
    let well_formed = r#"{"dut":"front-lock","channel":"serial:0"}"#;
    assert!(
        serde_json::from_str::<ChannelInputRefusedParams>(well_formed).is_ok(),
        "case a well-formed payload: the refusals below are not blanket"
    );
    for (case, wire) in [
        ("a missing channel", r#"{"dut":"front-lock"}"#),
        ("a missing dut", r#"{"channel":"serial:0"}"#),
        (
            "a malformed channel",
            r#"{"dut":"front-lock","channel":"serial:00"}"#,
        ),
        (
            "a dut that is not text",
            r#"{"dut":7,"channel":"serial:0"}"#,
        ),
        (
            "an unknown member",
            r#"{"dut":"front-lock","channel":"serial:0","kind":"channel-lent"}"#,
        ),
        ("a null dut", r#"{"dut":null,"channel":"serial:0"}"#),
    ] {
        assert!(
            serde_json::from_str::<ChannelInputRefusedParams>(wire).is_err(),
            "case {case}: refused while decoding"
        );
    }
}

/// The state, transport and canonical-channel wire spellings are part of the
/// contract: each value's own spelling is the text `serde` writes and reads.
#[test]
fn channel_enum_wire_spellings_are_literal() {
    for (case, state, wire) in [
        ("capturing", ChannelState::Capturing, "capturing"),
        ("offline", ChannelState::Offline, "offline"),
        ("lent", ChannelState::Lent, "lent"),
    ] {
        assert_eq!(state.as_str(), wire, "case {case}: the state's wire string");
        let encoded = serde_json::to_string(&state).expect("a state serializes");
        assert_eq!(
            encoded,
            format!("\"{wire}\""),
            "case {case}: serde writes the wire string"
        );
        let decoded: ChannelState = serde_json::from_str(&encoded).expect("a state parses");
        assert_eq!(decoded, state, "case {case}: the state round-trips");
    }
    assert_eq!(
        serde_json::to_string(&ChannelState::Lent).expect("a state serializes"),
        r#""lent""#,
        "case lent: a committed lease is the only source of the lent state"
    );
    assert_eq!(
        ChannelTransport::Uart.as_str(),
        "uart",
        "case uart transport: the transport's wire string"
    );

    let accepted = [
        ("serial:0", "serial", 0),
        ("serial:1", "serial", 1),
        ("serial:2", "serial", 2),
        ("serial:3", "serial", 3),
        ("serial:4", "serial", 4),
        ("serial:9", "serial", 9),
        ("serial:10", "serial", 10),
        ("serial:65535", "serial", 65_535),
        ("swd:0", "swd", 0),
        ("swd:1", "swd", 1),
        ("swd:65535", "swd", 65_535),
        ("i2c:0", "i2c", 0),
        ("swo:2", "swo", 2),
        ("rtt_terminal:1", "rtt_terminal", 1),
        ("a0_:3", "a0_", 3),
    ];
    for (spelling, word, number) in accepted {
        let expected = CanonicalChannel::new(word, number);
        assert_eq!(
            CanonicalChannel::parse(spelling),
            Some(expected),
            "case {spelling}: accepted locator parses"
        );
        assert_eq!(expected.word(), word, "case {spelling}: carries the word");
        assert_eq!(
            expected.number(),
            number,
            "case {spelling}: carries the number"
        );
        assert_eq!(
            expected.to_string(),
            spelling,
            "case {spelling}: Display is the wire spelling"
        );
        let encoded = serde_json::to_string(&expected).expect("a channel serializes");
        assert_eq!(
            encoded,
            format!("\"{spelling}\""),
            "case {spelling}: serde writes the wire spelling"
        );
        let decoded: CanonicalChannel = serde_json::from_str(&encoded).expect("a channel parses");
        assert_eq!(
            decoded, expected,
            "case {spelling}: the channel round-trips"
        );
    }

    let unsorted = [
        CanonicalChannel::new("swd", 0),
        CanonicalChannel::new("serial", 10),
        CanonicalChannel::new("serial", 2),
        CanonicalChannel::new("i2c", 0),
    ];
    let mut ordered = unsorted;
    ordered.sort();
    assert_eq!(
        ordered,
        [
            CanonicalChannel::new("i2c", 0),
            CanonicalChannel::new("serial", 2),
            CanonicalChannel::new("serial", 10),
            CanonicalChannel::new("swd", 0),
        ],
        "case locator order: i2c:0 < serial:2 < serial:10 < swd:0"
    );
    assert!(
        CanonicalChannel::new("serial", 9) < CanonicalChannel::new("serial", 10),
        "case locator order: numeric within a word"
    );

    for channel in [
        CanonicalChannel::new("serial", 0),
        CanonicalChannel::new("serial", 1),
        CanonicalChannel::new("serial", 2),
        CanonicalChannel::new("serial", 3),
        CanonicalChannel::new("swd", 0),
        CanonicalChannel::new("rtt_terminal", 15),
    ] {
        assert_eq!(
            CanonicalChannel::parse(&channel.to_string()),
            Some(channel),
            "case {channel}: canonical spelling parses back"
        );
    }
}

/// Malformed spellings are refused by both `parse` and `serde`, alias
/// validation still reserves every `serial:<digits>` and `swd:<digits>`
/// form while leaving ordinary names alone, and every payload carrying a
/// locator round-trips on the unchanged wire shape.
#[test]
fn channel_names_outside_the_canonical_locators_are_refused() {
    for malformed in [
        "",
        "serial",
        "serial:",
        "serial:00",
        "serial:03",
        "serial:65536",
        "serial:99999999999999999999",
        "serial:+0",
        "serial: 0",
        "serial:0 ",
        "Serial:0",
        "serial:０",
        "swd",
        "swd:",
        "swd:01",
        "swd:00",
        "swd:65536",
        "swd:0 ",
        "Swd0",
        ":0",
        "a:65536",
        "uart:0:1",
        "burn",
        "my-serial:0",
        "my-swd:0",
    ] {
        assert_eq!(
            CanonicalChannel::parse(malformed),
            None,
            "case {malformed:?}: not a canonical channel"
        );
        let decoded: Result<CanonicalChannel, _> =
            serde_json::from_str(&format!("\"{malformed}\""));
        assert!(decoded.is_err(), "case {malformed:?}: must not deserialize");
    }
    for reserved in [
        "serial:0",
        "serial:3",
        "serial:4",
        "serial:07",
        "serial:10",
        "swd:0",
        "swd:1",
        "swd:9",
        "swd:007",
        "i2c:0",
        "swo:2",
        "rtt_terminal:1",
        "a:65536",
    ] {
        assert!(
            is_reserved_channel_name(reserved),
            "case {reserved:?}: a locator-shaped name is reserved"
        );
        assert!(
            !is_usable_channel_alias(reserved),
            "case {reserved:?}: a reserved name is not a usable alias"
        );
    }
    for ordinary in [
        "serial:",
        "serial:x",
        "swd:",
        "swd:x",
        "i2c:x",
        "my-serial:0",
        "all",
        "burn",
    ] {
        assert!(
            !is_reserved_channel_name(ordinary),
            "case {ordinary:?}: an ordinary alias stays available"
        );
        assert!(
            is_usable_channel_alias(ordinary),
            "case {ordinary:?}: an ordinary non-empty alias without whitespace is usable"
        );
    }
    for unusable in ["", " ", "\t", "a b", "burn\n"] {
        assert!(
            !is_usable_channel_alias(unusable),
            "case {unusable:?}: an empty or ASCII-whitespace alias is not usable"
        );
    }
}

/// Every payload in this module that carries a locator round-trips on the
/// unchanged wire form.
#[test]
fn locator_payloads_round_trip_unchanged() {
    let entry = ChannelEntry {
        dut: "front-lock".to_owned(),
        channel: CanonicalChannel::new("serial", 10),
        alias: Some("burn".to_owned()),
        port: Some("/dev/ttyACM10".to_owned()),
        transport: ChannelTransport::Uart,
        state: ChannelState::Capturing,
        tx_bytes_per_sec: Some(150),
        rx_bytes_per_sec: Some(300),
    };
    let entry_json = serde_json::to_string(&entry).expect("entry serializes");
    assert_eq!(
        entry_json,
        concat!(
            r#"{"dut":"front-lock","channel":"serial:10","alias":"burn","#,
            r#""port":"/dev/ttyACM10","transport":"uart","state":"capturing","#,
            r#""tx_bytes_per_sec":150,"rx_bytes_per_sec":300}"#
        )
    );
    assert_eq!(
        serde_json::from_str::<ChannelEntry>(&entry_json).expect("entry parses"),
        entry
    );

    let list = ChannelList {
        channels: vec![entry],
    };
    let list_json = serde_json::to_string(&list).expect("list serializes");
    assert_eq!(
        serde_json::from_str::<ChannelList>(&list_json).expect("list parses"),
        list
    );

    let read = ChannelReadResult {
        dut: "front-lock".to_owned(),
        channel: CanonicalChannel::new("swd", 0),
        data: ChannelData::from_bytes(b"hi"),
    };
    let read_json = serde_json::to_string(&read).expect("read result serializes");
    assert_eq!(
        read_json,
        r#"{"dut":"front-lock","channel":"swd:0","data":"aGk="}"#
    );
    assert_eq!(
        serde_json::from_str::<ChannelReadResult>(&read_json).expect("read result parses"),
        read
    );

    let ack = ChannelAttachAck {
        dut: "front-lock".to_owned(),
        channel: CanonicalChannel::new("serial", 0),
    };
    let ack_json = serde_json::to_string(&ack).expect("attach ack serializes");
    assert_eq!(
        serde_json::from_str::<ChannelAttachAck>(&ack_json).expect("attach ack parses"),
        ack
    );

    let sent = ChannelSendResult {
        dut: "front-lock".to_owned(),
        channel: CanonicalChannel::new("serial", 3),
        sent: 2,
    };
    let sent_json = serde_json::to_string(&sent).expect("send result serializes");
    assert_eq!(
        serde_json::from_str::<ChannelSendResult>(&sent_json).expect("send result parses"),
        sent
    );

    let lent = vec![ChannelLeasePort {
        channel: CanonicalChannel::new("serial", 4),
        port: "/dev/ttyACM4".to_owned(),
    }];
    let lent_json = serde_json::to_string(&lent).expect("lent ports serialize");
    assert_eq!(
        lent_json,
        r#"[{"channel":"serial:4","port":"/dev/ttyACM4"}]"#
    );
    assert_eq!(
        serde_json::from_str::<Vec<ChannelLeasePort>>(&lent_json).expect("lent ports parse"),
        lent
    );

    let released = ChannelReleaseResult {
        lease: "lease-1".to_owned(),
        channels: vec![
            CanonicalChannel::new("swd", 0),
            CanonicalChannel::new("serial", 0),
        ],
    };
    let released_json = serde_json::to_string(&released).expect("release result serializes");
    assert_eq!(
        released_json,
        r#"{"lease":"lease-1","channels":["swd:0","serial:0"]}"#
    );
    assert_eq!(
        serde_json::from_str::<ChannelReleaseResult>(&released_json)
            .expect("release result parses"),
        released
    );

    let data = ChannelDataParams {
        dut: "front-lock".to_owned(),
        channel: CanonicalChannel::new("serial", 1),
        data: ChannelData::from_bytes(b"boot"),
    };
    let data_json = serde_json::to_string(&data).expect("data params serialize");
    assert_eq!(
        serde_json::from_str::<ChannelDataParams>(&data_json).expect("data params parse"),
        data
    );

    let lease = ChannelLeaseParams {
        dut: "front-lock".to_owned(),
        channel: CanonicalChannel::new("swd", 1),
        phase: ChannelLeasePhase::Lent {
            holder: "tool".to_owned(),
        },
    };
    let lease_json = serde_json::to_string(&lease).expect("lease params serialize");
    assert_eq!(
        serde_json::from_str::<ChannelLeaseParams>(&lease_json).expect("lease params parse"),
        lease
    );

    let refused = ChannelInputRefusedParams {
        dut: "front-lock".to_owned(),
        channel: CanonicalChannel::new("serial", 4),
    };
    let refused_json = serde_json::to_string(&refused).expect("refused params serialize");
    assert_eq!(
        serde_json::from_str::<ChannelInputRefusedParams>(&refused_json)
            .expect("refused params parse"),
        refused
    );
}

/// Lend and release are internal requests, so their payloads are pinned
/// literally: a caller decodes exactly the fields the result promises.
#[test]
fn channel_lease_shapes_are_exact() {
    let lend = ChannelLendParams {
        dut: None,
        channels: Some(vec!["serial:1".to_owned(), "burn".to_owned()]),
        holder: "vendor-tool".to_owned(),
        cwd: LEND_CWD.to_owned(),
        target: None,
    };
    let escaped = LEND_CWD.replace('\\', "\\\\");
    assert_eq!(
        serde_json::to_string(&lend).expect("lend params serialize"),
        format!(r#"{{"channels":["serial:1","burn"],"holder":"vendor-tool","cwd":"{escaped}"}}"#)
    );
    let named = ChannelLendParams {
        dut: Some("front-lock".to_owned()),
        target: Some("main".to_owned()),
        ..lend
    };
    assert_eq!(
        serde_json::to_string(&named).expect("lend params serialize"),
        format!(
            r#"{{"dut":"front-lock","channels":["serial:1","burn"],"holder":"vendor-tool","cwd":"{escaped}","target":"main"}}"#
        )
    );
    let wire = format!(r#"{{"channels":["serial:2"],"holder":"tool","cwd":"{escaped}"}}"#);
    let decoded: ChannelLendParams = serde_json::from_str(&wire).expect("lend params parse");
    assert_eq!(decoded.dut, None);
    assert_eq!(decoded.target, None);
    assert_eq!(decoded.cwd, LEND_CWD);
    assert_eq!(
        decoded.channels,
        Some(vec!["serial:2".to_owned()]),
        "an explicit group is carried as the request named it"
    );

    assert!(serde_json::from_str::<ChannelLendParams>(r#"{"holder":"tool"}"#).is_err());
    assert!(serde_json::from_str::<ChannelLendParams>(r#"{"channels":["serial:2"]}"#).is_err());
    assert!(serde_json::from_str::<ChannelReleaseParams>("{}").is_err());
    assert!(
        serde_json::from_str::<ChannelLendParams>(r#"{"channels":["serial:2"],"holder":"tool"}"#)
            .is_err(),
        "case an absent cwd: refused as a decode error"
    );
    assert!(
        serde_json::from_str::<ChannelLendParams>(
            r#"{"channels":["serial:2"],"holder":"tool","cwd":"work/product"}"#
        )
        .is_err(),
        "case a relative cwd: refused as a decode error"
    );
    assert!(
        serde_json::from_str::<ChannelLendParams>(
            r#"{"channels":["serial:2"],"holder":"tool","cwd":"/work","extra":1}"#
        )
        .is_err(),
        "case an unknown member: refused, never ignored"
    );

    let result = ChannelLendResult {
        lease: "lease-1".to_owned(),
        hw_id: "05B8FFD649769855".to_owned(),
        dut: "front-lock".to_owned(),
        channels: vec![
            ChannelLeasePort {
                channel: CanonicalChannel::new("serial", 1),
                port: "/dev/ttyACM1".to_owned(),
            },
            ChannelLeasePort {
                channel: CanonicalChannel::new("serial", 3),
                port: "/dev/ttyACM3".to_owned(),
            },
        ],
        document: document(),
    };
    let mut expected = serde_json::to_value(&result).expect("a lend result serializes");
    assert_eq!(
        serde_json::to_value(&result.document).expect("a document serializes"),
        expected["document"],
        "the result carries the document verbatim"
    );
    expected
        .as_object_mut()
        .expect("an object")
        .remove("document");
    let expected = serde_json::to_string(&expected).expect("the same result without a document");
    assert_eq!(
        expected,
        concat!(
            r#"{"lease":"lease-1","hw_id":"05B8FFD649769855","dut":"front-lock","#,
            r#""channels":[{"channel":"serial:1","port":"/dev/ttyACM1"},"#,
            r#"{"channel":"serial:3","port":"/dev/ttyACM3"}]}"#
        )
    );
    let value: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(&result).unwrap()).expect("valid JSON");
    let mut keys = value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["channels", "document", "dut", "hw_id", "lease"],
        "a lend result has exactly lease, hw_id, dut, channels and document"
    );
    assert_eq!(
        value["channels"][0]
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["channel", "port"],
        "one lent channel carries exactly channel and port"
    );

    assert_eq!(
        serde_json::to_string(&ChannelReleaseParams {
            lease: "lease-1".to_owned(),
        })
        .expect("release params serialize"),
        r#"{"lease":"lease-1"}"#
    );
    assert_eq!(
        serde_json::to_string(&ChannelReleaseResult {
            lease: "lease-1".to_owned(),
            channels: vec![
                CanonicalChannel::new("serial", 1),
                CanonicalChannel::new("serial", 3),
            ],
        })
        .expect("a release result serializes"),
        r#"{"lease":"lease-1","channels":["serial:1","serial:3"]}"#
    );
}

fn document() -> LendDocument {
    LendDocument {
        source: CallSource::Local,
        target: "main".to_owned(),
        download: Download {
            targets: vec![Target {
                name: "main".to_owned(),
                channel: Some("burn".to_owned()),
                command: vec![
                    "{tool_dir}/flash".to_owned(),
                    "--image".to_owned(),
                    "{image}".to_owned(),
                    "--port".to_owned(),
                    "{port}".to_owned(),
                    "--baud".to_owned(),
                    "{baud_rate}".to_owned(),
                ],
                image: Some(std::path::PathBuf::from("build/fw.bin")),
                pre_download: Some("before_flash".to_owned()),
                post_download: None,
                success: None,
            }],
        },
        image_base: Some("/work/product".to_owned()),
        channels: vec![ChannelEntryFile {
            channel: "serial:1".to_owned(),
            alias: Some("burn".to_owned()),
            baud_rate: Some(921_600),
            data_bits: None,
            parity: Some(Parity::Even),
            stop_bits: None,
            flow_control: Some(FlowControl::Hardware),
            line_ending: Some("\r\n".to_owned()),
            buffer_bytes: None,
        }],
    }
}

/// The IPC `channels` member is the whole mode decision, so absence and an
/// explicit empty group are pinned apart: omission is automatic download mode,
/// and only omission reaches the daemon as `None`.
#[test]
fn channel_lend_channels_mode_is_optional() {
    let cwd = LEND_CWD.replace('\\', "\\\\");
    let omitted = format!(r#"{{"holder":"tool","cwd":"{cwd}"}}"#);
    let decoded: ChannelLendParams =
        serde_json::from_str(&omitted).expect("absent channels is automatic mode");
    assert_eq!(
        decoded.channels, None,
        "omission is automatic download mode"
    );
    assert_eq!(
        serde_json::to_string(&decoded).expect("lend params serialize"),
        omitted,
        "automatic mode sends no `channels` member at all"
    );
    for text in [
        format!(r#"{{"channels":[],"holder":"tool","cwd":"{cwd}"}}"#),
        format!(r#"{{"channels":null,"holder":"tool","cwd":"{cwd}"}}"#),
    ] {
        assert!(
            serde_json::from_str::<ChannelLendParams>(&text).is_err(),
            "case {text}: an explicit empty group is an invalid request"
        );
    }
    let target = format!(r#"{{"holder":"tool","cwd":"{cwd}","target":"main"}}"#);
    let decoded: ChannelLendParams =
        serde_json::from_str(&target).expect("a target alone stays automatic");
    assert_eq!(decoded.channels, None);
    assert_eq!(decoded.target.as_deref(), Some("main"));
}

/// The document a lease carries is pinned literally: both ends read one shape,
/// and an absent optional member is omitted rather than sent as `null`.
#[test]
fn channel_lend_document_shape_is_exact() {
    assert_eq!(
        serde_json::to_string(&document()).expect("a document serializes"),
        concat!(
            r#"{"source":"local","target":"main","download":{"targets":["#,
            r#"{"name":"main","channel":"burn","#,
            r#""command":["{tool_dir}/flash","--image","{image}","--port","{port}","#,
            r#""--baud","{baud_rate}"],"image":"build/fw.bin","#,
            r#""pre_download":"before_flash"}]},"#,
            r#""image_base":"/work/product","#,
            r#""channels":[{"channel":"serial:1","alias":"burn","baud_rate":921600,"#,
            r#""parity":"even","flow_control":"hardware","line_ending":"\r\n"}]}"#
        )
    );
    let board = LendDocument {
        source: CallSource::Board,
        image_base: None,
        channels: Vec::new(),
        download: Download {
            targets: vec![Target {
                name: "probe".to_owned(),
                channel: None,
                command: vec!["probe".to_owned()],
                image: None,
                pre_download: None,
                post_download: None,
                success: None,
            }],
        },
        ..document()
    };
    assert_eq!(
        serde_json::to_string(&board).expect("a board document serializes"),
        concat!(
            r#"{"source":"board","target":"main","download":{"targets":["#,
            r#"{"name":"probe","command":["probe"]}]},"#,
            r#""image_base":null,"channels":[]}"#
        )
    );
    // A target that declares success evidence carries it inside the lease answer,
    // and the members it does not declare stay omitted.
    let evidenced = LendDocument {
        download: Download {
            targets: vec![Target {
                name: "burn".to_owned(),
                channel: None,
                command: vec!["upgcmd".to_owned()],
                image: None,
                pre_download: None,
                post_download: None,
                success: Some(SuccessEvidence {
                    stdout: Some("successfully!".to_owned()),
                    stderr: None,
                }),
            }],
        },
        ..document()
    };
    assert_eq!(
        serde_json::to_string(&evidenced).expect("an evidenced document serializes"),
        concat!(
            r#"{"source":"local","target":"main","download":{"targets":["#,
            r#"{"name":"burn","command":["upgcmd"],"#,
            r#""success":{"stdout":"successfully!"}}]},"#,
            r#""image_base":"/work/product","#,
            r#""channels":[{"channel":"serial:1","alias":"burn","baud_rate":921600,"#,
            r#""parity":"even","flow_control":"hardware","line_ending":"\r\n"}]}"#
        )
    );
}

/// Both lease results are ordered by canonical locator, so the wire order does
/// not depend on the order the caller named its channels in.
#[test]
fn channel_lease_results_sort_by_canonical_locator() {
    let mut rows = [
        ChannelLeasePort {
            channel: CanonicalChannel::new("serial", 3),
            port: "/dev/ttyACM3".to_owned(),
        },
        ChannelLeasePort {
            channel: CanonicalChannel::new("serial", 0),
            port: "/dev/ttyACM0".to_owned(),
        },
        ChannelLeasePort {
            channel: CanonicalChannel::new("serial", 2),
            port: "/dev/ttyACM2".to_owned(),
        },
    ];
    rows.sort_by_key(|row| row.channel);
    assert_eq!(
        rows.iter().map(|row| row.channel).collect::<Vec<_>>(),
        [
            CanonicalChannel::new("serial", 0),
            CanonicalChannel::new("serial", 2),
            CanonicalChannel::new("serial", 3),
        ]
    );
    let mut released = [
        CanonicalChannel::new("serial", 3),
        CanonicalChannel::new("serial", 1),
    ];
    released.sort();
    assert_eq!(
        released,
        [
            CanonicalChannel::new("serial", 1),
            CanonicalChannel::new("serial", 3),
        ]
    );
}

/// `k` and `M` are binary suffixes and every accepted spelling lands on
/// bytes; every malformed tail is rejected before the daemon is asked to
/// read; and the wire carries the tail as text, refusing a malformed
/// spelling during request decoding.
#[test]
fn tail_spellings_are_parsed_refused_and_carried_as_text() {
    for (text, expected) in [
        ("all", ChannelTail::All),
        ("0", ChannelTail::Bytes(0)),
        ("4096", ChannelTail::Bytes(4096)),
        ("4k", ChannelTail::Bytes(4096)),
        ("1k", ChannelTail::Bytes(1024)),
        ("2M", ChannelTail::Bytes(2 * 1024 * 1024)),
        ("1M", ChannelTail::Bytes(1024 * 1024)),
    ] {
        assert_eq!(
            ChannelTail::parse(text),
            Ok(expected),
            "case {text}: an accepted tail spelling"
        );
    }

    for malformed in [
        "",
        " ",
        "all ",
        "ALL",
        "k",
        "M",
        "-1",
        "-1k",
        "+4",
        "1.5",
        "1.5k",
        "4K",
        "4m",
        "4x",
        "4k5",
        "0x10",
        "18446744073709551616",
        "18014398509481984k",
    ] {
        let error = ChannelTail::parse(malformed).expect_err("a malformed tail fails");
        assert!(
            !error.to_string().is_empty(),
            "case {malformed:?}: the display text is not empty"
        );
        assert!(
            !error.reason().is_empty(),
            "case {malformed:?}: the reason is not empty"
        );
    }

    let request = ChannelReadParams {
        dut: None,
        channel: "burn".to_owned(),
        tail: ChannelTail::Bytes(4096),
    };
    assert_eq!(
        serde_json::to_string(&request).expect("params serialize"),
        r#"{"channel":"burn","tail":"4096"}"#,
        "case a read request: the tail travels as text"
    );
    assert_eq!(
        serde_json::to_string(&ChannelTail::All).expect("a tail serializes"),
        r#""all""#,
        "case all: the tail is the literal `all`"
    );
    let decoded: ChannelReadParams =
        serde_json::from_str(r#"{"dut":"front-lock","channel":"serial:1","tail":"4k"}"#)
            .expect("a spelled tail parses");
    assert_eq!(
        decoded.tail,
        ChannelTail::Bytes(4096),
        "case a read request: a suffix spelling parses"
    );
    assert_eq!(
        decoded.dut.as_deref(),
        Some("front-lock"),
        "case a read request: the optional selector parses"
    );

    let attach: ChannelAttachParams = serde_json::from_str(r#"{"channel":"serial:2","tail":"0"}"#)
        .expect("an attach request parses");
    assert_eq!(
        attach.tail,
        ChannelTail::Bytes(0),
        "case an attach request: a bare count parses"
    );
    assert!(
        serde_json::from_str::<ChannelAttachParams>(r#"{"channel":"serial:2","tail":"4K"}"#)
            .is_err(),
        "case an attach request: an uppercase suffix is refused while decoding"
    );
}
