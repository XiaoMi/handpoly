use super::super::{
    ChannelManager, DescriptionSource, Owner, PackageSource, PortEnumerator, State,
};
use super::harness::{
    all_capturing, all_offline, carrier_port, ch344, complete_ports, dut_port,
    five_channel_description, hand_port, history, lend_params, lifecycle_states, opens_on,
    overlay_manifest, port_for, ports_on, settled_states, states, swd_only_description,
    warning_lines, DelayedControlFactory, DescriptionOutcome, EmptyBench, Harness, World,
    BOUND_CHANNELS, EVENT_WAIT, NEW_PORTS, POLL_INTERVAL, PORTS, SERIAL0, SERIAL1, SERIAL2,
    SERIAL3, SERIAL4, SWD0, TEST_BRIDGE_PID, TEST_BRIDGE_VID,
};
use crate::channel::config;
use crate::channel::serial::testing::FakeBackends;
use crate::channel::serial::SerialBackendFactory;
use crate::control::{CachedPackage, Control, DescribeError};
use crate::discovery::{DiscoveryError, CONTROL_INTERFACE, HAND_PID, HAND_VID};
use crate::test_support::{case_local, HW_ID, OTHER_HW_ID};
use hand_contracts::channel::ChannelReleaseParams;
use hand_contracts::{CanonicalChannel, ChannelState, ChannelTail, ChannelTransport, ErrorKind};
use hand_control_link::message::{
    ChannelDeclaration, DescribeResult, Endpoint, EndpointDevice, ErrorKind as WireErrorKind,
    Transport,
};
use serialport::{SerialPortInfo, SerialPortType, UsbPortInfo};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use tokio::time::{sleep, timeout};

/// One complete board binds five channels and opens them all.
pub(super) async fn manager_binds_five_channels_into_capturing() {
    let harness = Harness::new("bind");
    harness.bind().await;
    let rows = harness.rows().await;
    assert_eq!(rows.len(), BOUND_CHANNELS.len());
    for (row, &channel) in rows.iter().zip(BOUND_CHANNELS) {
        assert_eq!(row.channel, channel);
        assert_eq!(
            row.dut, HW_ID,
            "an unconfigured board is addressed by hw_id"
        );
        assert_eq!(row.alias, None);
        assert_eq!(row.transport, ChannelTransport::Uart);
        assert_eq!(row.state, ChannelState::Capturing);
    }
    assert_eq!(
        harness.manager.channels().await.expect("a listing").len(),
        BOUND_CHANNELS.len()
    );
}

/// The bound board's own serial interface joins the binding as the last slot:
/// a board that enumerates no interface `6` binds the four CH344 channels
/// with `swd:0` offline, two ports claiming interface `6` are ambiguity, and
/// a reconciliation with the interface absent retries without opening
/// anything or logging a line.
pub(super) async fn manager_binds_the_dut_serial_interface() {
    case_local(
        "a board without interface 6 binds with swd:0 offline",
        manager_binds_without_the_dut_interface(),
    )
    .await;
    case_local(
        "the absent interface retries without opens or log lines",
        manager_retries_the_absent_interface_quietly(),
    )
    .await;
    case_local(
        "the interface appears and swd:0 captures",
        manager_recovers_the_dut_interface(),
    )
    .await;
    case_local(
        "two ports claiming interface 6 are ambiguous",
        manager_refuses_a_duplicated_dut_interface(),
    )
    .await;
    case_local(
        "unbound and malformed locators are refused",
        manager_refuses_unbound_and_malformed_locators(),
    )
    .await;
}

fn bridge_only_ports(hw_id: &str) -> Vec<SerialPortInfo> {
    complete_ports(hw_id)
        .into_iter()
        .filter(|port| {
            !matches!(
                &port.port_type,
                SerialPortType::UsbPort(usb)
                    if usb.vid == HAND_VID && usb.pid == HAND_PID
                        && usb.interface == Some(6)
            )
        })
        .collect()
}

async fn manager_binds_without_the_dut_interface() {
    let harness = Harness::new("swd-absent");
    harness.world.set(bridge_only_ports(HW_ID));
    harness.manager.reconcile().await;
    harness
        .settle_until("the four CH344 channels capture", |state| {
            states(state)
                == [
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                    ChannelState::Offline,
                ]
        })
        .await;
    let rows = harness.rows().await;
    assert_eq!(rows[4].channel, SWD0);
    assert_eq!(rows[4].state, ChannelState::Offline);
    assert_eq!(
        harness.backends.device(port_for(PORTS, SWD0)).open_calls(),
        0,
        "no open was dispatched for the absent interface"
    );
}

async fn manager_retries_the_absent_interface_quietly() {
    let harness = Harness::new("swd-retry");
    harness.world.set(bridge_only_ports(HW_ID));
    harness.manager.reconcile().await;
    harness
        .settle_until("the four CH344 channels capture", |state| {
            states(state)
                == [
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                    ChannelState::Offline,
                ]
        })
        .await;
    let opens = opens_on(&harness, PORTS);
    let log = harness.log();
    harness.manager.reconcile().await;
    harness.manager.settle().await;
    assert_eq!(opens_on(&harness, PORTS), opens, "nothing reopens");
    assert_eq!(
        harness.log(),
        log,
        "a reconciliation with the interface absent logs nothing"
    );
}

async fn manager_recovers_the_dut_interface() {
    let harness = Harness::new("swd-recover");
    harness.world.set(bridge_only_ports(HW_ID));
    harness.manager.reconcile().await;
    harness
        .settle_until("swd:0 is offline", |state| {
            state
                .binding
                .as_ref()
                .is_some_and(|lifecycle| lifecycle.channels[&SWD0].state == ChannelState::Offline)
        })
        .await;
    harness.complete();
    harness.manager.reconcile().await;
    harness
        .settle_until("swd:0 captures once the interface appears", all_capturing)
        .await;
    assert_eq!(
        harness.backends.device(port_for(PORTS, SWD0)).open_calls(),
        1,
        "exactly one open was dispatched for the appeared interface"
    );
    harness.device(SWD0).queue(b"dut\n");
    harness
        .settle_until("the last slot captures", |state| {
            history(state, SWD0) == b"dut\n"
        })
        .await;
}

async fn manager_refuses_a_duplicated_dut_interface() {
    let harness = Harness::new("swd-duplicate");
    harness.bind().await;
    harness.device(SWD0).queue(b"swd-history");
    harness
        .settle_until("swd:0 captures", |state| {
            history(state, SWD0) == b"swd-history"
        })
        .await;
    let mut ports = complete_ports(HW_ID);
    ports.insert(
        1,
        SerialPortInfo {
            port_name: "/dev/hand-manager-test-dut-second".to_owned(),
            port_type: SerialPortType::UsbPort(UsbPortInfo {
                vid: HAND_VID,
                pid: HAND_PID,
                serial_number: Some(HW_ID.to_owned()),
                manufacturer: Some("Raspberry Pi".to_owned()),
                product: Some("HANDPoly".to_owned()),
                location: None,
                interface: Some(6),
            }),
        },
    );
    harness.world.set(ports);
    let error = harness
        .manager
        .channels()
        .await
        .expect_err("two ports claiming interface 6 are ambiguous");
    assert_eq!(error.kind, ErrorKind::ChannelAttributionAmbiguous);
    assert!(error.message.contains("interface 6"), "{}", error.message);
    harness.manager.settle().await;
    assert!(
        all_offline(&*harness.manager.state.lock().await),
        "a self-channel conflict after binding takes every unleased channel offline"
    );
    let list_err = harness
        .manager
        .list(None)
        .await
        .expect_err("listing reports ambiguity during a self conflict");
    assert_eq!(list_err.kind, ErrorKind::ChannelAttributionAmbiguous);
    let write_err = harness
        .manager
        .write(SWD0, b"x")
        .await
        .expect_err("writes to swd:0 report ambiguity during a self conflict");
    assert_eq!(write_err.kind, ErrorKind::ChannelAttributionAmbiguous);
    let lend_err = harness
        .manager
        .lend(
            Owner::mint(),
            &lend_params(None, &["swd:0"], "conflict-tool"),
        )
        .await
        .expect_err("new lends report ambiguity during a self conflict");
    assert_eq!(lend_err.kind, ErrorKind::ChannelAttributionAmbiguous);
    assert_eq!(
        harness.history(SWD0).await,
        b"swd-history",
        "retained ring survives the self-channel conflict"
    );

    harness.complete();
    harness.manager.reconcile().await;
    harness
        .settle_until("all channels recover once duplicate clears", all_capturing)
        .await;
}

/// Capture is daemon-owned: bytes land in the ring with no client attached.
pub(super) async fn manager_captures_without_any_client() {
    let harness = Harness::new("capture");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"boot\n");
    harness
        .settle_until("captured bytes reach the ring", |state| {
            history(state, SERIAL0) == b"boot\n"
        })
        .await;
}

/// An occupied port takes only its own channel offline and retries.
pub(super) async fn manager_open_failure_offlines_one_channel_and_retries() {
    let harness = Harness::new("occupied");
    harness.device(SERIAL1).fail_open("the port is occupied");
    harness.complete();
    harness.manager.reconcile().await;
    harness
        .settle_until("only serial:1 is offline", |state| {
            states(state)
                == [
                    ChannelState::Capturing,
                    ChannelState::Offline,
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                ]
        })
        .await;
    assert!(harness.device(SERIAL1).open_calls() >= 1);
    let rows = harness.rows().await;
    assert!(
        rows[1]
            .detail
            .as_deref()
            .is_some_and(|reason| reason.contains("occupied")),
        "{:?}",
        rows[1].detail
    );

    harness.device(SERIAL1).allow_open();
    harness.manager.reconcile().await;
    harness
        .settle_until("serial:1 opens on retry", all_capturing)
        .await;
}

