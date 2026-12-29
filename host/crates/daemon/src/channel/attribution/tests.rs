use hand_contracts::{CanonicalChannel, ErrorKind};
use hand_control_link::message::{
    ChannelDeclaration, DescribeResult, Endpoint, EndpointDevice, Transport,
};

use super::{attribute, overlay, AttributionError, UsbPort};
use crate::control::{Board, PACKAGE_PATH};
use crate::discovery::{CONTROL_INTERFACE, HAND_PID, HAND_VID};
use crate::plugin::CarrierEntry;
use crate::test_support::{HW_ID, OTHER_HW_ID};

fn ch(raw: &str) -> CanonicalChannel {
    CanonicalChannel::parse(raw).expect("a valid canonical channel")
}

const BRIDGE_VID: u16 = 0x9876;
const BRIDGE_PID: u16 = 0x5432;

fn hand_board() -> Board {
    Board {
        hw_id: HW_ID.to_owned(),
        model: None,
        control_port: "/dev/ttyACM1".to_owned(),
    }
}

fn hand_port(path: &str, hw_id: &str, interface: u8) -> UsbPort {
    UsbPort {
        path: path.to_owned(),
        hw_id: hw_id.to_owned(),
        vid: HAND_VID,
        pid: HAND_PID,
        serial: hw_id.to_owned(),
        interface: Some(interface),
    }
}

fn ext_port(path: &str, vid: u16, pid: u16, serial: &str, interface: Option<u8>) -> UsbPort {
    UsbPort {
        path: path.to_owned(),
        hw_id: serial.to_owned(),
        vid,
        pid,
        serial: serial.to_owned(),
        interface,
    }
}

fn usb_decl(channel: &str, interface: u8, serial: Option<&str>) -> ChannelDeclaration {
    ChannelDeclaration {
        channel: channel.to_owned(),
        transport: Transport::Uart,
        endpoint: Endpoint::Usb {
            device: EndpointDevice::Attached,
            interface,
            vid: Some(BRIDGE_VID),
            pid: Some(BRIDGE_PID),
            serial: serial.map(str::to_owned),
        },
    }
}

fn self_decl(channel: &str, interface: u8) -> ChannelDeclaration {
    ChannelDeclaration {
        channel: channel.to_owned(),
        transport: Transport::Uart,
        endpoint: Endpoint::Usb {
            device: EndpointDevice::Board,
            interface,
            vid: None,
            pid: None,
            serial: None,
        },
    }
}

fn control_decl(channel: &str, stream: u16) -> ChannelDeclaration {
    ChannelDeclaration {
        channel: channel.to_owned(),
        transport: Transport::Uart,
        endpoint: Endpoint::Control { stream },
    }
}

fn expect_ambiguous(desc: &DescribeResult, ports: &[UsbPort], needle: &str) {
    let error = attribute(&hand_board(), desc, ports)
        .expect_err("an invalid or ambiguous description must fail")
        .into_discovery_error();
    assert_eq!(
        error.kind,
        ErrorKind::ChannelAttributionAmbiguous,
        "{error:?}"
    );
    assert!(
        error.message.contains(needle),
        "expected error message {:?} to contain {:?}",
        error.message,
        needle
    );
}

fn expect_conflict(desc: &DescribeResult, ports: &[UsbPort], needle: &str) {
    let failure = attribute(&hand_board(), desc, ports)
        .expect_err("a conflicting description must fail as Conflict");
    let AttributionError::Conflict(error) = failure else {
        panic!("expected Conflict, got {failure:?}");
    };
    assert_eq!(
        error.kind,
        ErrorKind::ChannelAttributionAmbiguous,
        "{error:?}"
    );
    assert!(
        error.message.contains(needle),
        "expected error message {:?} to contain {:?}",
        error.message,
        needle
    );
}

fn expect_missing(desc: &DescribeResult, ports: &[UsbPort], needles: &[&str]) {
    let failure = attribute(&hand_board(), desc, ports)
        .expect_err("a missing declared channel must fail as Missing");
    let error = match failure {
        AttributionError::Missing(missing) => missing.error,
        AttributionError::Conflict(error) => {
            panic!("expected Missing, got Conflict({error:?})")
        }
    };
    assert_eq!(
        error.kind,
        ErrorKind::ChannelAttributionAmbiguous,
        "{error:?}"
    );
    for needle in needles {
        assert!(
            error.message.contains(needle),
            "expected error message {:?} to contain {:?}",
            error.message,
            needle
        );
    }
}

