use hand_contracts::{Device, ErrorKind};
use serialport::{SerialPortInfo, SerialPortType, UsbPortInfo};

use super::{
    project_port_map, project_ports, reconcile, DiscoveryError, CONTROL_INTERFACE, HAND_PID,
    HAND_VID,
};
use crate::test_support::{case, HW_ID, OTHER_HW_ID};

/// A port that cannot be opened: projection reads metadata only, so a path
/// that does not exist must not matter.
fn usb_port(
    port_name: &str,
    vid: u16,
    pid: u16,
    interface: Option<u8>,
    serial: Option<&str>,
) -> SerialPortInfo {
    SerialPortInfo {
        port_name: format!("/dev/not-a-real-port-{port_name}"),
        port_type: SerialPortType::UsbPort(UsbPortInfo {
            vid,
            pid,
            serial_number: serial.map(str::to_owned),
            manufacturer: Some("HANDPoly".to_owned()),
            product: Some("HANDPoly".to_owned()),
            location: None,
            interface,
        }),
    }
}

fn hand_port(interface: u8, serial: Option<&str>) -> SerialPortInfo {
    usb_port("hand", HAND_VID, HAND_PID, Some(interface), serial)
}

fn hand_port_on(port_name: &str, serial: &str) -> SerialPortInfo {
    usb_port(
        port_name,
        HAND_VID,
        HAND_PID,
        Some(CONTROL_INTERFACE),
        Some(serial),
    )
}

/// Every kind the two device methods can produce names its own failure, so
/// `error.message` never describes a provisioning fault as discovery.
#[test]
fn rpc_summaries_name_the_failure_the_device_methods_produce() {
    let summary = |kind: ErrorKind| {
        DiscoveryError {
            kind,
            message: "detail".to_owned(),
            hint: None,
        }
        .rpc_message()
    };
    assert_eq!(
        summary(ErrorKind::DeviceProvisionFailed),
        "device provisioning failed"
    );
    assert_eq!(
        summary(ErrorKind::DeviceDiscoveryFailed),
        "device discovery failed"
    );
    assert_eq!(
        summary(ErrorKind::ConfigInvalid),
        "invalid identity configuration"
    );
    assert_eq!(summary(ErrorKind::ChannelNotFound), "channel not found");
    assert_eq!(summary(ErrorKind::InvalidRequest), "invalid request");
    assert_eq!(summary(ErrorKind::Internal), "internal daemon error");
}

/// `project_ports` is the identity answer: one entry per distinct HAND control
/// interface, and every other port, interface or serial is refused or ignored.
#[test]
fn usb_projection_keeps_only_a_valid_hand_control_interface() {
    case("a HAND control interface projects", || {
        let ports = [hand_port(CONTROL_INTERFACE, Some(HW_ID))];
        assert_eq!(
            project_ports(&ports).expect("a HAND control interface projects"),
            [HW_ID]
        );
    });

    case("other interfaces and unrelated ports", || {
        let ports = [
            hand_port(1, Some(HW_ID)),
            hand_port(2, Some(HW_ID)),
            usb_port(
                "other-vid",
                0xabcd,
                0xef01,
                Some(CONTROL_INTERFACE),
                Some(HW_ID),
            ),
            usb_port("other", 0x1234, 0x5678, Some(0), Some("ABCDEF0123456789")),
            SerialPortInfo {
                port_name: "/dev/ttyS0".to_owned(),
                port_type: SerialPortType::PciPort,
            },
        ];
        assert_eq!(
            project_ports(&ports).expect("unrelated ports are ignored"),
            Vec::<String>::new()
        );
    });

    case("missing and malformed serials", || {
        for (serial, expected) in [
            (None, "no USB serial"),
            (Some(""), "malformed serial"),
            (Some("05b8ffd649769855"), "malformed serial"),
            (Some("05B8FFD64976985"), "malformed serial"),
            (Some("05B8FFD64976985G"), "malformed serial"),
        ] {
            let ports = [hand_port(CONTROL_INTERFACE, serial)];
            let error = project_ports(&ports).expect_err("an invalid serial fails discovery");
            assert_eq!(error.kind, ErrorKind::DeviceDiscoveryFailed);
            assert!(error.message.contains(expected), "{error}");
        }
    });

    case("repeated interface reports", || {
        let ports = [
            hand_port(CONTROL_INTERFACE, Some(HW_ID)),
            hand_port(CONTROL_INTERFACE, Some(HW_ID)),
            hand_port(CONTROL_INTERFACE, Some(OTHER_HW_ID)),
        ];
        assert_eq!(
            project_ports(&ports).expect("repeated reports collapse"),
            [HW_ID, OTHER_HW_ID]
        );
    });
}