/// A read failure closes only its own handle and keeps the captured history.
pub(super) async fn manager_read_failure_offlines_one_channel_and_keeps_history() {
    let harness = Harness::new("read-failure");
    harness.bind().await;
    let device = harness.device(SERIAL2);
    device.queue(b"keep");
    device.queue_error("the cable was unplugged");
    harness
        .settle_until("serial:2 offline with its history", |state| {
            states(state)[2] == ChannelState::Offline && history(state, SERIAL2) == b"keep"
        })
        .await;
    let rows = harness.rows().await;
    assert_eq!(rows[2].state, ChannelState::Offline);
    assert!(
        rows[2]
            .detail
            .as_deref()
            .is_some_and(|reason| reason.contains("unplugged")),
        "{:?}",
        rows[2].detail
    );
    assert_eq!(rows[0].state, ChannelState::Capturing);
    assert_eq!(rows[1].state, ChannelState::Capturing);
    assert_eq!(rows[3].state, ChannelState::Capturing);
}

/// A write failure turns its channel offline without touching the others.
pub(super) async fn manager_write_failure_offlines_one_channel_and_recovers() {
    let harness = Harness::new("write-failure");
    harness.bind().await;
    harness
        .device(SERIAL3)
        .fail_write("the port rejected the write");
    let error = harness
        .manager
        .write(SERIAL3, b"x")
        .await
        .expect_err("a failed write is an error");
    assert_eq!(error.kind, ErrorKind::ChannelOffline);
    harness
        .settle_until("serial:3 offline after a failed write", |state| {
            states(state)[3] == ChannelState::Offline && all_capturing_others(state)
        })
        .await;
    let rows = harness.rows().await;
    assert!(
        rows[3]
            .detail
            .as_deref()
            .is_some_and(|reason| reason.contains("rejected")),
        "{:?}",
        rows[3].detail
    );

    harness.device(SERIAL3).allow_write();
    harness.manager.reconcile().await;
    harness
        .settle_until("serial:3 reopens after the write failure", all_capturing)
        .await;
    assert_eq!(
        harness
            .manager
            .write(SERIAL3, b"y")
            .await
            .expect("a write to a recovered channel"),
        1
    );
    assert_eq!(harness.device(SERIAL3).writes(), vec![b"y".to_vec()]);
}

fn all_capturing_others(state: &State) -> bool {
    let states = states(state);
    states[0] == ChannelState::Capturing
        && states[1] == ChannelState::Capturing
        && states[2] == ChannelState::Capturing
}

/// Unplugging the board keeps the binding and its history, then resumes it.
pub(super) async fn manager_board_loss_offlines_all_and_resumes_into_the_same_rings() {
    let harness = Harness::new("board-loss");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"before");
    harness
        .settle_until("the first bytes are captured", |state| {
            history(state, SERIAL0) == b"before"
        })
        .await;

    harness.world.set(Vec::new());
    harness.manager.reconcile().await;
    harness
        .settle_until("the vanished board is offline", all_offline)
        .await;
    let rows = harness
        .manager
        .channels()
        .await
        .expect("an offline binding still lists its history");
    assert_eq!(rows.len(), BOUND_CHANNELS.len());
    assert!(rows.iter().all(|row| row.state == ChannelState::Offline));
    assert_eq!(
        harness.history(SERIAL0).await,
        b"before",
        "buffers survive the offline interval"
    );

    harness.complete();
    harness.manager.reconcile().await;
    harness
        .settle_until("the same board resumes capture", all_capturing)
        .await;
    harness.device(SERIAL0).queue(b"after");
    harness
        .settle_until("new bytes join the retained history", |state| {
            history(state, SERIAL0) == b"beforeafter"
        })
        .await;
}

/// A partial bridge is an offline interval, not ambiguity, once bound.
pub(super) async fn manager_partial_bridge_offlines_without_ambiguity() {
    let harness = Harness::new("partial-bridge");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"history");
    harness
        .settle_until("history is captured", |state| {
            history(state, SERIAL0) == b"history"
        })
        .await;

    let mut ports = complete_ports(HW_ID);
    ports.retain(|port| {
        !matches!(
            &port.port_type,
            SerialPortType::UsbPort(usb) if usb.interface == Some(4)
        )
    });
    harness.world.set(ports);
    let listed = harness
        .manager
        .list(None)
        .await
        .expect("a partial declared bridge lists its channels without ambiguity");
    let states_listed: Vec<ChannelState> = listed.channels.iter().map(|row| row.state).collect();
    assert_eq!(
        states_listed,
        vec![
            ChannelState::Capturing,
            ChannelState::Capturing,
            ChannelState::Offline,
            ChannelState::Capturing,
            ChannelState::Capturing,
        ]
    );
    assert_eq!(harness.history(SERIAL0).await, b"history");

    harness.complete();
    harness.manager.reconcile().await;
    harness
        .settle_until("the complete bridge resumes", all_capturing)
        .await;
    assert_eq!(harness.history(SERIAL0).await, b"history");
}

/// A second board closes the handles, offlines the channels, keeps the rings
/// and makes every command report ambiguity until the conflict clears.
pub(super) async fn manager_conflicting_board_offlines_and_reports_ambiguity() {
    let harness = Harness::new("conflict-board");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"history");
    harness
        .settle_until("history is captured", |state| {
            history(state, SERIAL0) == b"history"
        })
        .await;

    let mut ports = complete_ports(HW_ID);
    ports.push(hand_port(OTHER_HW_ID));
    harness.world.set(ports);
    harness.manager.reconcile().await;
    harness
        .settle_until("the conflict closes the handles", all_offline)
        .await;
    let error = harness
        .manager
        .channels()
        .await
        .expect_err("a conflict reports attribution ambiguity");
    assert_eq!(error.kind, ErrorKind::ChannelAttributionAmbiguous);
    assert!(error.message.contains(OTHER_HW_ID), "{}", error.message);
    let write = harness
        .manager
        .write(SERIAL0, b"x")
        .await
        .expect_err("a conflict refuses writes");
    assert_eq!(write.kind, ErrorKind::ChannelAttributionAmbiguous);

    let reads = harness.device(SERIAL0).read_calls();
    harness.device(SERIAL0).queue(b"ignored");
    harness.manager.settle().await;
    assert_eq!(harness.device(SERIAL0).read_calls(), reads);
    assert_eq!(harness.history(SERIAL0).await, b"history");
    harness.device(SERIAL0).clear_reads();

    harness.complete();
    harness.manager.reconcile().await;
    harness
        .settle_until("the conflict clears and capture resumes", all_capturing)
        .await;
    harness.device(SERIAL0).queue(b"after");
    harness
        .settle_until("capture continues into the retained ring", |state| {
            history(state, SERIAL0) == b"historyafter"
        })
        .await;
}

/// A duplicated interface is a conflict too, and it clears the same way.
pub(super) async fn manager_duplicate_interface_offlines_and_reports_ambiguity() {
    let harness = Harness::new("conflict-duplicate");
    harness.bind().await;
    harness.device(SERIAL1).queue(b"kept");
    harness
        .settle_until("history is captured", |state| {
            history(state, SERIAL1) == b"kept"
        })
        .await;

    let mut ports = complete_ports(HW_ID);
    ports.push(ch344("/dev/hand-manager-test-intruder", 2));
    harness.world.set(ports);
    harness.manager.reconcile().await;
    harness
        .settle_until(
            "the duplicate interface offlines every unleased channel",
            all_offline,
        )
        .await;
    let error = harness
        .manager
        .channels()
        .await
        .expect_err("a duplicate interface reports attribution ambiguity");
    assert_eq!(error.kind, ErrorKind::ChannelAttributionAmbiguous);
    assert!(error.message.contains("serial:1"), "{}", error.message);
    assert_eq!(harness.history(SERIAL1).await, b"kept");

    harness.complete();
    harness.manager.reconcile().await;
    harness
        .settle_until("the duplicate conflict clears", all_capturing)
        .await;
    assert_eq!(harness.history(SERIAL1).await, b"kept");
}

