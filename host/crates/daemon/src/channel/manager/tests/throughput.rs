use std::time::Instant;

use super::super::{Channel, Owner, State};
use super::harness::{
    all_capturing, dut_port, hand_port, history, lend_params, port_for, release_params, Harness,
    PORTS, SERIAL0, SERIAL1, SERIAL2, SWD0,
};
use crate::test_support::{case_local, HW_ID};
use hand_contracts::ChannelState::{Capturing, Lent, Offline};
use hand_contracts::{CanonicalChannel, ChannelEntry, ChannelState, ChannelTail};
use hand_control_link::message::{
    ChannelDeclaration, DescribeResult, Endpoint, EndpointDevice, Transport,
};

fn row_for(entries: &[ChannelEntry], channel: CanonicalChannel) -> &ChannelEntry {
    entries
        .iter()
        .find(|entry| entry.channel == channel)
        .expect("the channel is listed")
}

fn channel_slot(state: &State, channel: CanonicalChannel) -> Option<&Channel> {
    state.binding.as_ref()?.channels.get(&channel)
}

async fn assert_rates(
    harness: &Harness,
    channel: CanonicalChannel,
    state: ChannelState,
    rates: (Option<u64>, Option<u64>),
) {
    let listed = harness.manager.list(None).await.expect("the list answers");
    let row = row_for(&listed.channels, channel);
    assert_eq!(row.state, state);
    assert_eq!((row.rx_bytes_per_sec, row.tx_bytes_per_sec), rates);
}

async fn send_ok(harness: &Harness, channel: &str, bytes: &[u8]) {
    harness
        .manager
        .send(None, channel, bytes, false)
        .await
        .expect("the write succeeds");
}

async fn send_fails(harness: &Harness, channel: &str, bytes: &[u8]) {
    harness
        .manager
        .send(None, channel, bytes, false)
        .await
        .expect_err("the write fails");
}

async fn settle_state(harness: &Harness, channel: CanonicalChannel, expected: ChannelState) {
    harness
        .settle_until(&format!("{channel:?} settles as {expected:?}"), |state| {
            channel_slot(state, channel).is_some_and(|slot| slot.state == expected)
        })
        .await;
}

async fn count_serial_session(harness: &Harness) {
    harness.device(SERIAL0).queue(&[b'x'; 30]);
    harness
        .settle_until("the session's RX bytes are captured", |state| {
            history(state, SERIAL0) == [b'x'; 30]
        })
        .await;
    send_ok(harness, "serial:0", b"123456").await;
}

async fn session_reset_counts_only_new_session(lend: bool) {
    let name = if lend {
        "throughput-lend-cycle"
    } else {
        "throughput-offline-cycle"
    };
    let harness = Harness::new(name);
    harness.bind().await;
    count_serial_session(&harness).await;
    assert_rates(&harness, SERIAL0, Capturing, (Some(10), Some(2))).await;

    let mut lease = None;
    if lend {
        let owner = Owner::mint();
        let lent = harness
            .manager
            .lend(owner, &lend_params(None, &["serial:0"], "tool"))
            .await
            .expect("the lend commits");
        lease = Some((owner, lent.lease));
        assert_rates(&harness, SERIAL0, Lent, (None, None)).await;
    } else {
        harness
            .device(SERIAL0)
            .queue_error("the cable was unplugged");
        harness.settle_offline(SERIAL0).await;
        assert_rates(&harness, SERIAL0, Offline, (None, None)).await;
    }

    match &lease {
        Some((owner, token)) => {
            harness
                .manager
                .release(*owner, &release_params(token))
                .await
                .expect("the release succeeds");
            settle_state(&harness, SERIAL0, Capturing).await;
        }
        None => {
            harness.manager.reconcile().await;
            harness
                .settle_until("serial:0 reopens and captures", all_capturing)
                .await;
        }
    }
    assert_rates(&harness, SERIAL0, Capturing, (Some(0), Some(0))).await;

    if lend {
        send_ok(&harness, "serial:0", b"abc").await;
        assert_rates(&harness, SERIAL0, Capturing, (Some(0), Some(1))).await;
    }
}

fn uart0() -> CanonicalChannel {
    CanonicalChannel::new("uart", 0)
}