#[test]
fn attribute_matches_self_by_board_identity_and_interface() {
    let ports = vec![
        hand_port("/dev/ttyACM1", HW_ID, CONTROL_INTERFACE),
        hand_port("/dev/ttyUSB9", OTHER_HW_ID, 6),
        UsbPort {
            path: "/dev/ttyUSB8".to_owned(),
            hw_id: HW_ID.to_owned(),
            vid: 0x1111,
            pid: 0x2222,
            serial: HW_ID.to_owned(),
            interface: Some(6),
        },
        hand_port("/dev/ttyACM2", HW_ID, 6),
    ];
    let desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![self_decl("swd:0", 6)],
    };
    let attributed = attribute(&hand_board(), &desc, &ports).expect("self matches unique port");
    assert_eq!(
        attributed.binding.port_for(ch("swd:0")),
        Some(Some("/dev/ttyACM2"))
    );
    assert_eq!(attributed.channels.channels.len(), 1);
    assert!(attributed.channels.settings(ch("swd:0")).is_some());
}

#[test]
fn attribute_matches_usb_by_identity_interface_and_case_folded_serial() {
    let ports = vec![
        ext_port("/dev/ttyACM10", BRIDGE_VID, BRIDGE_PID, "alpha-01", Some(0)),
        ext_port("/dev/ttyACM11", BRIDGE_VID, BRIDGE_PID, "beta-02", Some(0)),
        ext_port("/dev/ttyACM12", BRIDGE_VID, BRIDGE_PID, "gamma-03", Some(2)),
    ];
    let desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![
            usb_decl("serial:0", 0, Some("ALPHA-01")),
            usb_decl("serial:1", 0, Some("BETA-02")),
            usb_decl("serial:2", 2, Some("GAMMA-03")),
        ],
    };
    let attributed = attribute(&hand_board(), &desc, &ports)
        .expect("usb matches by vid, pid, interface and case-folded serial");
    assert_eq!(
        attributed.binding.port_for(ch("serial:0")),
        Some(Some("/dev/ttyACM10"))
    );
    assert_eq!(
        attributed.binding.port_for(ch("serial:1")),
        Some(Some("/dev/ttyACM11"))
    );
    assert_eq!(
        attributed.binding.port_for(ch("serial:2")),
        Some(Some("/dev/ttyACM12"))
    );
}

#[test]
fn attribute_refuses_usb_missing_either_interface_or_serial_when_both_declared() {
    let ports = vec![
        ext_port("/dev/ttyACM10", BRIDGE_VID, BRIDGE_PID, "alpha-01", Some(0)),
        ext_port("/dev/ttyACM11", BRIDGE_VID, BRIDGE_PID, "beta-02", Some(2)),
    ];
    let wrong_serial = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![usb_decl("serial:0", 0, Some("beta-02"))],
    };
    expect_missing(&wrong_serial, &ports, &["serial:0"]);

    let wrong_interface = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![usb_decl("serial:0", 2, Some("alpha-01"))],
    };
    expect_missing(&wrong_interface, &ports, &["serial:0"]);
}

#[test]
fn attribute_collapses_identical_port_reports() {
    let ports = vec![
        hand_port("/dev/ttyACM1", HW_ID, CONTROL_INTERFACE),
        ext_port(
            "/dev/ttyACM3",
            BRIDGE_VID,
            BRIDGE_PID,
            "0123456789",
            Some(0),
        ),
        ext_port(
            "/dev/ttyACM3",
            BRIDGE_VID,
            BRIDGE_PID,
            "0123456789",
            Some(0),
        ),
        hand_port("/dev/ttyACM2", HW_ID, 6),
        hand_port("/dev/ttyACM2", HW_ID, 6),
    ];
    let desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![usb_decl("serial:0", 0, None), self_decl("swd:0", 6)],
    };
    let attributed = attribute(&hand_board(), &desc, &ports)
        .expect("identical port reports collapse without ambiguity");
    assert_eq!(
        attributed.binding.port_for(ch("serial:0")),
        Some(Some("/dev/ttyACM3"))
    );
    assert_eq!(
        attributed.binding.port_for(ch("swd:0")),
        Some(Some("/dev/ttyACM2"))
    );
}