/// Replacement hardware is a new lifecycle with fresh rings, not the old board.
pub(super) async fn manager_replacement_board_starts_fresh_rings() {
    let harness = Harness::new("replacement");
    harness.bind().await;
    let old_attachment = harness
        .manager
        .attach(None, "serial:0", ChannelTail::Bytes(0))
        .await
        .expect("an attachment on the old board");
    assert_eq!(old_attachment.hw_id(), HW_ID);
    harness.device(SERIAL0).queue(b"old");
    harness
        .settle_until("the old board is captured", |state| {
            history(state, SERIAL0) == b"old"
        })
        .await;

    harness.world.set(ports_on(OTHER_HW_ID, NEW_PORTS));
    harness.manager.reconcile().await;
    harness
        .settle_until("the replacement board captures", |state| {
            all_capturing(state)
                && state
                    .binding
                    .as_ref()
                    .is_some_and(|lifecycle| lifecycle.hw_id == OTHER_HW_ID)
        })
        .await;
    let rows = harness.rows().await;
    assert!(rows.iter().all(|row| row.dut == OTHER_HW_ID));
    assert_eq!(
        harness.history(SERIAL0).await,
        Vec::<u8>::new(),
        "a different hw_id does not inherit the old ring"
    );

    let new_writes = harness
        .backends
        .device(port_for(NEW_PORTS, SERIAL0))
        .writes();
    let error = harness
        .manager
        .input(
            old_attachment.hw_id(),
            SERIAL0,
            b"stale",
            &old_attachment.delivery(),
        )
        .await
        .expect_err("the old attachment is not bound to the replacement");
    assert_eq!(error.kind, ErrorKind::ChannelNotFound);
    assert_eq!(
        harness
            .backends
            .device(port_for(NEW_PORTS, SERIAL0))
            .writes(),
        new_writes,
        "the rejected input must not write to the new device"
    );
    assert!(
        new_writes.is_empty(),
        "the new device has not received any writes yet"
    );

    harness.device(SERIAL0).queue(b"stale");
    harness.manager.settle().await;
    assert_eq!(
        harness.history(SERIAL0).await,
        Vec::<u8>::new(),
        "events from the replaced board are ignored"
    );

    harness
        .backends
        .device(port_for(NEW_PORTS, SERIAL0))
        .queue(b"new");
    harness
        .settle_until("the replacement board captures anew", |state| {
            history(state, SERIAL0) == b"new"
        })
        .await;
}

/// A board whose valid package turns broken binds the defaults again: the
/// fields the package supplied reopen at the built-in settings, the rings
/// survive, and no warning is logged.
pub(super) async fn manager_a_broken_package_binds_the_defaults_again() {
    let harness = Harness::new("package-broken");
    harness.set_valid_package(
        HW_ID,
        r#"{"alias":"burn","channel":"serial:0","baud_rate":9600}"#,
    );
    harness.bind().await;
    harness.device(SERIAL0).queue(b"history");
    harness
        .settle_until("history is captured", |state| {
            history(state, SERIAL0) == b"history"
        })
        .await;
    let opens: Vec<usize> = BOUND_CHANNELS
        .iter()
        .map(|&channel| harness.device(channel).open_calls())
        .collect();

    harness.set_broken_package(HW_ID);
    harness.manager.reconcile().await;
    harness
        .settle_until("the defaults capture again", all_capturing)
        .await;

    let rows = harness
        .manager
        .channels()
        .await
        .expect("a broken package does not fail a command");
    assert_eq!(rows.len(), BOUND_CHANNELS.len());
    assert!(
        rows.iter().all(|row| row.dut == HW_ID),
        "a board without a usable package is addressed by hw_id"
    );
    assert!(rows.iter().all(|row| row.alias.is_none()));
    assert_eq!(
        rows.iter().map(|row| row.state).collect::<Vec<_>>(),
        vec![ChannelState::Capturing; BOUND_CHANNELS.len()],
        "the binding keeps capturing"
    );
    assert_eq!(
        harness.device(SERIAL0).open_calls(),
        opens[0] + 1,
        "the field the package supplied reopens at the default"
    );
    assert_eq!(
        harness
            .device(SERIAL0)
            .last_settings()
            .map(|settings| settings.baud_rate),
        Some(config::DEFAULT_BAUD_RATE),
        "the default is the setting in force"
    );
    for (index, channel) in BOUND_CHANNELS.iter().copied().enumerate().skip(1) {
        assert_eq!(
            harness.device(channel).open_calls(),
            opens[index],
            "{channel} must not restart"
        );
    }
    assert_eq!(
        harness.history(SERIAL0).await,
        b"history",
        "the reopen keeps the ring"
    );
    assert_eq!(
        warning_lines(&harness),
        Vec::<String>::new(),
        "a broken package is a fault for the commands that need the document, never a warning"
    );

    harness.manager.reconcile().await;
    harness
        .manager
        .channels()
        .await
        .expect("the defaults keep answering");
    assert_eq!(
        harness.device(SERIAL0).open_calls(),
        opens[0] + 1,
        "no further reopen follows"
    );
    assert_eq!(warning_lines(&harness).len(), 0);
}

