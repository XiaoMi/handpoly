use hand_contracts::{CanonicalChannel, ChannelEntry, ChannelList, ChannelState};
use hand_control_link::message::{
    ChannelDeclaration, DescribeResult, Endpoint, EndpointDevice, Transport,
};

use super::super::Owner;
use super::harness::{
    all_capturing, all_offline, dut_port, hand_port, lend_params, port_for, ports_on, Harness,
    NEW_PORTS, PORTS, SERIAL0, SERIAL1, SERIAL2, SERIAL3, SWD0,
};
use crate::test_support::HW_ID;

const SERIAL4: CanonicalChannel = CanonicalChannel::new("serial", 4);
const REPL0: CanonicalChannel = CanonicalChannel::new("repl", 0);

const OS_SPELLINGS: &[(CanonicalChannel, &str)] = &[
    (SERIAL0, "COM5"),
    (SERIAL1, "/dev/ttyUSB0"),
    (SERIAL2, "/dev/ttyACM1"),
    (SERIAL3, "/dev/cu.usbserial-0003"),
    (SWD0, "/dev/cu.usbmodem05B8FFD649769855"),
];

fn row_for(list: &ChannelList, channel: CanonicalChannel) -> &ChannelEntry {
    list.channels
        .iter()
        .find(|entry| entry.channel == channel)
        .expect("the channel is listed")
}

fn control_port_name() -> String {
    hand_port(HW_ID).port_name
}