#[test]
fn attribute_maps_reordered_port_reports_with_changed_names_to_same_locators() {
    let initial = vec![
        hand_port("/dev/ttyACM1", HW_ID, CONTROL_INTERFACE),
        ext_port("/dev/ttyUSB0", BRIDGE_VID, BRIDGE_PID, "b1", Some(0)),
        ext_port("/dev/ttyUSB1", BRIDGE_VID, BRIDGE_PID, "b1", Some(2)),
        ext_port("/dev/ttyUSB2", BRIDGE_VID, BRIDGE_PID, "b1", Some(4)),
        ext_port("/dev/ttyUSB3", BRIDGE_VID, BRIDGE_PID, "b1", Some(6)),
        hand_port("/dev/ttyACM2", HW_ID, 6),
    ];
    let reordered = vec![
        hand_port("/dev/ttyACM9", HW_ID, 6),
        ext_port("/dev/ttyUSB20", BRIDGE_VID, BRIDGE_PID, "b1", Some(2)),
        ext_port("/dev/ttyUSB40", BRIDGE_VID, BRIDGE_PID, "b1", Some(6)),
        hand_port("/dev/ttyACM8", HW_ID, CONTROL_INTERFACE),
        ext_port("/dev/ttyUSB30", BRIDGE_VID, BRIDGE_PID, "b1", Some(4)),
        ext_port("/dev/ttyUSB10", BRIDGE_VID, BRIDGE_PID, "b1", Some(0)),
    ];
    let desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![
            usb_decl("serial:0", 0, None),
            usb_decl("serial:1", 2, None),
            usb_decl("serial:2", 4, None),
            usb_decl("serial:3", 6, None),
            self_decl("swd:0", 6),
        ],
    };
    let first = attribute(&hand_board(), &desc, &initial).expect("initial attribution");
    let second = attribute(&hand_board(), &desc, &reordered).expect("reordered attribution");
    assert_eq!(
        first.binding.port_for(ch("serial:0")),
        Some(Some("/dev/ttyUSB0"))
    );
    assert_eq!(
        first.binding.port_for(ch("serial:3")),
        Some(Some("/dev/ttyUSB3"))
    );
    assert_eq!(
        second.binding.port_for(ch("serial:0")),
        Some(Some("/dev/ttyUSB10"))
    );
    assert_eq!(
        second.binding.port_for(ch("serial:1")),
        Some(Some("/dev/ttyUSB20"))
    );
    assert_eq!(
        second.binding.port_for(ch("serial:2")),
        Some(Some("/dev/ttyUSB30"))
    );
    assert_eq!(
        second.binding.port_for(ch("serial:3")),
        Some(Some("/dev/ttyUSB40"))
    );
    assert_eq!(
        second.binding.port_for(ch("swd:0")),
        Some(Some("/dev/ttyACM9"))
    );
}

#[test]
fn attribute_refuses_two_distinct_ports_on_one_declaration() {
    let ports = vec![
        hand_port("/dev/ttyACM2", HW_ID, 6),
        hand_port("/dev/ttyACM7", HW_ID, 6),
    ];
    let desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![self_decl("swd:0", 6)],
    };
    expect_conflict(&desc, &ports, "swd:0");
}

#[test]
fn attribute_refuses_two_ports_matching_one_interface() {
    let ports = vec![
        ext_port(
            "/dev/ttyACM3",
            BRIDGE_VID,
            BRIDGE_PID,
            "0123456789",
            Some(0),
        ),
        ext_port(
            "/dev/ttyACM4",
            BRIDGE_VID,
            BRIDGE_PID,
            "0123456789",
            Some(0),
        ),
    ];
    let desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![usb_decl("serial:0", 0, None)],
    };
    expect_conflict(&desc, &ports, "serial:0");
}