/// A board whose package disappears from the cache binds the defaults again:
/// the binding is addressed by `hw_id`, the package's field reopens at the
/// built-in default, and no warning is logged.
pub(super) async fn manager_an_absent_package_binds_the_defaults_again() {
    let harness = Harness::new("package-absent");
    harness.set_valid_package(HW_ID, r#"{"channel":"serial:1","baud_rate":9600}"#);
    harness.bind().await;
    assert_eq!(
        harness
            .device(SERIAL1)
            .last_settings()
            .map(|settings| settings.baud_rate),
        Some(9600),
        "the binding opens at the package's baud rate"
    );
    let opens: Vec<usize> = BOUND_CHANNELS
        .iter()
        .map(|&channel| harness.device(channel).open_calls())
        .collect();

    harness.clear_package(HW_ID);
    harness.manager.reconcile().await;
    harness
        .settle_until("the defaults capture again", all_capturing)
        .await;

    let rows = harness
        .manager
        .channels()
        .await
        .expect("an absent package does not fail a command");
    assert_eq!(rows.len(), BOUND_CHANNELS.len());
    assert!(
        rows.iter().all(|row| row.dut == HW_ID),
        "the binding is addressed by hw_id"
    );
    assert_eq!(
        harness
            .device(SERIAL1)
            .last_settings()
            .map(|settings| settings.baud_rate),
        Some(config::DEFAULT_BAUD_RATE),
        "the field the package supplied falls back to the built-in default"
    );
    assert_eq!(
        harness.device(SERIAL1).open_calls(),
        opens[1] + 1,
        "only the changed channel reopens"
    );
    for (index, channel) in BOUND_CHANNELS.iter().copied().enumerate() {
        if channel != SERIAL1 {
            assert_eq!(
                harness.device(channel).open_calls(),
                opens[index],
                "{channel} must not restart"
            );
        }
    }
    assert_eq!(
        warning_lines(&harness),
        Vec::<String>::new(),
        "an absent package produces no warning"
    );

    harness.manager.reconcile().await;
    assert_eq!(
        harness.device(SERIAL1).open_calls(),
        opens[1] + 1,
        "no further reopen follows"
    );
    assert_eq!(warning_lines(&harness).len(), 0);
}

/// A board whose package is already broken at the first enumeration binds
/// the documented defaults, and no warning is logged.
pub(super) async fn manager_a_broken_package_at_start_binds_the_defaults() {
    let harness = Harness::new("package-broken-at-start");
    harness.set_broken_package(HW_ID);
    harness.complete();
    harness.manager.reconcile().await;
    harness
        .settle_until("the defaults capture", all_capturing)
        .await;

    let rows = harness
        .manager
        .channels()
        .await
        .expect("the defaults keep answering with no usable package");
    assert_eq!(rows.len(), BOUND_CHANNELS.len());
    for row in rows {
        assert_eq!(
            row.dut, HW_ID,
            "a board without a usable package is addressed by hw_id"
        );
        assert_eq!(row.alias, None);
        assert_eq!(row.state, ChannelState::Capturing);
    }
    assert_eq!(
        harness
            .device(SERIAL0)
            .last_settings()
            .map(|settings| settings.baud_rate),
        Some(config::DEFAULT_BAUD_RATE)
    );
    assert_eq!(
        warning_lines(&harness),
        Vec::<String>::new(),
        "a broken package produces no warning"
    );
}

/// The list names the board by its package's model, and by `hw_id` when the
/// cache holds no usable package; only the `hw_id` selects it.
pub(super) async fn manager_list_names_the_board_by_model_or_hw_id() {
    let harness = Harness::new("package-list");
    harness.set_valid_package(HW_ID, r#"{"channel":"serial:0","baud_rate":9600}"#);
    harness.bind().await;
    let list = harness.manager.list(None).await.expect("a valid list");
    assert_eq!(list.channels.len(), BOUND_CHANNELS.len());
    assert!(
        list.channels.iter().all(|row| row.dut == "front-lock"),
        "the board is named by its package's model"
    );
    assert_eq!(
        harness
            .manager
            .list(Some(HW_ID))
            .await
            .expect("the hw_id selects the board"),
        list
    );
    let refused = harness
        .manager
        .list(Some("front-lock"))
        .await
        .expect_err("the displayed model is not an identity");
    assert_eq!(refused.kind, ErrorKind::ChannelNotFound);
    let refused = harness
        .manager
        .list(Some("another"))
        .await
        .expect_err("a differing dut is refused");
    assert_eq!(refused.kind, ErrorKind::ChannelNotFound);

    harness.clear_package(HW_ID);
    let list = harness.manager.list(None).await.expect("a list");
    assert_eq!(list.channels.len(), BOUND_CHANNELS.len());
    assert!(
        list.channels.iter().all(|row| row.dut == HW_ID),
        "the board falls back to its hw_id"
    );
    assert_eq!(
        warning_lines(&harness),
        Vec::<String>::new(),
        "the list carries no warning and logs none"
    );
}

/// A changed line setting restarts only its worker and keeps its ring.
pub(super) async fn manager_setting_change_restarts_only_that_worker() {
    let harness = Harness::new("config-restart");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"history");
    harness
        .settle_until("history is captured", |state| {
            history(state, SERIAL0) == b"history"
        })
        .await;
    let opens: Vec<usize> = BOUND_CHANNELS
        .iter()
        .map(|&channel| harness.device(channel).open_calls())
        .collect();

    harness.set_valid_package(HW_ID, r#"{"channel":"serial:0","baud_rate":9600}"#);
    harness.manager.reconcile().await;
    harness
        .settle_until("the reconfigured channel captures", |state| {
            all_capturing(state)
                && state
                    .binding
                    .as_ref()
                    .is_some_and(|lifecycle| lifecycle.dut() == "front-lock")
        })
        .await;

    assert_eq!(
        harness.device(SERIAL0).open_calls(),
        opens[0] + 1,
        "the changed channel reopens once"
    );
    assert_eq!(
        harness
            .device(SERIAL0)
            .last_settings()
            .expect("the last open settings")
            .baud_rate,
        9600
    );
    for (index, channel) in BOUND_CHANNELS.iter().copied().enumerate().skip(1) {
        assert_eq!(
            harness.device(channel).open_calls(),
            opens[index],
            "{channel} must not restart"
        );
    }
    assert_eq!(
        harness.history(SERIAL0).await,
        b"history",
        "a restart keeps the ring"
    );
    let rows = harness.rows().await;
    assert!(rows.iter().all(|row| row.dut == "front-lock"));
    assert_eq!(rows[0].alias, None);
}

/// The background reconciler polls on its own and the poll interval is one second.
pub(super) async fn manager_polls_in_the_background() {
    let harness = Harness::new("polling");
    let background = Arc::clone(&harness.manager)
        .spawn_background(Duration::from_millis(20))
        .await;
    harness.complete();

    let mut captured = false;
    for _ in 0..200 {
        {
            let state = harness.manager.state.lock().await;
            if all_capturing(&state) {
                captured = true;
                break;
            }
        }
        sleep(Duration::from_millis(10)).await;
    }
    background.abort();
    assert!(captured, "the background reconciler binds and captures");
    assert_eq!(
        POLL_INTERVAL,
        Duration::from_secs(1),
        "the daemon polls once per second"
    );
}

/// An enumeration fault stays a discovery failure and keeps capture running.
pub(super) async fn manager_enumeration_fault_is_a_discovery_failure() {
    let harness = Harness::new("enumeration-fault");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"history");
    harness
        .settle_until("history is captured", |state| {
            history(state, SERIAL0) == b"history"
        })
        .await;

    harness.world.fail("the host refused enumeration");
    let error = harness
        .manager
        .channels()
        .await
        .expect_err("an enumeration fault fails channel commands");
    assert_eq!(error.kind, ErrorKind::DeviceDiscoveryFailed);
    assert!(
        error.message.contains("the host refused enumeration"),
        "{}",
        error.message
    );
    assert_eq!(
        states(&*harness.manager.state.lock().await),
        vec![ChannelState::Capturing; BOUND_CHANNELS.len()],
        "enumeration does not touch open workers"
    );

    harness.world.recover();
    assert_eq!(
        harness
            .manager
            .channels()
            .await
            .expect("enumeration recovers")
            .len(),
        BOUND_CHANNELS.len()
    );
    assert_eq!(harness.history(SERIAL0).await, b"history");
}

/// A fresh incomplete bridge is ambiguity; a complete one binds.
pub(super) async fn manager_without_a_binding_reports_empty_or_ambiguous() {
    let harness = Harness::new("no-binding");
    assert!(
        harness
            .manager
            .channels()
            .await
            .expect("no board is an empty success")
            .is_empty(),
        "valid configuration and no board list nothing"
    );

    let mut ports = complete_ports(HW_ID);
    ports.retain(|port| {
        !matches!(
            &port.port_type,
            SerialPortType::UsbPort(usb) if usb.interface == Some(6)
        )
    });
    harness.world.set(ports);
    let error = harness
        .manager
        .channels()
        .await
        .expect_err("a new incomplete bridge is ambiguous");
    assert_eq!(error.kind, ErrorKind::ChannelAttributionAmbiguous);
    assert!(error.message.contains("serial:3"), "{}", error.message);

    harness.complete();
    assert_eq!(
        harness
            .manager
            .channels()
            .await
            .expect("a complete bridge binds")
            .len(),
        BOUND_CHANNELS.len()
    );
    harness
        .settle_until("the new binding captures", all_capturing)
        .await;
}

/// The package's aliases and line settings apply to the bound board.
pub(super) async fn manager_applies_configured_aliases_and_settings() {
    let harness = Harness::new("configured");
    harness.set_valid_package(
        HW_ID,
        r#"{"alias":"burn","channel":"serial:1","baud_rate":9600}"#,
    );
    harness.bind().await;

    let rows = harness.rows().await;
    assert!(rows.iter().all(|row| row.dut == "front-lock"));
    assert_eq!(rows[1].alias.as_deref(), Some("burn"));
    assert_eq!(rows[0].alias, None);
    assert_eq!(
        harness
            .device(SERIAL1)
            .last_settings()
            .expect("the configured open settings")
            .baud_rate,
        9600
    );
    assert_eq!(
        harness
            .device(SERIAL0)
            .last_settings()
            .expect("the default open settings")
            .baud_rate,
        115_200
    );
}

/// A package snapshot blocked on its lock does not block the Tokio runtime.
pub(super) async fn manager_runs_blocking_sources_off_the_runtime() {
    struct Gate {
        entered: Arc<tokio::sync::Notify>,
        release: Arc<(Mutex<bool>, Condvar)>,
    }

    impl PackageSource for Gate {
        fn packages(&self) -> HashMap<String, CachedPackage> {
            self.entered.notify_one();
            let (lock, condvar) = &*self.release;
            let mut released = lock.lock().expect("the gate");
            while !*released {
                released = condvar.wait(released).expect("the gate");
            }
            HashMap::new()
        }

        fn wait_for_package<'a>(
            &'a self,
            _hw_id: &'a str,
            _bound: Duration,
        ) -> Pin<Box<dyn Future<Output = Option<CachedPackage>> + Send + 'a>> {
            Box::pin(async move { self.packages().remove(_hw_id) })
        }
    }

    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let world = Arc::new(World::default());
    world.set(complete_ports(HW_ID));
    let manager = Arc::new(ChannelManager::new(
        Arc::clone(&world) as Arc<dyn PortEnumerator>,
        Arc::new(Gate {
            entered: Arc::clone(&entered),
            release: Arc::clone(&release),
        }),
        Arc::clone(&FakeBackends::new()) as Arc<dyn SerialBackendFactory>,
    ));

    let reconciling = tokio::spawn({
        let manager = Arc::clone(&manager);
        async move { manager.reconcile().await }
    });
    timeout(EVENT_WAIT, entered.notified())
        .await
        .expect("the blocking configuration source starts");

    let responsive = Arc::new(AtomicBool::new(false));
    let probe = tokio::spawn({
        let responsive = Arc::clone(&responsive);
        async move { responsive.store(true, Ordering::SeqCst) }
    });
    timeout(EVENT_WAIT, probe)
        .await
        .expect("the runtime stays responsive")
        .expect("the probe task");
    assert!(responsive.load(Ordering::SeqCst));

    {
        let (lock, condvar) = &*release;
        *lock.lock().expect("the gate") = true;
        condvar.notify_all();
    }
    timeout(EVENT_WAIT, reconciling)
        .await
        .expect("reconciliation finishes")
        .expect("the reconciliation task");
}

/// Naming a well-formed locator the board does not have (or an alias
/// declared for one) fails as `channel-not-found` naming the locators the
/// board carries, and a malformed spelling fails as `channel-not-found`
/// without touching any channel.
pub(super) async fn manager_refuses_unbound_and_malformed_locators() {
    let harness = Harness::new("unbound-and-malformed");
    harness.set_valid_package(
        HW_ID,
        r#"{"channel":"serial:4","alias":"burn","baud_rate":9600}"#,
    );
    harness.bind().await;

    for (label, requested) in [
        ("unbound locator", "serial:4"),
        ("unbound alias", "burn"),
        ("malformed locator", "serial:00"),
    ] {
        let read = harness
            .manager
            .read(None, requested, ChannelTail::Bytes(0))
            .await
            .expect_err(label);
        assert_eq!(read.kind, ErrorKind::ChannelNotFound, "{label}: {read:?}");
        let send = harness
            .manager
            .send(None, requested, b"x", false)
            .await
            .expect_err(label);
        assert_eq!(send.kind, ErrorKind::ChannelNotFound, "{label}: {send:?}");

        for channel in ["serial:0", "serial:1", "serial:2", "serial:3", "swd:0"] {
            assert!(
                read.message.contains(channel),
                "{label}: failure names {channel}: {}",
                read.message
            );
        }
    }

    for &channel in BOUND_CHANNELS {
        assert!(
            harness.device(channel).writes().is_empty(),
            "a refused request addresses no channel"
        );
    }
}