async fn bind_uart_stream_board(harness: &Harness, include_swd: bool) {
    let mut channels = vec![ChannelDeclaration {
        channel: "uart:0".to_owned(),
        transport: Transport::Uart,
        endpoint: Endpoint::Control { stream: 0 },
    }];
    let mut ports = vec![hand_port(HW_ID)];
    if include_swd {
        channels.push(ChannelDeclaration {
            channel: "swd:0".to_owned(),
            transport: Transport::Uart,
            endpoint: Endpoint::Usb {
                device: EndpointDevice::Board,
                interface: 4,
                vid: None,
                pid: None,
                serial: None,
            },
        });
        ports.push(dut_port(port_for(PORTS, SWD0), HW_ID));
    }
    harness.descriptions.clear_fallback();
    harness.descriptions.set_cached(
        HW_ID,
        &format!("/dev/hand-manager-test-control-{HW_ID}"),
        DescribeResult {
            refused: Vec::new(),
            board: "hand_rp2354b".to_owned(),
            channels,
        },
    );
    harness.world.set(ports);
    harness.manager.reconcile().await;
}

async fn uart_generation(harness: &Harness) -> u64 {
    let state = harness.manager.state.lock().await;
    state.binding.as_ref().expect("a binding").channels[&uart0()].generation
}

async fn writes_count_and_failed_writes_count_nothing() {
    let harness = Harness::new("throughput-write-counts");
    harness.bind().await;

    let sent = harness
        .manager
        .send(None, "serial:0", b"AT", true)
        .await
        .expect("the text send succeeds");
    assert_eq!(sent.sent, 3, "the line ending is written too");
    let attachment = harness
        .manager
        .attach(None, "serial:0", ChannelTail::Bytes(0))
        .await
        .expect("attach succeeds");
    harness
        .manager
        .input(HW_ID, SERIAL0, b"123456", &attachment.delivery())
        .await
        .expect("the input is written");
    assert_rates(&harness, SERIAL0, Capturing, (Some(0), Some(3))).await;

    harness
        .device(SERIAL0)
        .fail_write("the port rejected the write");
    send_fails(&harness, "serial:0", b"xxxxxxxxxxxx").await;
    harness.settle_offline(SERIAL0).await;

    let harness = Harness::new("throughput-stream-write-counts");
    bind_uart_stream_board(&harness, true).await;
    settle_state(&harness, uart0(), Capturing).await;

    harness.streams.take(4);
    send_ok(&harness, "uart:0", b"123456789").await;
    assert_rates(&harness, uart0(), Capturing, (Some(0), Some(4 / 3))).await;

    harness.streams.refuse_write("the board refused the write");
    send_fails(&harness, "uart:0", b"xxxxxxxxxxxx").await;
    assert_rates(&harness, uart0(), Capturing, (Some(0), Some(4 / 3))).await;

    let fresh = Harness::new("throughput-fresh-failed-write");
    bind_uart_stream_board(&fresh, false).await;
    settle_state(&fresh, uart0(), Capturing).await;
    fresh.streams.refuse_write("the board refused the write");
    send_fails(&fresh, "uart:0", b"123456789").await;
    assert_rates(&fresh, uart0(), Capturing, (Some(0), Some(0))).await;
}

/// Capturing rows report throughput rates, and lent and offline rows report none.
#[tokio::test]
async fn channel_throughput_list_reports_rates_and_none_for_other_states() {
    case_local("list rates by state", async {
        let harness = Harness::new("throughput-list-rates");
        harness.bind().await;
        harness.device(SERIAL0).queue(&[b'x'; 30]);
        harness
            .settle_until("thirty RX bytes are captured", |state| {
                history(state, SERIAL0) == [b'x'; 30]
            })
            .await;
        send_ok(&harness, "serial:0", b"123456789").await;

        harness
            .manager
            .lend(Owner::mint(), &lend_params(None, &["serial:1"], "tool"))
            .await
            .expect("serial:1 is lent");
        harness.device(SERIAL2).queue_error("serial:2 disconnected");
        harness.settle_offline(SERIAL2).await;

        assert_rates(&harness, SERIAL0, Capturing, (Some(10), Some(3))).await;
        assert_rates(&harness, SERIAL1, Lent, (None, None)).await;
        assert_rates(&harness, SERIAL2, Offline, (None, None)).await;
    })
    .await;
}

/// Successful serial and stream writes count what was written, failed writes
/// count nothing, and a session's bytes never cross a lend or offline interval.
#[tokio::test]
async fn channel_throughput_counts_successful_writes_and_clears_between_sessions() {
    case_local(
        "successful writes count, failed do not",
        writes_count_and_failed_writes_count_nothing(),
    )
    .await;
    case_local(
        "lend and recovery count only the new session",
        session_reset_counts_only_new_session(true),
    )
    .await;
    case_local(
        "offline and recovery count only the new session",
        session_reset_counts_only_new_session(false),
    )
    .await;
}