#[test]
fn attribute_refuses_missing_interface_metadata_on_declared_device() {
    let usb_declared_interface = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![usb_decl("serial:0", 0, None)],
    };
    let usb_missing = vec![ext_port("/dev/ttyACM3", BRIDGE_VID, BRIDGE_PID, "s1", None)];
    expect_missing(
        &usb_declared_interface,
        &usb_missing,
        &["/dev/ttyACM3", "missing USB interface metadata"],
    );

    let usb_named_interface = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![usb_decl("serial:0", 0, None)],
    };
    let usb_present_and_missing = vec![
        ext_port("/dev/ttyACM3", BRIDGE_VID, BRIDGE_PID, "s1", Some(0)),
        ext_port("/dev/ttyACM4", BRIDGE_VID, BRIDGE_PID, "s1", None),
    ];
    expect_missing(
        &usb_named_interface,
        &usb_present_and_missing,
        &["/dev/ttyACM4", "missing USB interface metadata"],
    );

    let self_desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![self_decl("swd:0", 6)],
    };
    let self_missing = vec![UsbPort {
        path: "/dev/ttyACM2".to_owned(),
        hw_id: HW_ID.to_owned(),
        vid: HAND_VID,
        pid: HAND_PID,
        serial: HW_ID.to_owned(),
        interface: None,
    }];
    expect_missing(
        &self_desc,
        &self_missing,
        &["/dev/ttyACM2", "missing USB interface metadata"],
    );
}

#[test]
fn attribute_refuses_multiple_matching_devices_with_serial_remedy() {
    let ports = vec![
        ext_port("/dev/ttyACM3", BRIDGE_VID, BRIDGE_PID, "bridge-a", Some(0)),
        ext_port("/dev/ttyACM4", BRIDGE_VID, BRIDGE_PID, "bridge-b", Some(0)),
    ];
    let desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![usb_decl("serial:0", 0, None)],
    };
    expect_ambiguous(
        &desc,
        &ports,
        "specify the device's `serial` in the declaration to disambiguate",
    );
}

#[test]
fn attribute_leaves_self_channel_portless_when_interface_absent() {
    let ports = vec![
        hand_port("/dev/ttyACM1", HW_ID, CONTROL_INTERFACE),
        ext_port(
            "/dev/ttyACM3",
            BRIDGE_VID,
            BRIDGE_PID,
            "0123456789",
            Some(0),
        ),
    ];
    let desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![usb_decl("serial:0", 0, None), self_decl("swd:0", 6)],
    };
    let attributed = attribute(&hand_board(), &desc, &ports)
        .expect("absent self interface stays portless while other channels bind");
    assert_eq!(
        attributed.binding.port_for(ch("serial:0")),
        Some(Some("/dev/ttyACM3"))
    );
    assert_eq!(attributed.binding.port_for(ch("swd:0")), Some(None));
}

/// A control-endpoint declaration binds to its stream with no OS port, beside
/// USB-endpoint channels, and no port is opened or claimed for it.
#[test]
fn attribute_binds_a_control_channel_to_its_stream_without_a_port() {
    let ports = vec![hand_port("/dev/ttyACM1", HW_ID, CONTROL_INTERFACE)];
    let desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![control_decl("uart:0", 0), self_decl("swd:0", 6)],
    };
    let attributed = attribute(&hand_board(), &desc, &ports)
        .expect("a control-endpoint declaration binds beside usb ones");
    assert_eq!(
        attributed.binding.port_for(ch("uart:0")),
        Some(None),
        "the control channel names no OS port"
    );
    assert_eq!(
        attributed.binding.port_for(ch("swd:0")),
        Some(None),
        "the absent self interface stays portless too"
    );
    assert!(
        attributed
            .channels
            .settings(ch("uart:0"))
            .expect("the control channel carries settings")
            .declared
            .firmware_driven,
        "the control channel binds as firmware-driven"
    );
}