pub(super) async fn manager_validation_failure_after_binding_offlines_every_unleased_channel() {
    let harness = Harness::new("post-bind-invalid-desc");
    harness.descriptions.clear_fallback();
    let port_a = format!("/dev/hand-manager-test-control-{HW_ID}");
    let port_b = "/dev/hand-manager-test-control-invalid-desc".to_owned();
    harness.descriptions.set_scripted(
        HW_ID,
        &port_a,
        DescriptionOutcome::Ok(five_channel_description()),
    );
    let invalid_description = DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![
            ChannelDeclaration {
                channel: "serial:0".to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Attached,
                    interface: 0,
                    vid: Some(TEST_BRIDGE_VID),
                    pid: Some(TEST_BRIDGE_PID),
                    serial: None,
                },
            },
            ChannelDeclaration {
                channel: "serial:0".to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Attached,
                    interface: 2,
                    vid: Some(TEST_BRIDGE_VID),
                    pid: Some(TEST_BRIDGE_PID),
                    serial: None,
                },
            },
            ChannelDeclaration {
                channel: "swd:0".to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Board,
                    interface: 6,
                    vid: None,
                    pid: None,
                    serial: None,
                },
            },
        ],
    };
    harness
        .descriptions
        .set_scripted(HW_ID, &port_b, DescriptionOutcome::Ok(invalid_description));
    harness.complete();
    let initial = harness
        .manager
        .list(None)
        .await
        .expect("initial valid description binds");
    assert_eq!(initial.channels.len(), 5);
    harness.device(SWD0).queue(b"keep-swd");
    harness
        .settle_until("initial capture lands", |state| {
            history(state, SWD0) == b"keep-swd"
        })
        .await;

    let ports_b = vec![
        SerialPortInfo {
            port_name: port_b,
            port_type: SerialPortType::UsbPort(UsbPortInfo {
                vid: HAND_VID,
                pid: HAND_PID,
                serial_number: Some(HW_ID.to_owned()),
                manufacturer: Some("Raspberry Pi".to_owned()),
                product: Some("HANDPoly".to_owned()),
                location: None,
                interface: Some(CONTROL_INTERFACE),
            }),
        },
        ch344(port_for(PORTS, SERIAL0), 0),
        ch344(port_for(PORTS, SERIAL1), 2),
        ch344(port_for(PORTS, SERIAL2), 4),
        ch344(port_for(PORTS, SERIAL3), 6),
        dut_port(port_for(PORTS, SWD0), HW_ID),
    ];
    harness.world.set(ports_b);
    let err = harness
        .manager
        .channels()
        .await
        .expect_err("a description failing validation after binding reports ambiguity");
    assert_eq!(err.kind, ErrorKind::ChannelAttributionAmbiguous);
    assert!(err.message.contains("serial:0"), "{}", err.message);
    harness.manager.settle().await;
    assert!(
        all_offline(&*harness.manager.state.lock().await),
        "a description failing validation after binding takes every unleased channel offline"
    );
    assert_eq!(
        harness.history(SWD0).await,
        b"keep-swd",
        "retained ring survives the post-binding validation failure"
    );
}

pub(super) async fn manager_other_board_missing_device_fails_as_ambiguous_and_keeps_a_releasable() {
    let harness = Harness::new("missing-other-board");
    harness.descriptions.clear_fallback();
    let port_a_control = format!("/dev/hand-manager-test-control-{HW_ID}");
    let port_b_control = format!("/dev/hand-manager-test-control-{OTHER_HW_ID}");
    harness
        .descriptions
        .set_cached(HW_ID, &port_a_control, five_channel_description());
    harness
        .descriptions
        .set_cached(OTHER_HW_ID, &port_b_control, five_channel_description());
    harness.packages.set_valid(OTHER_HW_ID, OTHER_HW_ID, "");

    harness.bind().await;
    harness.device(SERIAL0).queue(b"board-a-serial0");
    harness.device(SERIAL1).queue(b"board-a-serial1");
    harness
        .settle_until("board A captures history", |state| {
            history(state, SERIAL0) == b"board-a-serial0"
                && history(state, SERIAL1) == b"board-a-serial1"
        })
        .await;

    let opens_before: Vec<usize> = BOUND_CHANNELS
        .iter()
        .map(|&channel| harness.device(channel).open_calls())
        .collect();
    let lease_owner = Owner::mint();
    let held = harness
        .manager
        .lend(
            lease_owner,
            &lend_params(Some(HW_ID), &["serial:1"], "tool-a"),
        )
        .await
        .expect("board A lends serial:1");

    let port_b_swd = port_for(NEW_PORTS, SWD0);
    harness.world.set(vec![
        hand_port(OTHER_HW_ID),
        dut_port(port_b_swd, OTHER_HW_ID),
    ]);
    harness.manager.reconcile().await;
    harness.manager.settle().await;

    let assert_b_missing = |label: &str, error: DiscoveryError| {
        assert_eq!(
            error.kind,
            ErrorKind::ChannelAttributionAmbiguous,
            "{label}: {error:?}"
        );
        for needle in [OTHER_HW_ID, "serial:0", "matched no enumerated port"] {
            assert!(
                error.message.contains(needle),
                "{label}: expected {:?} to contain {:?}",
                error.message,
                needle
            );
        }
    };

    assert_eq!(
        settled_states(&harness).await,
        [
            ChannelState::Offline,
            ChannelState::Lent,
            ChannelState::Offline,
            ChannelState::Offline,
            ChannelState::Offline,
        ],
        "board A's unleased channels go offline while its held lease stays lent"
    );
    assert_eq!(harness.history(SERIAL0).await, b"board-a-serial0");
    assert_eq!(harness.history(SERIAL1).await, b"board-a-serial1");

    assert_b_missing(
        "list",
        harness
            .manager
            .list(None)
            .await
            .expect_err("list refuses another board's missing device"),
    );
    assert_b_missing(
        "read",
        harness
            .manager
            .read(None, "serial:0", ChannelTail::All)
            .await
            .expect_err("read refuses another board's missing device"),
    );
    assert_b_missing(
        "send",
        harness
            .manager
            .send(None, "serial:0", b"x", false)
            .await
            .expect_err("send refuses another board's missing device"),
    );
    assert_b_missing(
        "attach",
        harness
            .manager
            .attach(None, "serial:0", ChannelTail::All)
            .await
            .expect_err("attach refuses another board's missing device"),
    );
    assert_b_missing(
        "lend",
        harness
            .manager
            .lend(Owner::mint(), &lend_params(None, &["serial:0"], "tool-b"))
            .await
            .expect_err("new lend refuses another board's missing device"),
    );

    assert_eq!(
        harness.backends.device(port_b_swd).open_calls(),
        0,
        "board B's port was not opened"
    );
    for (&channel, &before) in BOUND_CHANNELS.iter().zip(&opens_before) {
        assert_eq!(
            harness.device(channel).open_calls(),
            before,
            "board A's {channel} port was not reopened"
        );
    }

    let released = harness
        .manager
        .release(lease_owner, &ChannelReleaseParams { lease: held.lease })
        .await
        .expect("held lease on board A releases while board B is ambiguous");
    assert_eq!(released.channels, vec![SERIAL1]);
    harness.manager.settle().await;
    assert!(
        all_offline(&*harness.manager.state.lock().await),
        "board A stays offline after releasing its lease"
    );
    assert_eq!(harness.history(SERIAL0).await, b"board-a-serial0");
    assert_eq!(harness.history(SERIAL1).await, b"board-a-serial1");
    assert_eq!(harness.backends.device(port_b_swd).open_calls(), 0);
    for (&channel, &before) in BOUND_CHANNELS.iter().zip(&opens_before) {
        assert_eq!(
            harness.device(channel).open_calls(),
            before,
            "board A's {channel} port stayed closed after release"
        );
    }
}