/// `project_port_map` is the port answer: the control interface maps to its own
/// port name, one entry per board, and the same refusals apply.
#[test]
fn project_port_map_projects_only_valid_control_interfaces() {
    case("the control interface maps to its port name", || {
        let ports = [hand_port_on("ttyACM1", HW_ID)];
        let projected = project_port_map(&ports).expect("a control interface projects");
        assert_eq!(
            projected.get(HW_ID).map(String::as_str),
            Some("/dev/not-a-real-port-ttyACM1")
        );
    });

    case("other interfaces and unrelated ports", || {
        let ports = [
            hand_port(1, Some(HW_ID)),
            hand_port(2, Some(HW_ID)),
            usb_port(
                "other-vid",
                0xabcd,
                0xef01,
                Some(CONTROL_INTERFACE),
                Some(HW_ID),
            ),
            usb_port("other", 0x1234, 0x5678, Some(0), Some("ABCDEF0123456789")),
            SerialPortInfo {
                port_name: "/dev/ttyS0".to_owned(),
                port_type: SerialPortType::PciPort,
            },
        ];
        assert_eq!(
            project_port_map(&ports).expect("unrelated ports are ignored"),
            std::collections::BTreeMap::new()
        );
    });

    case("missing and malformed serials", || {
        for (serial, expected) in [
            (None, "no USB serial"),
            (Some(""), "malformed serial"),
            (Some("05b8ffd649769855"), "malformed serial"),
            (Some("05B8FFD64976985"), "malformed serial"),
            (Some("05B8FFD64976985G"), "malformed serial"),
        ] {
            let ports = [hand_port(CONTROL_INTERFACE, serial)];
            let error = project_port_map(&ports).expect_err("an invalid serial fails discovery");
            assert_eq!(error.kind, ErrorKind::DeviceDiscoveryFailed);
            assert!(error.message.contains(expected), "{error}");
        }
    });

    case("repeated reports collapse to the smallest name", || {
        let ports = [
            hand_port_on("ttyACM2", HW_ID),
            hand_port_on("ttyACM1", HW_ID),
            hand_port_on("ttyACM3", OTHER_HW_ID),
        ];
        let projected = project_port_map(&ports).expect("repeated reports collapse");
        assert_eq!(projected.len(), 2);
        assert_eq!(
            projected.get(HW_ID).map(String::as_str),
            Some("/dev/not-a-real-port-ttyACM1")
        );
        assert_eq!(
            projected.get(OTHER_HW_ID).map(String::as_str),
            Some("/dev/not-a-real-port-ttyACM3")
        );
        assert_eq!(
            project_ports(&ports).expect("the same input still projects identically"),
            [HW_ID, OTHER_HW_ID]
        );
    });
}

/// A board named by its cached model, and one with no valid package; one
/// entry per enumerated board, sorted by `dut` then `hw_id`, and no entry for
/// a board that does not enumerate.
#[test]
fn reconcile_names_each_enumerated_board_by_its_package() {
    let board = |hw_id: &str, model: Option<&str>| super::Board {
        hw_id: hw_id.to_owned(),
        control_port: "/dev/not-a-real-port".to_owned(),
        model: model.map(str::to_owned),
    };

    case("a published board is configured from any directory", || {
        let list = reconcile(&[board(HW_ID, Some("stm32h743"))]);
        assert_eq!(
            list.devices,
            [Device {
                dut: "stm32h743".to_owned(),
                hw_id: HW_ID.to_owned(),
                online: true,
                configured: true,
            }]
        );
    });

    case("an unpublished board is implicit", || {
        let list = reconcile(&[board(HW_ID, None)]);
        assert_eq!(
            list.devices,
            [Device {
                dut: HW_ID.to_owned(),
                hw_id: HW_ID.to_owned(),
                online: true,
                configured: false,
            }]
        );
    });

    case(
        "one entry per enumerated board, sorted by dut then hw_id",
        || {
            let list = reconcile(&[
                board("0000000000000004", None),
                board("0000000000000001", Some("alpha")),
                board("0000000000000002", Some("alpha")),
            ]);
            let keys: Vec<(&str, &str)> = list
                .devices
                .iter()
                .map(|device| (device.dut.as_str(), device.hw_id.as_str()))
                .collect();
            assert_eq!(
                keys,
                [
                    ("0000000000000004", "0000000000000004"),
                    ("alpha", "0000000000000001"),
                    ("alpha", "0000000000000002"),
                ]
            );
        },
    );

    case("a board that does not enumerate is not listed", || {
        assert_eq!(reconcile(&[]).devices, Vec::new());
    });
}