/// Two declarations naming one control stream fail as ambiguous, naming the
/// stream; a different stream per channel binds.
#[test]
fn attribute_refuses_two_channels_naming_one_control_stream() {
    let ports = vec![hand_port("/dev/ttyACM1", HW_ID, CONTROL_INTERFACE)];
    let desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![control_decl("serial:4", 1), control_decl("i2c:0", 1)],
    };
    expect_ambiguous(&desc, &ports, "control stream 1");

    let distinct = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![control_decl("serial:4", 1), control_decl("i2c:0", 2)],
    };
    attribute(&hand_board(), &distinct, &ports).expect("two channels on distinct streams bind");
}

/// A carrier entry for a control-endpoint channel is refused: a stream cannot
/// be a device the document names.
#[test]
fn overlay_refuses_a_carrier_for_a_control_endpoint_channel() {
    let baseline = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![control_decl("uart:0", 0)],
    };
    let carriers = [carrier("uart:0", BRIDGE_VID, BRIDGE_PID, 0, None)];
    expect_overlay_refusal(&baseline, &carriers, "its control link as stream 0");
}

#[test]
fn attribute_collects_multiple_missing_declarations_and_lets_conflict_win() {
    let other_vid = 0x1234;
    let other_pid = 0x5678;
    let ports = vec![
        hand_port("/dev/ttyACM1", HW_ID, CONTROL_INTERFACE),
        hand_port("/dev/ttyACM2", HW_ID, 6),
    ];
    let two_absent = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![
            ChannelDeclaration {
                channel: "serial:0".to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Attached,
                    interface: 0,
                    vid: Some(BRIDGE_VID),
                    pid: Some(BRIDGE_PID),
                    serial: None,
                },
            },
            ChannelDeclaration {
                channel: "serial:1".to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Attached,
                    interface: 0,
                    vid: Some(other_vid),
                    pid: Some(other_pid),
                    serial: None,
                },
            },
            self_decl("swd:0", 6),
        ],
    };
    expect_missing(&two_absent, &ports, &["serial:0", "serial:1"]);

    let mut conflict_ports = ports;
    conflict_ports.push(hand_port("/dev/ttyACM7", HW_ID, 6));
    expect_conflict(&two_absent, &conflict_ports, "swd:0");

    let dup_port_desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![
            ChannelDeclaration {
                channel: "serial:0".to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Attached,
                    interface: 0,
                    vid: Some(other_vid),
                    pid: Some(other_pid),
                    serial: None,
                },
            },
            usb_decl("serial:1", 0, None),
            self_decl("swd:0", 6),
        ],
    };
    let dup_ports = vec![
        ext_port("/dev/ttyACM2", BRIDGE_VID, BRIDGE_PID, "b1", Some(0)),
        hand_port("/dev/ttyACM2", HW_ID, 6),
    ];
    expect_conflict(&dup_port_desc, &dup_ports, "already claimed");
}

#[test]
fn attribute_ignores_every_undeclared_device() {
    let ports = vec![
        hand_port("/dev/ttyACM0", HW_ID, 2),
        hand_port("/dev/ttyACM1", HW_ID, CONTROL_INTERFACE),
        hand_port("/dev/ttyACM2", HW_ID, 6),
        ext_port("/dev/ttyACM3", BRIDGE_VID, BRIDGE_PID, "stray-1", Some(0)),
        ext_port("/dev/ttyACM4", BRIDGE_VID, BRIDGE_PID, "stray-1", Some(2)),
        ext_port("/dev/ttyACM5", 0xdead, 0xbeef, "unrelated", None),
    ];
    let desc = DescribeResult {
        refused: Vec::new(),
        board: "mcu_only".to_owned(),
        channels: vec![self_decl("swd:0", 6)],
    };
    let attributed =
        attribute(&hand_board(), &desc, &ports).expect("undeclared devices are ignored completely");
    let declared: Vec<String> = attributed
        .binding
        .channels()
        .map(|(channel, _)| channel.to_string())
        .collect();
    assert_eq!(declared, vec!["swd:0"]);
    assert_eq!(
        attributed.binding.port_for(ch("swd:0")),
        Some(Some("/dev/ttyACM2"))
    );
}

#[test]
fn attribute_refuses_malformed_locator() {
    let ports = vec![hand_port("/dev/ttyACM2", HW_ID, 6)];
    let desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![self_decl("serial:00", 6)],
    };
    expect_ambiguous(&desc, &ports, "serial:00");
}