pub(super) async fn manager_two_declared_devices_absent_at_once_offlines_all_their_channels() {
    let harness = Harness::new("two-devices-absent");
    harness.descriptions.clear_fallback();
    harness.descriptions.set_cached(
        HW_ID,
        &format!("/dev/hand-manager-test-control-{HW_ID}"),
        DescribeResult {
            refused: Vec::new(),
            board: "hand_rp2354b".to_owned(),
            channels: vec![
                ChannelDeclaration {
                    channel: "serial:0".to_owned(),
                    transport: Transport::Uart,
                    endpoint: Endpoint::Usb {
                        device: EndpointDevice::Attached,
                        interface: 0,
                        vid: Some(TEST_BRIDGE_VID),
                        pid: Some(TEST_BRIDGE_PID),
                        serial: None,
                    },
                },
                ChannelDeclaration {
                    channel: "serial:1".to_owned(),
                    transport: Transport::Uart,
                    endpoint: Endpoint::Usb {
                        device: EndpointDevice::Attached,
                        interface: 0,
                        vid: Some(0x1234),
                        pid: Some(0x5678),
                        serial: None,
                    },
                },
                ChannelDeclaration {
                    channel: "swd:0".to_owned(),
                    transport: Transport::Uart,
                    endpoint: Endpoint::Usb {
                        device: EndpointDevice::Board,
                        interface: 6,
                        vid: None,
                        pid: None,
                        serial: None,
                    },
                },
            ],
        },
    );

    let dev_a = ch344(port_for(PORTS, SERIAL0), 0);
    let dev_b = SerialPortInfo {
        port_name: port_for(PORTS, SERIAL1).to_owned(),
        port_type: SerialPortType::UsbPort(UsbPortInfo {
            vid: 0x1234,
            pid: 0x5678,
            serial_number: Some("second-bridge".to_owned()),
            manufacturer: Some("Other".to_owned()),
            product: Some("Second".to_owned()),
            location: None,
            interface: Some(0),
        }),
    };
    let control = hand_port(HW_ID);
    let swd = dut_port(port_for(PORTS, SWD0), HW_ID);

    harness.world.set(vec![control.clone(), swd.clone()]);
    let unbound_err = harness
        .manager
        .list(None)
        .await
        .expect_err("two absent devices fail before binding");
    assert_eq!(unbound_err.kind, ErrorKind::ChannelAttributionAmbiguous);
    assert!(
        unbound_err.message.contains("serial:0"),
        "{}",
        unbound_err.message
    );
    assert!(
        unbound_err.message.contains("serial:1"),
        "{}",
        unbound_err.message
    );

    harness.world.set(vec![
        control.clone(),
        dev_a.clone(),
        dev_b.clone(),
        swd.clone(),
    ]);
    let initial = harness.manager.list(None).await.expect("both devices bind");
    assert_eq!(initial.channels.len(), 3);
    harness.device(SERIAL0).queue(b"a-before");
    harness.device(SERIAL1).queue(b"b-before");
    harness.device(SWD0).queue(b"swd-before");
    harness
        .settle_until("initial capture lands on all three", |state| {
            lifecycle_states(state) == [ChannelState::Capturing; 3]
                && history(state, SERIAL0) == b"a-before"
                && history(state, SERIAL1) == b"b-before"
                && history(state, SWD0) == b"swd-before"
        })
        .await;

    harness.world.set(vec![control, swd]);
    let listed = harness
        .manager
        .list(None)
        .await
        .expect("two absent devices after binding list without ambiguity");
    let listed_states: Vec<ChannelState> = listed.channels.iter().map(|row| row.state).collect();
    assert_eq!(
        listed_states,
        vec![
            ChannelState::Offline,
            ChannelState::Offline,
            ChannelState::Capturing,
        ]
    );
    assert_eq!(harness.history(SERIAL0).await, b"a-before");
    assert_eq!(harness.history(SERIAL1).await, b"b-before");

    harness.world.set(vec![
        hand_port(HW_ID),
        dev_a,
        dev_b,
        dut_port(port_for(PORTS, SWD0), HW_ID),
    ]);
    harness.manager.reconcile().await;
    harness
        .settle_until("all three resume capturing", |state| {
            lifecycle_states(state) == [ChannelState::Capturing; 3]
        })
        .await;
    harness.device(SERIAL0).queue(b"+a");
    harness.device(SERIAL1).queue(b"+b");
    harness
        .settle_until("post-recovery bytes append", |state| {
            history(state, SERIAL0) == b"a-before+a" && history(state, SERIAL1) == b"b-before+b"
        })
        .await;
}

/// A five-channel cached manifest on a board declaring `swd:0` alone keeps
/// `dut` equal to the manifest's `model` and merges `swd:0`'s alias and
/// settings; naming an alias of an undeclared channel fails as
/// `channel-not-found` naming the declared locators.
pub(super) async fn manifest_with_undeclared_channel_keeps_model_and_declared_entries() {
    let harness = Harness::new("manifest-undeclared-entry");
    harness.descriptions.clear_fallback();
    harness.descriptions.set_cached(
        HW_ID,
        &format!("/dev/hand-manager-test-control-{HW_ID}"),
        swd_only_description(),
    );
    harness.set_valid_package(
        HW_ID,
        concat!(
            r#"{"channel":"serial:0","alias":"burn"},"#,
            r#"{"channel":"serial:4","alias":"extra"},"#,
            r#"{"channel":"swd:0","alias":"console","baud_rate":9600}"#
        ),
    );
    harness.world.set(vec![
        hand_port(HW_ID),
        dut_port(port_for(PORTS, SWD0), HW_ID),
    ]);

    let listed = harness
        .manager
        .list(None)
        .await
        .expect("a valid five-channel manifest binds a swd:0-only board");
    assert_eq!(listed.channels.len(), 1);
    assert_eq!(listed.channels[0].dut, "front-lock");
    assert_eq!(listed.channels[0].channel, SWD0);
    assert_eq!(listed.channels[0].alias.as_deref(), Some("console"));
    harness
        .settle_until("swd:0 captures", |state| {
            lifecycle_states(state) == [ChannelState::Capturing]
        })
        .await;

    let resolved = {
        let state = harness.manager.state.lock().await;
        let lifecycle = state.binding.as_ref().expect("bound lifecycle");
        lifecycle
            .channels
            .get(&SWD0)
            .expect("swd:0 slot")
            .settings
            .serial
            .baud_rate
    };
    assert_eq!(resolved, 9600);

    assert_eq!(
        harness
            .manager
            .write(SWD0, b"ok")
            .await
            .expect("declared alias resolves"),
        2
    );

    let burn_err = harness
        .manager
        .read(None, "burn", ChannelTail::All)
        .await
        .expect_err("alias of undeclared serial:0 fails as channel-not-found");
    assert_eq!(burn_err.kind, ErrorKind::ChannelNotFound);
    assert!(burn_err.message.contains("swd:0"), "{}", burn_err.message);

    let extra_err = harness
        .manager
        .read(None, "extra", ChannelTail::All)
        .await
        .expect_err("alias of undeclared serial:4 fails as channel-not-found");
    assert_eq!(extra_err.kind, ErrorKind::ChannelNotFound);
    assert!(extra_err.message.contains("swd:0"), "{}", extra_err.message);
}

pub(super) async fn description_binds_and_lists_serial_4_beyond_five_channels() {
    let harness = Harness::new("desc-serial-4");
    harness.set_valid_package(
        HW_ID,
        r#"{"channel":"serial:0"},{"channel":"serial:4"},{"channel":"swd:0"}"#,
    );
    harness.descriptions.clear_fallback();
    harness.descriptions.set_cached(
        HW_ID,
        &format!("/dev/hand-manager-test-control-{HW_ID}"),
        DescribeResult {
            refused: Vec::new(),
            board: "future_board".to_owned(),
            channels: vec![
                ChannelDeclaration {
                    channel: "serial:0".to_owned(),
                    transport: Transport::Uart,
                    endpoint: Endpoint::Usb {
                        device: EndpointDevice::Attached,
                        interface: 0,
                        vid: Some(TEST_BRIDGE_VID),
                        pid: Some(TEST_BRIDGE_PID),
                        serial: None,
                    },
                },
                ChannelDeclaration {
                    channel: "serial:4".to_owned(),
                    transport: Transport::Uart,
                    endpoint: Endpoint::Usb {
                        device: EndpointDevice::Attached,
                        interface: 2,
                        vid: Some(TEST_BRIDGE_VID),
                        pid: Some(TEST_BRIDGE_PID),
                        serial: None,
                    },
                },
                ChannelDeclaration {
                    channel: "swd:0".to_owned(),
                    transport: Transport::Uart,
                    endpoint: Endpoint::Usb {
                        device: EndpointDevice::Board,
                        interface: 6,
                        vid: None,
                        pid: None,
                        serial: None,
                    },
                },
            ],
        },
    );
    harness.world.set(vec![
        hand_port(HW_ID),
        ch344(port_for(PORTS, SERIAL0), 0),
        ch344(port_for(PORTS, SERIAL2), 2),
        dut_port(port_for(PORTS, SWD0), HW_ID),
    ]);

    let listed = harness
        .manager
        .list(None)
        .await
        .expect("a board declaring serial:4 binds and lists it");
    let names: Vec<String> = listed
        .channels
        .iter()
        .map(|row| row.channel.to_string())
        .collect();
    assert_eq!(names, vec!["serial:0", "serial:4", "swd:0"]);
    harness
        .settle_until("all three declared channels capture", |state| {
            lifecycle_states(state) == [ChannelState::Capturing; 3]
        })
        .await;
    let serial4 = CanonicalChannel::new("serial", 4);
    let written = harness
        .manager
        .write(serial4, b"beyond-five")
        .await
        .expect("writes to serial:4 reach its bound port");
    assert_eq!(written, 11);
    assert_eq!(
        harness.device(SERIAL2).writes(),
        vec![b"beyond-five".to_vec()]
    );
}

/// When a declared external device disappears while the board remains, its
/// channels become offline with rings retained and swd:0 keeps its state;
/// capture resumes into the retained rings when the device returns.
pub(super) async fn declared_external_device_disappears_and_recovers_without_affecting_self() {
    let harness = Harness::new("ext-device-offline-recover");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"before");
    harness.device(SWD0).queue(b"swd");
    harness
        .settle_until("initial capture lands", |state| {
            history(state, SERIAL0) == b"before" && history(state, SWD0) == b"swd"
        })
        .await;

    harness.world.set(vec![
        hand_port(HW_ID),
        dut_port(port_for(PORTS, SWD0), HW_ID),
    ]);
    harness.manager.reconcile().await;
    harness
        .settle_until(
            "external channels offline while swd:0 stays capturing",
            |state| {
                lifecycle_states(state)
                    == [
                        ChannelState::Offline,
                        ChannelState::Offline,
                        ChannelState::Offline,
                        ChannelState::Offline,
                        ChannelState::Capturing,
                    ]
            },
        )
        .await;
    assert_eq!(
        harness.history(SERIAL0).await,
        b"before",
        "retained ring survives external device disappearance"
    );
    let rows = harness.rows().await;
    assert_eq!(
        rows.iter().map(|row| row.state).collect::<Vec<_>>(),
        vec![
            ChannelState::Offline,
            ChannelState::Offline,
            ChannelState::Offline,
            ChannelState::Offline,
            ChannelState::Capturing,
        ],
        "absent external device channels remain listable as offline while swd:0 stays capturing"
    );
    let read = harness
        .manager
        .read(None, "serial:0", ChannelTail::All)
        .await
        .expect("offline channel ring stays readable");
    assert_eq!(read.data.decode(), Some(b"before".to_vec()));
    assert_eq!(harness.history(SWD0).await, b"swd");

    harness.complete();
    harness.manager.reconcile().await;
    harness
        .settle_until("all channels resume capturing", all_capturing)
        .await;
    harness.device(SERIAL0).queue(b"after");
    harness
        .settle_until("post-recovery capture appends", |state| {
            history(state, SERIAL0) == b"beforeafter"
        })
        .await;
}