fn mixed_control_description() -> DescribeResult {
    let mut description = super::harness::swd_only_description();
    description.channels = vec![
        ChannelDeclaration {
            channel: "repl:0".to_owned(),
            transport: Transport::Uart,
            endpoint: Endpoint::Control { stream: 0 },
        },
        ChannelDeclaration {
            channel: "serial:4".to_owned(),
            transport: Transport::Uart,
            endpoint: Endpoint::Control { stream: 1 },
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
    ];
    description
}

async fn settle_channels(
    harness: &Harness,
    what: &str,
    channels: &[CanonicalChannel],
    expected: ChannelState,
) {
    harness
        .settle_until(what, |state| {
            state.binding.as_ref().is_some_and(|lifecycle| {
                channels.iter().all(|channel| {
                    lifecycle
                        .channels
                        .get(channel)
                        .is_some_and(|slot| slot.state == expected)
                })
            })
        })
        .await;
}

/// A USB-carried row lists the exact OS serial port name USB attribution
/// resolved - `COM5`, `/dev/ttyUSB0`, `/dev/ttyACM1`, a `/dev/cu.*` name or the
/// board's own interface name - with no prefix, canonicalization or remapping
/// by port name.
pub(super) async fn usb_carried_rows_report_attributed_port_names_verbatim() {
    let harness = Harness::new("list-port-spellings");
    harness.world.set(ports_on(HW_ID, OS_SPELLINGS));
    harness.manager.reconcile().await;
    harness
        .settle_until("all five channels capture", all_capturing)
        .await;

    let list = harness.manager.list(None).await.expect("the list answers");
    assert_eq!(
        list.channels
            .iter()
            .map(|row| row.channel)
            .collect::<Vec<_>>(),
        [SERIAL0, SERIAL1, SERIAL2, SERIAL3, SWD0],
        "rows run in locator order"
    );
    for &(channel, name) in OS_SPELLINGS {
        let row = row_for(&list, channel);
        assert_eq!(row.state, ChannelState::Capturing, "case {channel}");
        assert_eq!(
            row.port.as_deref(),
            Some(name),
            "case {channel}: the attributed OS name is verbatim"
        );
    }

    let remapped = [
        (SERIAL0, "/dev/ttyUSB9"),
        (SERIAL1, "COM12"),
        (SERIAL2, "/dev/ttyACM2"),
        (SERIAL3, "/dev/cu.usbserial-0009"),
        (SWD0, "/dev/ttyACM8"),
    ];
    harness.world.set(ports_on(HW_ID, &remapped));
    let relisted = harness.manager.list(None).await.expect("the list answers");
    for &(channel, name) in &remapped {
        let row = row_for(&relisted, channel);
        assert_eq!(
            row.port.as_deref(),
            Some(name),
            "case remapped {channel}: locator still names the same channel and port follows attribution"
        );
    }
}

/// A `repl:0` or `serial:4` control-stream row lists `port == None` while
/// `capturing` and after its session drops and it goes `offline`, never the
/// board's control-link port name.
pub(super) async fn control_stream_rows_report_no_port_while_capturing_and_offline() {
    let harness = Harness::new("list-port-control-streams");
    harness.descriptions.clear_fallback();
    harness
        .descriptions
        .set_cached(HW_ID, &control_port_name(), mixed_control_description());
    let swd_name = port_for(PORTS, SWD0);
    harness
        .world
        .set(vec![hand_port(HW_ID), dut_port(swd_name, HW_ID)]);
    harness.manager.reconcile().await;
    settle_channels(
        &harness,
        "control-stream channels capture",
        &[REPL0, SERIAL4, SWD0],
        ChannelState::Capturing,
    )
    .await;

    let list = harness.manager.list(None).await.expect("the list answers");
    for channel in [REPL0, SERIAL4] {
        let row = row_for(&list, channel);
        assert_eq!(
            row.state,
            ChannelState::Capturing,
            "case capturing {channel}"
        );
        assert_eq!(
            row.port,
            None,
            "case capturing {channel}: never {control_port} or another channel's port",
            control_port = control_port_name()
        );
    }
    assert_eq!(
        row_for(&list, SWD0).port.as_deref(),
        Some(swd_name),
        "the USB-carried channel on the same board keeps its own port"
    );

    harness.streams.end_routes();
    settle_channels(
        &harness,
        "control-stream channels offline",
        &[REPL0, SERIAL4],
        ChannelState::Offline,
    )
    .await;
    let list = harness.manager.list(None).await.expect("the list answers");
    for channel in [REPL0, SERIAL4] {
        let row = row_for(&list, channel);
        assert_eq!(row.state, ChannelState::Offline, "case offline {channel}");
        assert_eq!(row.port, None, "case offline {channel}: still no port");
    }
}

/// A `lent` row lists exactly the port `lend` returned and keeps listing it
/// when enumeration reports another name or no port for that channel while the
/// lease is active.
pub(super) async fn a_lent_row_keeps_the_leased_port_across_enumeration_changes() {
    let harness = Harness::new("list-port-lent");
    harness.bind().await;
    let lease = harness
        .manager
        .lend(
            Owner::mint(),
            &lend_params(None, &["serial:0"], "port-tool"),
        )
        .await
        .expect("the lease is granted");
    let leased_port = lease
        .channels
        .iter()
        .find(|entry| entry.channel == SERIAL0)
        .expect("serial:0 is lent")
        .port
        .clone();

    let list = harness.manager.list(None).await.expect("the list answers");
    let row = row_for(&list, SERIAL0);
    assert_eq!(row.state, ChannelState::Lent);
    assert_eq!(row.port.as_deref(), Some(leased_port.as_str()));
    assert_eq!(
        (row.tx_bytes_per_sec, row.rx_bytes_per_sec),
        (None, None),
        "a lent row reports no throughput"
    );

    harness.world.set(ports_on(HW_ID, NEW_PORTS));
    let remapped = harness.manager.list(None).await.expect("the list answers");
    assert_eq!(
        row_for(&remapped, SERIAL0).port.as_deref(),
        Some(leased_port.as_str()),
        "enumeration reporting another name does not change a lent row's port"
    );

    let without_serial0 = ports_on(HW_ID, PORTS)
        .into_iter()
        .filter(|port| port.port_name != port_for(PORTS, SERIAL0))
        .collect();
    harness.world.set(without_serial0);
    let absent = harness.manager.list(None).await.expect("the list answers");
    let row = row_for(&absent, SERIAL0);
    assert_eq!(row.state, ChannelState::Lent);
    assert_eq!(
        row.port.as_deref(),
        Some(leased_port.as_str()),
        "enumeration reporting no port for the channel does not change a lent row's port"
    );
}

/// A row `offline` because its open failed, or because its board is
/// temporarily absent while the daemon retains the binding, keeps the last OS
/// port name the daemon assigned to it.
pub(super) async fn an_offline_row_with_an_assigned_port_keeps_it() {
    let harness = Harness::new("list-port-open-failure");
    harness.device(SERIAL1).fail_open("the port is occupied");
    harness.complete();
    harness.manager.reconcile().await;
    harness.settle_offline(SERIAL1).await;

    let list = harness.manager.list(None).await.expect("the list answers");
    let row = row_for(&list, SERIAL1);
    assert_eq!(row.state, ChannelState::Offline);
    assert_eq!(
        row.port.as_deref(),
        Some(port_for(PORTS, SERIAL1)),
        "an open failure keeps the assigned port"
    );

    harness.world.set(Vec::new());
    harness.manager.reconcile().await;
    harness
        .settle_until("the vanished board is offline", all_offline)
        .await;
    let list = harness.manager.list(None).await.expect("the list answers");
    for &(channel, port) in PORTS {
        let row = row_for(&list, channel);
        assert_eq!(row.state, ChannelState::Offline);
        assert_eq!(
            row.port.as_deref(),
            Some(port),
            "case vanished board {channel}: the retained binding keeps the last assigned port"
        );
    }
}

/// A row `offline` because the online board reports its interface missing
/// lists `None` even though the slot previously captured on a port.
pub(super) async fn a_missing_interface_offline_row_reports_no_port() {
    let harness = Harness::new("list-port-interface-missing");
    harness.bind().await;
    let remaining = ports_on(HW_ID, PORTS)
        .into_iter()
        .filter(|port| port.port_name != port_for(PORTS, SERIAL0))
        .collect();
    harness.world.set(remaining);
    harness.manager.reconcile().await;
    harness.settle_offline(SERIAL0).await;

    let list = harness.manager.list(None).await.expect("the list answers");
    let row = row_for(&list, SERIAL0);
    assert_eq!(row.state, ChannelState::Offline);
    assert_eq!(
        row.port, None,
        "a missing interface on an online board clears the port"
    );
    assert_eq!(
        row_for(&list, SERIAL2).state,
        ChannelState::Capturing,
        "the board itself is still online and capturing"
    );
}