#[test]
fn attribute_refuses_a_locator_that_is_not_a_canonical_channel() {
    let ports = vec![hand_port("/dev/ttyACM2", HW_ID, 6)];
    let desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![self_decl("serial:07", 6)],
    };
    expect_ambiguous(&desc, &ports, "serial:07");
}

#[test]
fn attribute_refuses_duplicated_locator() {
    let ports = vec![hand_port("/dev/ttyACM2", HW_ID, 6)];
    let desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![self_decl("swd:0", 6), self_decl("swd:0", 6)],
    };
    expect_ambiguous(&desc, &ports, "swd:0");
}

#[test]
fn attribute_refuses_a_self_interface_colliding_with_the_control_interface() {
    let ports = vec![hand_port("/dev/ttyACM1", HW_ID, CONTROL_INTERFACE)];
    let control = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![self_decl("swd:0", CONTROL_INTERFACE)],
    };
    expect_ambiguous(&control, &ports, "swd:0");
}

#[test]
fn attribute_refuses_zero_usb_vid_or_pid() {
    let ports = vec![ext_port(
        "/dev/ttyACM3",
        BRIDGE_VID,
        BRIDGE_PID,
        "s1",
        Some(0),
    )];
    let zero_vid = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![ChannelDeclaration {
            channel: "serial:0".to_owned(),
            transport: Transport::Uart,
            endpoint: Endpoint::Usb {
                device: EndpointDevice::Attached,
                interface: 0,
                vid: Some(0),
                pid: Some(BRIDGE_PID),
                serial: None,
            },
        }],
    };
    expect_ambiguous(&zero_vid, &ports, "serial:0");

    let zero_pid = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![ChannelDeclaration {
            channel: "serial:0".to_owned(),
            transport: Transport::Uart,
            endpoint: Endpoint::Usb {
                device: EndpointDevice::Attached,
                interface: 0,
                vid: Some(BRIDGE_VID),
                pid: Some(0),
                serial: None,
            },
        }],
    };
    expect_ambiguous(&zero_pid, &ports, "serial:0");
}

#[test]
fn attribute_refuses_usb_carrier_impersonating_board_identity() {
    let ports = vec![
        hand_port("/dev/ttyACM2", HW_ID, 6),
        ext_port("/dev/ttyACM3", HAND_VID, BRIDGE_PID, "c1", Some(0)),
        ext_port("/dev/ttyACM4", BRIDGE_VID, HAND_PID, "c2", Some(0)),
    ];
    let full = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![ChannelDeclaration {
            channel: "serial:0".to_owned(),
            transport: Transport::Uart,
            endpoint: Endpoint::Usb {
                device: EndpointDevice::Attached,
                interface: 6,
                vid: Some(HAND_VID),
                pid: Some(HAND_PID),
                serial: None,
            },
        }],
    };
    expect_ambiguous(&full, &ports, "serial:0");

    let vid_only = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![ChannelDeclaration {
            channel: "serial:0".to_owned(),
            transport: Transport::Uart,
            endpoint: Endpoint::Usb {
                device: EndpointDevice::Attached,
                interface: 0,
                vid: Some(HAND_VID),
                pid: Some(BRIDGE_PID),
                serial: None,
            },
        }],
    };
    let attributed =
        attribute(&hand_board(), &vid_only, &ports).expect("sharing only the board VID is allowed");
    assert_eq!(
        attributed.binding.port_for(ch("serial:0")),
        Some(Some("/dev/ttyACM3"))
    );

    let pid_only = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![ChannelDeclaration {
            channel: "serial:0".to_owned(),
            transport: Transport::Uart,
            endpoint: Endpoint::Usb {
                device: EndpointDevice::Attached,
                interface: 0,
                vid: Some(BRIDGE_VID),
                pid: Some(HAND_PID),
                serial: None,
            },
        }],
    };
    let attributed =
        attribute(&hand_board(), &pid_only, &ports).expect("sharing only the board PID is allowed");
    assert_eq!(
        attributed.binding.port_for(ch("serial:0")),
        Some(Some("/dev/ttyACM4"))
    );
}