/// A board declaring only `swd:0` keeps `swd:0` capturing across stray
/// bridge additions, removals and partial bridge changes.
pub(super) async fn swd_only_board_keeps_capturing_across_stray_bridge_changes() {
    let harness = Harness::new("swd-only-stray-bridge");
    harness.descriptions.clear_fallback();
    harness.descriptions.set_cached(
        HW_ID,
        &format!("/dev/hand-manager-test-control-{HW_ID}"),
        swd_only_description(),
    );
    let base_ports = vec![hand_port(HW_ID), dut_port(port_for(PORTS, SWD0), HW_ID)];
    harness.world.set(base_ports.clone());
    let initial = harness
        .manager
        .list(None)
        .await
        .expect("swd-only board binds");
    assert_eq!(initial.channels.len(), 1);
    assert_eq!(initial.channels[0].channel, SWD0);
    harness
        .settle_until("swd:0 captures", |state| {
            states(state) == [ChannelState::Capturing]
        })
        .await;

    let mut with_stray = base_ports;
    with_stray.push(ch344(port_for(PORTS, SERIAL0), 0));
    harness.world.set(with_stray);
    harness.manager.reconcile().await;
    let rows = harness
        .manager
        .channels()
        .await
        .expect("stray bridge does not disturb swd:0");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].channel, SWD0);
    assert_eq!(rows[0].state, ChannelState::Capturing);
}

/// A channel command arriving before the description is known waits within
/// the package-fill bound and succeeds once the description arrives.
pub(super) async fn description_waits_within_bound_and_succeeds() {
    let harness = Harness::new("desc-waits-succeeds");
    harness.descriptions.clear_fallback();
    harness.descriptions.set_scripted(
        HW_ID,
        &format!("/dev/hand-manager-test-control-{HW_ID}"),
        DescriptionOutcome::Ok(five_channel_description()),
    );
    harness.complete();
    let list = harness
        .manager
        .list(None)
        .await
        .expect("the command waits and succeeds once the description arrives");
    assert_eq!(list.channels.len(), BOUND_CHANNELS.len());
    assert_eq!(harness.descriptions.request_count(), 1);
}

/// A board that never answers within the package-fill bound fails as
/// `channel-attribution-ambiguous`: the description could not be obtained, and
/// the user is sent to the connection and the board state.
pub(super) async fn description_never_answers_fails_as_ambiguous_naming_unknown() {
    let harness = Harness::new("desc-never-answers");
    harness.descriptions.clear_fallback();
    harness.descriptions.set_scripted(
        HW_ID,
        &format!("/dev/hand-manager-test-control-{HW_ID}"),
        DescriptionOutcome::Hang,
    );
    harness.complete();
    let error = harness
        .manager
        .list(None)
        .await
        .expect_err("a hanging description fails as ambiguous");
    assert_eq!(error.kind, ErrorKind::ChannelAttributionAmbiguous);
    assert_eq!(
        error.message,
        format!(
            "board {HW_ID} description could not be obtained: no board.describe answer within \
             {} ms; check the connection and the board state",
            u64::try_from(super::super::PACKAGE_WAIT.as_millis()).expect("the bound fits"),
        ),
    );
}

/// A board answering `unsupported-method` fails as
/// `channel-attribution-ambiguous` saying the firmware does not support channel
/// description and needs upgrading, keeping the board's own detail.
pub(super) async fn description_unsupported_method_fails_as_ambiguous_naming_upgrade() {
    let harness = Harness::new("desc-unsupported");
    harness.descriptions.clear_fallback();
    harness.descriptions.set_scripted(
        HW_ID,
        &format!("/dev/hand-manager-test-control-{HW_ID}"),
        DescriptionOutcome::Err(DescribeError::board(
            WireErrorKind::UnsupportedMethod,
            "unsupported-method: method: unsupported",
        )),
    );
    harness.complete();
    let error = harness
        .manager
        .list(None)
        .await
        .expect_err("unsupported-method fails as ambiguous");
    assert_eq!(error.kind, ErrorKind::ChannelAttributionAmbiguous);
    assert_eq!(
        error.message,
        format!(
            "board {HW_ID} firmware does not support channel description and needs upgrading: \
             unsupported-method: method: unsupported"
        ),
    );
}

/// Any other failure, or an answer that is not a description, fails as
/// `channel-attribution-ambiguous` saying the description could not be obtained
/// and sending the user to the connection and the board state, never presenting
/// it as evidence of old firmware.
pub(super) async fn description_other_failure_fails_as_ambiguous_naming_connection() {
    for (name, detail) in [
        ("desc-other-error", "control link I/O: broken"),
        (
            "desc-not-a-description",
            "board reply: board.describe: expected a map",
        ),
    ] {
        let harness = Harness::new(name);
        harness.descriptions.clear_fallback();
        harness.descriptions.set_scripted(
            HW_ID,
            &format!("/dev/hand-manager-test-control-{HW_ID}"),
            DescriptionOutcome::Err(DescribeError::transport(detail)),
        );
        harness.complete();
        let error = harness
            .manager
            .list(None)
            .await
            .expect_err("an unobtained description fails as ambiguous");
        assert_eq!(error.kind, ErrorKind::ChannelAttributionAmbiguous);
        assert_eq!(
            error.message,
            format!(
                "board {HW_ID} description could not be obtained: {detail}; check the \
                 connection and the board state"
            ),
            "{name}"
        );
    }
}

/// Two distinct online HAND boards short-circuit as
/// `channel-attribution-ambiguous` without sending any `board.describe`.
pub(super) async fn two_hand_boards_short_circuit_with_zero_describe_requests() {
    let harness = Harness::new("desc-two-boards");
    let mut ports = complete_ports(HW_ID);
    ports.push(hand_port(OTHER_HW_ID));
    harness.world.set(ports);

    let error = harness
        .manager
        .list(None)
        .await
        .expect_err("two HAND boards fail as ambiguous");
    assert_eq!(error.kind, ErrorKind::ChannelAttributionAmbiguous);
    assert_eq!(
        harness.descriptions.request_count(),
        0,
        "two boards must short-circuit before any board.describe request"
    );
}

/// A board that re-enumerates on another control port and describes a
/// different channel set binds only the newly declared channels with no
/// merged result stored across attempts.
pub(super) async fn changed_port_recomputes_declared_channels_without_merging() {
    let harness = Harness::new("desc-recompute-port-change");
    harness.descriptions.clear_fallback();
    let port_a = format!("/dev/hand-manager-test-control-{HW_ID}");
    let port_b = "/dev/hand-manager-test-control-replugged".to_owned();
    harness
        .descriptions
        .set_cached(HW_ID, &port_a, five_channel_description());
    harness.descriptions.set_scripted(
        HW_ID,
        &port_b,
        DescriptionOutcome::Ok(swd_only_description()),
    );

    harness.complete();
    let first = harness
        .manager
        .list(None)
        .await
        .expect("port A binds five channels");
    assert_eq!(first.channels.len(), 5);

    let ports_b = vec![
        SerialPortInfo {
            port_name: port_b.clone(),
            port_type: SerialPortType::UsbPort(UsbPortInfo {
                vid: HAND_VID,
                pid: HAND_PID,
                serial_number: Some(HW_ID.to_owned()),
                manufacturer: Some("Raspberry Pi".to_owned()),
                product: Some("HANDPoly".to_owned()),
                location: None,
                interface: Some(CONTROL_INTERFACE),
            }),
        },
        dut_port(port_for(PORTS, SWD0), HW_ID),
        ch344(port_for(PORTS, SERIAL0), 0),
    ];
    harness.world.set(ports_b);
    let second = harness
        .manager
        .list(None)
        .await
        .expect("port B re-queries and binds only swd:0");
    assert_eq!(second.channels.len(), 1);
    assert_eq!(second.channels[0].channel, SWD0);
    harness
        .settle_until("swd:0 captures on port B", |state| {
            states(state) == [ChannelState::Capturing]
        })
        .await;
    assert_eq!(harness.descriptions.request_count(), 1);
}

pub(super) async fn control_description_source_bounds_wait_on_real_control_backend() {
    let port = "/dev/hand-real-control-wait";

    let answering = Arc::new(Control::with(
        Arc::new(DelayedControlFactory {
            delay: Duration::from_millis(20),
            description: five_channel_description(),
            refusal: None,
        }),
        Arc::new(EmptyBench),
    ));
    let description =
        DescriptionSource::describe(answering.as_ref(), HW_ID, port, Duration::from_millis(500))
            .await
            .expect("a backend answering within the bound succeeds");
    assert_eq!(description, five_channel_description());
    assert_eq!(
        answering.cached_description(HW_ID, port),
        Some(five_channel_description()),
        "the real Control caches the answered description"
    );

    let stalling = Arc::new(Control::with(
        Arc::new(DelayedControlFactory {
            delay: Duration::from_millis(250),
            description: five_channel_description(),
            refusal: None,
        }),
        Arc::new(EmptyBench),
    ));
    let error =
        DescriptionSource::describe(stalling.as_ref(), HW_ID, port, Duration::from_millis(30))
            .await
            .expect_err("a backend exceeding the bound fails with the timeout detail");
    assert_eq!(error.kind, None, "a timeout is not a wire kind");
    assert_eq!(
        error.detail, "no board.describe answer within 30 ms",
        "unexpected timeout detail"
    );
    assert_eq!(
        stalling.cached_description(HW_ID, port),
        None,
        "a timed-out describe is not cached"
    );
}

