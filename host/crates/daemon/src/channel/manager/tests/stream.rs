use super::super::DeliveryItem;
use super::harness::{
    download_params, dut_port, hand_port, lend_params, port_for, states, Harness, PORTS, SWD0,
};
use crate::channel::config::DEFAULT_BAUD_RATE;
use crate::channel::manager::AttachmentInput;
use crate::channel::manager::Owner;
use crate::test_support::HW_ID;
use hand_contracts::{CanonicalChannel, ChannelState, ChannelTail, ChannelTransport, ErrorKind};
use hand_control_link::message::{
    ChannelDeclaration, DescribeResult, Endpoint, EndpointDevice, Transport, UartParity,
    UartSettings,
};

const UART0_NAME: &str = "uart:0";

fn repl0() -> CanonicalChannel {
    CanonicalChannel::new("repl", 0)
}

/// The board's own description after the REPL moved onto the control link:
/// `repl:0` on control stream 0 and `swd:0` on the board's USB interface 4.
fn repl_description() -> DescribeResult {
    DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![
            ChannelDeclaration {
                channel: "repl:0".to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Control { stream: 0 },
            },
            ChannelDeclaration {
                channel: "swd:0".to_owned(),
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
    }
}

async fn bind_repl_board(harness: &Harness) {
    harness.descriptions.clear_fallback();
    harness.descriptions.set_cached(
        HW_ID,
        &format!("/dev/hand-manager-test-control-{HW_ID}"),
        repl_description(),
    );
    harness.world.set(vec![
        hand_port(HW_ID),
        dut_port(port_for(PORTS, SWD0), HW_ID),
    ]);
    harness.manager.reconcile().await;
}

async fn settle_repl_capturing(harness: &Harness) {
    harness
        .settle_until("the repl channel captures", |state| {
            state.binding.as_ref().is_some_and(|lifecycle| {
                lifecycle
                    .channels
                    .get(&repl0())
                    .is_some_and(|slot| slot.state == ChannelState::Capturing)
            })
        })
        .await;
}

async fn settle_repl_ring(harness: &Harness, len: usize, what: &str) {
    harness
        .settle_until(what, |state| {
            state.binding.as_ref().is_some_and(|lifecycle| {
                lifecycle
                    .channels
                    .get(&repl0())
                    .is_some_and(|slot| slot.ring.len() == len)
            })
        })
        .await;
}

/// The board's `repl:0` binds like any control-endpoint channel but opens at
/// the transport's built-in defaults: the session sends no `stream.configure`
/// for it, at bind time or after, and the channel captures its stream.
pub(super) async fn a_repl_channel_binds_at_the_defaults_without_a_configure() {
    let harness = Harness::new("repl-channel-bind");
    bind_repl_board(&harness).await;
    settle_repl_capturing(&harness).await;

    assert_eq!(
        harness.streams.events(),
        ["stream-open"],
        "the stream opened and no configure was sent for the REPL"
    );
    assert!(
        harness.streams.configured().is_empty(),
        "the REPL opens at the built-in defaults"
    );
    let listed = harness.manager.list(None).await.expect("the rows");
    let row = listed
        .channels
        .iter()
        .find(|entry| entry.channel.to_string() == "repl:0")
        .expect("the repl channel is listed");
    assert_eq!(row.state, ChannelState::Capturing);
    assert_eq!(row.transport, ChannelTransport::Uart);
}

/// A send to `repl:0` while an exchange runs fails as `channel-lent` naming
/// the exchange, performs no write, and works again once the exchange ended.
pub(super) async fn a_send_during_an_exchange_is_lent_naming_the_exchange() {
    let harness = Harness::new("repl-exchange-send");
    bind_repl_board(&harness).await;
    settle_repl_capturing(&harness).await;

    harness.reservations.hold(HW_ID);
    let error = harness
        .manager
        .send(None, "repl:0", b"print(1)", false)
        .await
        .expect_err("the exchange holds the channel");
    assert_eq!(error.kind, ErrorKind::ChannelLent);
    assert!(error.message.contains("exchange"), "{error:?}");
    assert!(
        harness.streams.writes().is_empty(),
        "the refusal performed no worker write"
    );

    harness.reservations.release(HW_ID);
    harness
        .manager
        .send(None, "repl:0", b"print(1)", false)
        .await
        .expect("the send works once the exchange ended");
    assert_eq!(
        harness.streams.writes(),
        [(0, b"print(1)".to_vec())],
        "the released channel wrote the offered bytes"
    );
}

/// While an exchange runs on `repl:0`, attachment input is refused with one
/// `inputRefused` notice for the whole exchange, an attach during the exchange
/// succeeds and follows the capture, `channel ls` still reports the channel
/// `capturing` with no lease notified, and input works again once it ended.
pub(super) async fn an_exchange_refuses_input_once_and_never_leases() {
    let harness = Harness::new("repl-exchange-input");
    bind_repl_board(&harness).await;
    settle_repl_capturing(&harness).await;

    let mut attachment = harness
        .manager
        .attach(None, "repl:0", ChannelTail::Bytes(0))
        .await
        .expect("the attachment is accepted before the exchange");

    harness.reservations.hold(HW_ID);
    harness.streams.emit(0, b"one");
    settle_repl_ring(&harness, 3, "the exchange's first frame reaches the ring").await;

    let refused = harness
        .manager
        .input(HW_ID, repl0(), b"x", &attachment.delivery())
        .await
        .expect("the input answers");
    assert_eq!(refused, AttachmentInput::Refused);
    match attachment.try_recv().expect("the notice") {
        Some(DeliveryItem::Data(bytes)) => {
            assert_eq!(bytes, b"one".to_vec(), "the exchange's frame came first");
        }
        other => panic!("expected the live frame, got {other:?}"),
    }
    match attachment.try_recv().expect("the refusal notice") {
        Some(DeliveryItem::InputRefused) => {}
        other => panic!("expected the input refusal notice, got {other:?}"),
    }

    harness.streams.emit(0, b"mid");
    settle_repl_ring(&harness, 6, "the mid-exchange frame reaches the ring").await;
    match attachment
        .try_recv()
        .expect("the queue after the mid frame")
    {
        Some(DeliveryItem::Data(bytes)) => {
            assert_eq!(bytes, b"mid".to_vec(), "the live frame reached it too");
        }
        other => panic!("expected the live frame, got {other:?}"),
    }

    let refused_again = harness
        .manager
        .input(HW_ID, repl0(), b"y", &attachment.delivery())
        .await
        .expect("the input answers");
    assert_eq!(refused_again, AttachmentInput::Refused);
    assert!(
        attachment
            .try_recv()
            .expect("the queue after the second refusal")
            .is_none(),
        "the mid-exchange frame did not re-arm the latch: no second notice"
    );

    let mut late = harness
        .manager
        .attach(None, "repl:0", ChannelTail::All)
        .await
        .expect("the attach during the exchange succeeds");
    assert_eq!(
        late.replay(),
        b"onemid",
        "the attach delivers the requested replay"
    );
    harness.streams.emit(0, b"two");
    settle_repl_ring(&harness, 9, "the exchange's last frame reaches the ring").await;
    match late.recv().await.expect("the live frame") {
        DeliveryItem::Data(bytes) => {
            assert_eq!(
                bytes,
                b"two".to_vec(),
                "the late attachment follows the capture"
            );
        }
        other => panic!("expected the live exchange output, got {other:?}"),
    }
    match attachment
        .try_recv()
        .expect("the queue after the live frame")
    {
        Some(DeliveryItem::Data(bytes)) => {
            assert_eq!(bytes, b"two".to_vec(), "the live frame reached it too");
        }
        other => panic!("expected no lease, only the live frame, got {other:?}"),
    }
    assert!(
        attachment
            .try_recv()
            .expect("the queue after the held exchange")
            .is_none(),
        "exactly one refusal notice for the held exchange"
    );
    let listed = harness.manager.list(None).await.expect("the rows");
    let row = listed
        .channels
        .iter()
        .find(|entry| entry.channel.to_string() == "repl:0")
        .expect("the repl channel is listed");
    assert_eq!(
        row.state,
        ChannelState::Capturing,
        "the reservation is no lease"
    );

    harness.reservations.release(HW_ID);
    let written = harness
        .manager
        .input(HW_ID, repl0(), b"go", &attachment.delivery())
        .await
        .expect("the input answers");
    assert_eq!(written, AttachmentInput::Written);
    assert_eq!(
        harness.streams.writes(),
        [(0, b"go".to_vec())],
        "fresh input reaches the channel once the exchange ended"
    );

    harness.reservations.hold(HW_ID);
    let refused_fresh = harness
        .manager
        .input(HW_ID, repl0(), b"x", &attachment.delivery())
        .await
        .expect("the input answers");
    assert_eq!(refused_fresh, AttachmentInput::Refused);
    match attachment.try_recv().expect("the fresh exchange's notice") {
        Some(DeliveryItem::InputRefused) => {}
        other => panic!(
            "a fresh exchange's first refusal notifies even without a poll in between, \
             got {other:?}"
        ),
    }

    harness.reservations.release(HW_ID);
    let written_again = harness
        .manager
        .input(HW_ID, repl0(), b"go", &attachment.delivery())
        .await
        .expect("the input answers");
    assert_eq!(written_again, AttachmentInput::Written);
}

fn control_description() -> DescribeResult {
    DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![
            ChannelDeclaration {
                channel: UART0_NAME.to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Control { stream: 0 },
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
    }
}

async fn bind_control_board(harness: &Harness) {
    harness.descriptions.clear_fallback();
    harness.descriptions.set_cached(
        HW_ID,
        &format!("/dev/hand-manager-test-control-{HW_ID}"),
        control_description(),
    );
    harness.world.set(vec![
        hand_port(HW_ID),
        dut_port(port_for(PORTS, SWD0), HW_ID),
    ]);
    harness.manager.reconcile().await;
}

async fn settle_both_capturing(harness: &Harness) {
    harness
        .settle_until("both channels capture", |state| {
            states(state) == [ChannelState::Capturing, ChannelState::Capturing]
        })
        .await;
}

/// A control-endpoint channel binds without a port, is opened and configured at
/// bind, and the frames the session routes reach `read` and an attachment. The
/// row `channel ls` shows carries its transport; there is no endpoint in it.
pub(super) async fn a_control_channel_binds_and_captures_its_frames() {
    let harness = Harness::new("control-stream-bind");
    bind_control_board(&harness).await;
    settle_both_capturing(&harness).await;

    let listed = harness.manager.list(None).await.expect("the rows");
    assert_eq!(
        listed.channels.len(),
        2,
        "both declared channels are listed"
    );
    let row = listed
        .channels
        .iter()
        .find(|entry| entry.channel.to_string() == UART0_NAME)
        .expect("the control channel is listed");
    assert_eq!(row.transport, ChannelTransport::Uart);
    assert_eq!(row.state, ChannelState::Capturing);

    assert_eq!(
        harness.streams.events(),
        ["stream-open", "stream-configure"],
        "one open and one configure, in bind order"
    );
    assert_eq!(
        harness.streams.configured(),
        [(
            0,
            UartSettings {
                baud_rate: DEFAULT_BAUD_RATE,
                data_bits: 8,
                parity: UartParity::None,
                stop_bits: 1,
            }
        )],
        "the entry's serial settings are the coding applied"
    );

    harness.streams.emit(0, b"abc");
    harness
        .settle_until("the frame reaches the ring", |state| {
            state.binding.as_ref().is_some_and(|lifecycle| {
                let channel =
                    hand_contracts::CanonicalChannel::parse(UART0_NAME).expect("a canonical name");
                lifecycle
                    .channels
                    .get(&channel)
                    .is_some_and(|slot| slot.ring.len() == 3)
            })
        })
        .await;
    let read = harness
        .manager
        .read(None, UART0_NAME, ChannelTail::All)
        .await
        .expect("the frames are the channel's history");
    assert_eq!(
        read.data.decode().as_deref(),
        Some(b"abc".as_slice()),
        "the frame's bytes are exactly what the board sent"
    );

    let mut attachment = harness
        .manager
        .attach(None, UART0_NAME, ChannelTail::Bytes(0))
        .await
        .expect("the attachment is accepted");
    harness.streams.emit(0, b"def");
    harness
        .settle_until("the live frame is captured", |state| {
            let channel =
                hand_contracts::CanonicalChannel::parse(UART0_NAME).expect("a canonical name");
            state.binding.as_ref().is_some_and(|lifecycle| {
                lifecycle
                    .channels
                    .get(&channel)
                    .is_some_and(|slot| slot.ring.len() == 6)
            })
        })
        .await;
    let delivered = attachment.recv().await.expect("the live frame");
    match delivered {
        DeliveryItem::Data(bytes) => {
            assert_eq!(bytes, b"def".to_vec(), "the attachment receives the frame");
        }
        other => panic!("expected the frame as capture, got {other:?}"),
    }
}

/// `send` and attachment input write through `stream.write`, and `sent` is the
/// board's `accepted` count, not the byte count offered.
pub(super) async fn send_reports_the_boards_accepted_count() {
    let harness = Harness::new("control-stream-send");
    bind_control_board(&harness).await;
    settle_both_capturing(&harness).await;

    harness.streams.take(3);
    let result = harness
        .manager
        .send(None, UART0_NAME, b"abcdef", false)
        .await
        .expect("the send answers");
    assert_eq!(result.sent, 3, "the board's accepted count is reported");
    assert_eq!(
        harness.streams.writes(),
        [(0, b"abcdef".to_vec())],
        "the write carried the offered bytes"
    );

    let attachment = harness
        .manager
        .attach(None, UART0_NAME, ChannelTail::Bytes(0))
        .await
        .expect("the attachment is accepted");
    harness
        .manager
        .input(
            attachment.hw_id(),
            hand_contracts::CanonicalChannel::parse(UART0_NAME).expect("a canonical name"),
            b"xy",
            &attachment.delivery(),
        )
        .await
        .expect("the input is written");
    assert_eq!(
        harness.streams.writes(),
        [(0, b"abcdef".to_vec()), (0, b"xy".to_vec())],
        "attachment input goes through the stream too"
    );
}

/// A dropped control session offlines only the control-endpoint channels, and
/// the next session reopens their streams.
pub(super) async fn a_dropped_session_offlines_only_the_control_channels() {
    let harness = Harness::new("control-stream-drop");
    bind_control_board(&harness).await;
    settle_both_capturing(&harness).await;

    harness.streams.end_routes();
    harness
        .settle_until("only uart:0 goes offline", |state| {
            states(state) == [ChannelState::Capturing, ChannelState::Offline]
        })
        .await;
    let state = harness.manager.state.lock().await;
    let channel = hand_contracts::CanonicalChannel::parse(UART0_NAME).expect("a canonical name");
    let reason = state
        .binding
        .as_ref()
        .and_then(|lifecycle| lifecycle.channels.get(&channel))
        .and_then(|slot| slot.offline_reason.clone());
    drop(state);
    assert!(
        reason.is_some_and(|detail| detail.contains("ended")),
        "the offline detail names the session's end"
    );

    harness.streams.restore_session();
    harness.manager.reconcile().await;
    harness
        .settle_until("uart:0 captures again", |state| {
            states(state) == [ChannelState::Capturing, ChannelState::Capturing]
        })
        .await;
    assert_eq!(
        harness.streams.events(),
        [
            "stream-open",
            "stream-configure",
            "stream-open",
            "stream-configure"
        ],
        "the reopened stream is opened and configured again"
    );
}

/// A lease cannot take a control-endpoint channel: neither a direct group nor
/// an automatic download mode that selects a target naming the stream's channel
/// hands a port over, and both refuse as `config-invalid` naming the channel.
pub(super) async fn a_lease_cannot_take_a_control_channel() {
    let harness = Harness::new("control-stream-lease");
    harness.packages.set_document(
        HW_ID,
        r#"{"model":"front-lock","script":"actions.py","channels":[{"channel":"uart:0"}],"download":{"targets":[{"name":"app","channel":"uart:0","command":["prog","{port}","{baud_rate}","{image}"],"image":"app.bin"}]}}"#,
    );
    bind_control_board(&harness).await;
    settle_both_capturing(&harness).await;

    let error = harness
        .manager
        .lend(
            Owner::mint(),
            &lend_params(Some(HW_ID), &["uart:0"], "lease-tool"),
        )
        .await
        .expect_err("a direct group cannot take the control channel");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains("uart:0") && error.message.contains("no port to hand over"),
        "the refusal names the channel and its missing port: {error}"
    );

    let error = harness
        .manager
        .lend(
            Owner::mint(),
            &download_params(None, Some("app"), "hand download"),
        )
        .await
        .expect_err("an automatic download cannot take the control channel");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains("uart:0") && error.message.contains("no port to hand over"),
        "the refusal names the channel and its missing port: {error}"
    );
}