#[test]
fn attribute_refuses_non_printable_ascii_serial() {
    let ports = vec![ext_port(
        "/dev/ttyACM3",
        BRIDGE_VID,
        BRIDGE_PID,
        "ok",
        Some(0),
    )];
    let desc = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![usb_decl("serial:0", 0, Some("bad\nserial"))],
    };
    expect_ambiguous(&desc, &ports, "serial:0");
}

#[test]
fn attribute_refuses_empty_or_non_printable_board_identifier() {
    let ports = vec![hand_port("/dev/ttyACM2", HW_ID, 6)];
    let empty = DescribeResult {
        refused: Vec::new(),
        board: String::new(),
        channels: vec![self_decl("swd:0", 6)],
    };
    expect_ambiguous(&empty, &ports, "invalid board identifier");
    expect_ambiguous(&empty, &ports, "non-empty printable ASCII text");

    let non_printable = DescribeResult {
        refused: Vec::new(),
        board: "bad\x01board".to_owned(),
        channels: vec![self_decl("swd:0", 6)],
    };
    expect_ambiguous(&non_printable, &ports, "invalid board identifier");
    expect_ambiguous(&non_printable, &ports, "bad\\u{1}board");
}

fn carrier(channel: &str, vid: u16, pid: u16, interface: u8, serial: Option<&str>) -> CarrierEntry {
    CarrierEntry {
        channel: channel.to_owned(),
        device: crate::plugin::CarrierDevice::Attached {
            vid,
            pid,
            interface,
            serial: serial.map(str::to_owned),
        },
    }
}

fn board_carrier(channel: &str) -> CarrierEntry {
    CarrierEntry {
        channel: channel.to_owned(),
        device: crate::plugin::CarrierDevice::Board {
            peripheral: crate::plugin::CarrierPeripheral::Uart,
            tx: 4,
            rx: 5,
        },
    }
}

fn swd_only_baseline() -> DescribeResult {
    DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![self_decl("swd:0", 6)],
    }
}

fn expect_overlay_refusal(baseline: &DescribeResult, carriers: &[CarrierEntry], needle: &str) {
    let error = overlay(baseline, carriers)
        .expect_err("an overlay that contradicts the baseline is refused");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error:?}");
    assert!(
        error.message.contains(PACKAGE_PATH),
        "the failure names the document: {error:?}"
    );
    assert!(
        error.message.contains(needle),
        "expected the message {:?} to contain {needle:?}",
        error.message
    );
}

#[test]
fn overlay_adds_a_channel_the_baseline_lacks_and_binds_it() {
    let baseline = swd_only_baseline();
    let carriers = [carrier("serial:0", BRIDGE_VID, BRIDGE_PID, 0, None)];
    let merged =
        overlay(&baseline, &carriers).expect("a carrier for an undeclared channel adds it");
    assert_eq!(
        merged.channels.len(),
        2,
        "the baseline keeps swd:0 and gains serial:0"
    );
    let added = merged
        .channels
        .iter()
        .find(|declaration| declaration.channel == "serial:0")
        .expect("the overlay added the carrier's channel");
    let Endpoint::Usb {
        vid,
        pid,
        interface,
        serial,
        ..
    } = &added.endpoint
    else {
        unreachable!("the overlay added a usb declaration")
    };
    assert_eq!((*vid, *pid), (Some(BRIDGE_VID), Some(BRIDGE_PID)));
    assert_eq!(*interface, 0);
    assert_eq!(serial.as_deref(), None);

    let ports = vec![
        hand_port("/dev/ttyACM1", HW_ID, CONTROL_INTERFACE),
        hand_port("/dev/ttyACM2", HW_ID, 6),
        ext_port("/dev/ttyACM3", BRIDGE_VID, BRIDGE_PID, "b1", Some(0)),
    ];
    let attributed = attribute(&hand_board(), &merged, &ports)
        .expect("the overlaid description binds the carrier's device");
    assert_eq!(
        attributed.binding.port_for(ch("serial:0")),
        Some(Some("/dev/ttyACM3"))
    );
    assert_eq!(
        attributed.binding.port_for(ch("swd:0")),
        Some(Some("/dev/ttyACM2"))
    );
}