/// The real Control adapter uses the wire error kind before it reduces the
/// error to text: `unsupported-method` keeps the upgrade classification, and
/// any other wire error or non-description answer keeps only its detail. No
/// failure is cached.
pub(super) async fn control_description_source_keeps_the_wire_kind_before_text() {
    let port = "/dev/hand-real-control-kind";
    let unsupported = Arc::new(Control::with(
        Arc::new(DelayedControlFactory {
            delay: Duration::ZERO,
            description: five_channel_description(),
            refusal: Some(DescribeError::board(
                WireErrorKind::UnsupportedMethod,
                "unsupported-method: method: unsupported",
            )),
        }),
        Arc::new(EmptyBench),
    ));
    let error =
        DescriptionSource::describe(unsupported.as_ref(), HW_ID, port, Duration::from_secs(1))
            .await
            .expect_err("unsupported-method fails the describe");
    assert_eq!(
        error.kind,
        Some(WireErrorKind::UnsupportedMethod),
        "{error:?}"
    );
    assert_eq!(error.detail, "unsupported-method: method: unsupported");
    assert_eq!(unsupported.cached_description(HW_ID, port), None);

    for refusal in [
        DescribeError::board(
            WireErrorKind::InvalidParams,
            "invalid-params: params: expected a map",
        ),
        DescribeError::transport(
            "board reply: board.describe: expected a map without unsupported-method",
        ),
        DescribeError::transport("control link I/O: broken"),
    ] {
        let control = Arc::new(Control::with(
            Arc::new(DelayedControlFactory {
                delay: Duration::ZERO,
                description: five_channel_description(),
                refusal: Some(refusal.clone()),
            }),
            Arc::new(EmptyBench),
        ));
        let error =
            DescriptionSource::describe(control.as_ref(), HW_ID, port, Duration::from_secs(1))
                .await
                .expect_err("the refusal fails the describe");
        assert_eq!(error.kind, refusal.kind, "{refusal:?}: {error:?}");
        assert_eq!(error.detail, refusal.detail, "{refusal:?}");
        assert_eq!(control.cached_description(HW_ID, port), None);
    }
}

/// A package's carriers member declares what was attached to the packaged
/// board, so a publish whose read-back agrees re-binds on the next attempt
/// with no restart, no replug and no new session, and publishing a document
/// without `carriers` restores the baseline.
pub(super) async fn a_published_overlay_binds_on_the_next_attempt_and_removal_restores_the_baseline(
) {
    let harness = Harness::new("overlay-publish");
    harness.bind().await;
    let bound: Vec<CanonicalChannel> = harness.rows().await.iter().map(|row| row.channel).collect();
    assert_eq!(bound, BOUND_CHANNELS, "the baseline binds alone");

    let mut ports = complete_ports(HW_ID);
    ports.push(carrier_port(
        "/dev/hand-manager-test-carrier-0",
        0,
        "alpha-01",
    ));
    harness.world.set(ports);
    harness.manager.reconcile().await;
    assert_eq!(
        harness.rows().await.len(),
        BOUND_CHANNELS.len(),
        "an undeclared device binds nothing"
    );

    harness.packages.set_document(
        HW_ID,
        &overlay_manifest(
            r#"{"channel":"serial:4","device":"attached","vid":4292,"pid":60000,"interface":0,"serial":"alpha-01"}"#,
        ),
    );
    harness.manager.reconcile().await;
    let bound: Vec<CanonicalChannel> = harness.rows().await.iter().map(|row| row.channel).collect();
    assert_eq!(
        bound,
        [SERIAL0, SERIAL1, SERIAL2, SERIAL3, SERIAL4, SWD0],
        "the next attempt binds the carrier's channel"
    );
    harness
        .settle_until("the carrier's channel captures", |state| {
            state.binding.as_ref().is_some_and(|lifecycle| {
                lifecycle
                    .channels
                    .get(&SERIAL4)
                    .is_some_and(|slot| slot.state == ChannelState::Capturing)
            })
        })
        .await;

    harness.packages.set_document(HW_ID, &overlay_manifest(""));
    harness.manager.reconcile().await;
    let bound: Vec<CanonicalChannel> = harness.rows().await.iter().map(|row| row.channel).collect();
    assert_eq!(
        bound, BOUND_CHANNELS,
        "the next attempt binds the baseline only"
    );
}

/// An overlay entry whose identity contradicts the board fails every command
/// as `config-invalid` naming the document, and a publish that stops doing
/// so re-binds on the next attempt.
pub(super) async fn an_overlay_that_contradicts_the_board_fails_as_config_invalid() {
    let harness = Harness::new("overlay-conflict");
    harness.bind().await;

    harness.packages.set_document(
        HW_ID,
        &overlay_manifest(
            r#"{"channel":"serial:0","device":"attached","vid":4292,"pid":60000,"interface":0}"#,
        ),
    );
    let error = harness
        .manager
        .channels()
        .await
        .expect_err("an overlay that re-points a baseline channel fails");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains("/product/plugin.pkg"),
        "the failure names the document: {error}"
    );
    assert!(error.message.contains("serial:0"), "{error}");
    assert_eq!(
        harness.rows().await.len(),
        BOUND_CHANNELS.len(),
        "the bound channels stay listed while every attempt fails"
    );

    harness.packages.set_document(HW_ID, &overlay_manifest(""));
    harness
        .manager
        .channels()
        .await
        .expect("the next attempt after a publish without carriers binds the baseline");
}

/// An entry that declares a flow control the board's firmware-driven uart
/// cannot carry leaves the channel commands answering with the built-in
/// defaults while the document-dependent commands fail as `config-invalid`,
/// and publishing an entry without the flow control re-binds on the next
/// attempt.
pub(super) async fn a_flow_control_the_firmware_uart_cannot_carry_binds_defaults_and_fails_the_document_commands(
) {
    let harness = Harness::new("flow-control-conflict");
    harness.bind().await;

    harness.set_valid_package(HW_ID, r#"{"channel":"swd:0","flow_control":"hardware"}"#);
    let rows = harness
        .manager
        .channels()
        .await
        .expect("a flow control the firmware uart cannot carry does not stop the listing");
    let bound: Vec<CanonicalChannel> = rows.iter().map(|row| row.channel).collect();
    assert_eq!(
        bound,
        BOUND_CHANNELS.to_vec(),
        "the board binds the built-in defaults and the listing answers"
    );
    assert_eq!(
        rows.first().map(|row| row.dut.clone()).as_deref(),
        Some(HW_ID),
        "the failing package no longer names the board as its model"
    );
    let error = harness
        .manager
        .lend(
            Owner::mint(),
            &lend_params(Some(HW_ID), &["swd:0"], "conflict-tool"),
        )
        .await
        .expect_err("a lease from a board whose package the bind refuses fails");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains("/product/plugin.pkg"),
        "the failure names the document: {error}"
    );
    assert!(error.message.contains("swd:0"), "{error}");
    assert!(error.message.contains("flow_control"), "{error}");

    harness.set_valid_package(HW_ID, r#"{"channel":"swd:0"}"#);
    harness
        .manager
        .channels()
        .await
        .expect("the next attempt after a publish without the flow control binds");
    harness
        .manager
        .lend(
            Owner::mint(),
            &lend_params(Some(HW_ID), &["swd:0"], "conflict-tool"),
        )
        .await
        .expect("the next attempt after a publish without the flow control lends");
}

/// The declared channels the setup judgment consumes: the bound board's
/// locators, each with the binding facts its declaration carries - the bridge
/// channels on an attached device, the DUT UART on the board's own device.
pub(super) async fn manager_declares_the_bound_channels_for_setup() {
    let harness = Harness::new("declared-for-setup");
    harness.bind().await;
    let declared = harness
        .manager
        .declared_channels(HW_ID)
        .await
        .expect("the bound board declares its channels");
    let by_channel: HashMap<CanonicalChannel, config::DeclaredChannel> =
        declared.into_iter().collect();
    assert_eq!(
        by_channel.len(),
        BOUND_CHANNELS.len(),
        "one entry per declared channel"
    );
    assert_eq!(
        by_channel.get(&SWD0).copied(),
        Some(config::DeclaredChannel {
            transport: ChannelTransport::Uart,
            firmware_driven: true,
            stream: None,
        }),
        "the DUT UART's endpoint is the board's own device"
    );
    for channel in [SERIAL0, SERIAL1, SERIAL2, SERIAL3] {
        assert_eq!(
            by_channel.get(&channel).copied(),
            Some(config::DeclaredChannel {
                transport: ChannelTransport::Uart,
                firmware_driven: false,
                stream: None,
            }),
            "{channel} rides an attached device"
        );
    }
    assert!(
        harness
            .manager
            .declared_channels("0000000000000000")
            .await
            .is_none(),
        "a board that is not enumerated declares nothing"
    );
}