/// A `flow_control: hardware` entry on the control-endpoint UART fails the same
/// bind-time judgment as on a firmware-driven USB uart: the board binds its
/// defaults and the document commands refuse as `config-invalid`.
pub(super) async fn a_control_uart_refuses_flow_control_the_firmware_cannot_carry() {
    let harness = Harness::new("control-flow-control");
    bind_control_board(&harness).await;
    settle_both_capturing(&harness).await;

    harness.set_valid_package(HW_ID, r#"{"channel":"uart:0","flow_control":"hardware"}"#);
    harness.manager.reconcile().await;
    let rows = harness
        .manager
        .channels()
        .await
        .expect("the refused entry does not stop the listing");
    assert_eq!(rows.len(), 2, "the board binds its defaults");
    let error = harness
        .manager
        .lend(
            Owner::mint(),
            &lend_params(Some(HW_ID), &["uart:0"], "conflict-tool"),
        )
        .await
        .expect_err("a lease from a board whose entry the bind refuses fails");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains("uart:0") && error.message.contains("flow_control"),
        "the refusal names the channel and the flow control: {error}"
    );
}

/// A board whose session refuses the open takes only that channel offline; the
/// session and the other channels keep working.
pub(super) async fn a_refused_open_offlines_only_that_channel() {
    let harness = Harness::new("control-stream-refused-open");
    harness.streams.refuse_open("stream 0 is already open");
    bind_control_board(&harness).await;
    harness
        .settle_until("only uart:0 is offline", |state| {
            states(state) == [ChannelState::Capturing, ChannelState::Offline]
        })
        .await;
    assert_eq!(
        harness.streams.events(),
        ["stream-open"],
        "the refused open reached the board once"
    );
    let state = harness.manager.state.lock().await;
    let channel = hand_contracts::CanonicalChannel::parse(UART0_NAME).expect("a canonical name");
    let reason = state
        .binding
        .as_ref()
        .and_then(|lifecycle| lifecycle.channels.get(&channel))
        .and_then(|slot| slot.offline_reason.clone());
    drop(state);
    assert!(
        reason.is_some_and(|detail| detail.contains("cannot open")),
        "the offline detail names the refused open"
    );
}