#[test]
fn overlay_with_no_entries_leaves_the_baseline() {
    let baseline = swd_only_baseline();
    let merged = overlay(&baseline, &[]).expect("no carriers is the baseline");
    assert_eq!(
        merged, baseline,
        "a board with no valid package has no overlay"
    );
}

#[test]
fn overlay_adds_only_a_serial_to_a_baseline_channel() {
    let baseline = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![usb_decl("serial:0", 0, None)],
    };
    let carriers = [carrier(
        "serial:0",
        BRIDGE_VID,
        BRIDGE_PID,
        0,
        Some("alpha-01"),
    )];
    let merged = overlay(&baseline, &carriers)
        .expect("a carrier may add the serial a baseline declaration lacks");
    let Endpoint::Usb {
        vid,
        pid,
        interface,
        serial,
        ..
    } = &merged.channels[0].endpoint
    else {
        unreachable!("the baseline declares a usb endpoint")
    };
    assert_eq!((*vid, *pid), (Some(BRIDGE_VID), Some(BRIDGE_PID)));
    assert_eq!(*interface, 0);
    assert_eq!(
        serial.as_deref(),
        Some("alpha-01"),
        "the carrier's serial was added"
    );

    let ports = vec![
        ext_port("/dev/ttyACM3", BRIDGE_VID, BRIDGE_PID, "ALPHA-01", Some(0)),
        ext_port("/dev/ttyACM4", BRIDGE_VID, BRIDGE_PID, "beta-02", Some(0)),
    ];
    let attributed = attribute(&hand_board(), &merged, &ports)
        .expect("the added serial picks the device that reports it");
    assert_eq!(
        attributed.binding.port_for(ch("serial:0")),
        Some(Some("/dev/ttyACM3")),
        "the serial matches after ASCII upper-casing"
    );
}

#[test]
fn overlay_refuses_an_entry_that_differs_from_the_baseline() {
    let baseline = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![usb_decl("serial:0", 0, None)],
    };
    let other_vid = 0x1111;
    let other_pid = 0x2222;
    expect_overlay_refusal(
        &baseline,
        &[carrier("serial:0", other_vid, BRIDGE_PID, 0, None)],
        "differs from the board's own declaration",
    );
    expect_overlay_refusal(
        &baseline,
        &[carrier("serial:0", BRIDGE_VID, other_pid, 0, None)],
        "differs from the board's own declaration",
    );
    expect_overlay_refusal(
        &baseline,
        &[carrier("serial:0", BRIDGE_VID, BRIDGE_PID, 2, None)],
        "differs from the board's own declaration",
    );
}

#[test]
fn overlay_refuses_a_serial_that_changes_the_baseline() {
    let baseline = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![usb_decl("serial:0", 0, Some("alpha-01"))],
    };
    expect_overlay_refusal(
        &baseline,
        &[carrier(
            "serial:0",
            BRIDGE_VID,
            BRIDGE_PID,
            0,
            Some("beta-02"),
        )],
        "differs from the serial",
    );
}

#[test]
fn overlay_refuses_a_carrier_for_a_channel_the_board_declares_as_self() {
    let baseline = swd_only_baseline();
    expect_overlay_refusal(
        &baseline,
        &[carrier("swd:0", BRIDGE_VID, BRIDGE_PID, 6, None)],
        "the board declares as one of its own channels",
    );

    let self_serial = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![self_decl("serial:0", 6)],
    };
    expect_overlay_refusal(
        &self_serial,
        &[carrier("serial:0", BRIDGE_VID, BRIDGE_PID, 6, None)],
        "the board declares as one of its own channels",
    );
}

/// A `board` carrier adds no channel at the daemon: the board applies it, and
/// the overlay merges only `attached` entries, so the description stays the
/// baseline's however the carrier names its channel.
#[test]
fn overlay_merges_no_board_carrier() {
    let baseline = swd_only_baseline();
    for channel in ["serial:4", "swd:0"] {
        let merged = overlay(&baseline, &[board_carrier(channel)])
            .expect("a board carrier is the board's to apply, never the daemon's");
        assert_eq!(
            merged, baseline,
            "a board carrier for {channel} adds no channel and changes none"
        );
    }
}