/// Stream windows start empty on a new open attempt and route writes count only
/// for a capturing, current slot.
#[tokio::test]
async fn channel_throughput_stream_reopen_and_route_writes() {
    case_local("in-place reopen clears windows", async {
        let harness = Harness::new("throughput-in-place-reopen");
        bind_uart_stream_board(&harness, true).await;
        settle_state(&harness, uart0(), Capturing).await;

        harness.streams.emit(0, &[b'a'; 30]);
        harness
            .settle_until("thirty stream bytes captured", |state| {
                history(state, uart0()) == [b'a'; 30]
            })
            .await;
        assert_rates(&harness, uart0(), Capturing, (Some(10), Some(0))).await;

        let old_generation = uart_generation(&harness).await;
        harness.streams.restore_session();
        {
            let state = harness.manager.state.lock().await;
            assert_eq!(
                channel_slot(&state, uart0()).expect("bound").state,
                Capturing
            );
        }

        harness.manager.reconcile().await;
        harness
            .settle_until("the new stream open attempt settled in place", |state| {
                channel_slot(state, uart0()).is_some_and(|slot| {
                    slot.state == Capturing
                        && slot.generation != old_generation
                        && !slot.pending_open
                })
            })
            .await;
        assert_ne!(uart_generation(&harness).await, old_generation);
        assert_rates(&harness, uart0(), Capturing, (Some(0), Some(0))).await;

        harness.streams.emit(0, b"abcdefghi");
        harness
            .settle_until("nine new session bytes captured", |state| {
                history(state, uart0()).ends_with(b"abcdefghi")
                    && history(state, uart0()).len() == 39
            })
            .await;
        assert_rates(&harness, uart0(), Capturing, (Some(3), Some(0))).await;
    })
    .await;

    case_local("frames between failed opens count nothing", async {
        let harness = Harness::new("throughput-between-open-attempts");
        harness.streams.refuse_open("stream open refused");
        bind_uart_stream_board(&harness, true).await;
        harness.settle_offline(uart0()).await;

        harness.streams.emit(0, &[b'z'; 30]);
        harness
            .settle_until("the early frame reached the channel buffer", |state| {
                history(state, uart0()) == [b'z'; 30]
            })
            .await;
        assert_rates(&harness, uart0(), Offline, (None, None)).await;

        harness.streams.allow_open();
        harness.manager.settle().await;
        harness.manager.reconcile().await;
        settle_state(&harness, uart0(), Capturing).await;

        assert_eq!(harness.history(uart0()).await.len(), 30);
        assert_rates(&harness, uart0(), Capturing, (Some(0), Some(0))).await;
    })
    .await;

    case_local("route writes obey the session predicate", async {
        let harness = Harness::new("throughput-route-written");
        bind_uart_stream_board(&harness, true).await;
        settle_state(&harness, uart0(), Capturing).await;

        harness.streams.report_written(0, 15);
        harness
            .settle_until("reported exchange write reached the TX window", |state| {
                channel_slot(state, uart0())
                    .is_some_and(|slot| slot.tx_window.bytes(Instant::now()) == 15)
            })
            .await;
        assert_rates(&harness, uart0(), Capturing, (Some(0), Some(15 / 3))).await;

        let stale_route = harness.streams.bound_route(0);
        let old_generation = uart_generation(&harness).await;
        harness.streams.restore_session();
        harness.manager.reconcile().await;
        harness
            .settle_until("a newer open attempt is capturing", |state| {
                channel_slot(state, uart0()).is_some_and(|slot| {
                    slot.state == Capturing && slot.generation != old_generation
                })
            })
            .await;

        stale_route.written(90, Instant::now());
        harness.manager.settle().await;
        {
            let state = harness.manager.state.lock().await;
            let slot = channel_slot(&state, uart0()).expect("uart:0 is bound");
            assert_eq!(
                slot.tx_window.bytes(Instant::now()),
                0,
                "a write reported from an older generation's route counts nothing"
            );
        }

        let current_route = harness.streams.bound_route(0);
        for state_value in [Offline, Lent] {
            {
                let mut state = harness.manager.state.lock().await;
                state
                    .binding
                    .as_mut()
                    .expect("a binding")
                    .channels
                    .get_mut(&uart0())
                    .expect("uart:0 is bound")
                    .state = state_value;
            }
            current_route.written(90, Instant::now());
            harness.manager.settle().await;
            let state = harness.manager.state.lock().await;
            let slot = channel_slot(&state, uart0()).expect("uart:0 is bound");
            assert_eq!(slot.state, state_value);
            assert_eq!(
                slot.tx_window.bytes(Instant::now()),
                0,
                "a write reported while {state_value:?} counts nothing"
            );
        }
    })
    .await;
}
