use super::harness::{
    all_offline, history, Harness, BOUND_CHANNELS, SERIAL0, SERIAL1, SERIAL2, SWD0,
};
use crate::test_support::HW_ID;
use hand_contracts::{ChannelState, ChannelTail, ChannelTransport, ErrorKind};

/// List and read resolve the DUT `hw_id` and the channel alias; the displayed
/// model is never a selector.
pub(super) async fn list_and_read_resolve_dut_and_channel_aliases() {
    let harness = Harness::new("list-read");
    harness.set_valid_package(
        HW_ID,
        r#"{"alias":"burn","channel":"serial:0"},{"alias":"console","channel":"swd:0"}"#,
    );

    assert!(harness
        .manager
        .list(None)
        .await
        .expect("an empty list")
        .channels
        .is_empty());
    let error = harness
        .manager
        .list(Some(HW_ID))
        .await
        .expect_err("no board is bound");
    assert_eq!(error.kind, ErrorKind::ChannelNotFound);

    harness.bind().await;
    let list = harness.manager.list(None).await.expect("a list");
    assert_eq!(list.channels.len(), BOUND_CHANNELS.len());
    assert_eq!(
        list.channels
            .iter()
            .map(|entry| entry.channel)
            .collect::<Vec<_>>(),
        BOUND_CHANNELS
    );
    assert_eq!(list.channels[0].dut, "front-lock");
    assert_eq!(list.channels[0].alias.as_deref(), Some("burn"));
    assert_eq!(list.channels[0].transport, ChannelTransport::Uart);
    assert_eq!(list.channels[0].state, ChannelState::Capturing);
    assert_eq!(list.channels[1].alias, None);
    assert_eq!(
        harness.manager.list(Some(HW_ID)).await.expect("by hw_id"),
        list
    );
    let error = harness
        .manager
        .list(Some("front-lock"))
        .await
        .expect_err("the displayed model is not a selector");
    assert_eq!(error.kind, ErrorKind::ChannelNotFound);
    let error = harness
        .manager
        .list(Some("other-lock"))
        .await
        .expect_err("a different DUT");
    assert_eq!(error.kind, ErrorKind::ChannelNotFound);

    harness.device(SERIAL0).queue(b"hello");
    harness
        .settle_until("the bytes are captured", |state| {
            history(state, SERIAL0) == b"hello"
        })
        .await;
    let read = harness
        .manager
        .read(None, "burn", ChannelTail::Bytes(2))
        .await
        .expect("read by alias");
    assert_eq!(read.dut, "front-lock");
    assert_eq!(read.channel, SERIAL0);
    assert_eq!(read.data.decode(), Some(b"lo".to_vec()));
    assert_eq!(
        harness
            .manager
            .read(None, "serial:0", ChannelTail::All)
            .await
            .expect("read all")
            .data
            .decode(),
        Some(b"hello".to_vec())
    );
    assert_eq!(
        harness
            .manager
            .read(None, "burn", ChannelTail::Bytes(0))
            .await
            .expect("an empty tail")
            .data
            .decode(),
        Some(Vec::new())
    );
    let read = harness
        .manager
        .read(None, "console", ChannelTail::All)
        .await
        .expect("read the DUT serial channel by alias");
    assert_eq!(read.channel, SWD0);

    harness.world.set(Vec::new());
    harness.manager.reconcile().await;
    harness
        .settle_until("the board is offline", all_offline)
        .await;
    assert_eq!(
        harness
            .manager
            .read(None, "burn", ChannelTail::All)
            .await
            .expect("offline history")
            .data
            .decode(),
        Some(b"hello".to_vec())
    );

    let error = harness
        .manager
        .read(None, "nope", ChannelTail::All)
        .await
        .expect_err("an unknown channel");
    assert_eq!(error.kind, ErrorKind::ChannelNotFound);
    let error = harness
        .manager
        .read(Some("other-lock"), "burn", ChannelTail::All)
        .await
        .expect_err("a different DUT");
    assert_eq!(error.kind, ErrorKind::ChannelNotFound);
}

/// Send appends each channel's configured line ending and counts the bytes.
pub(super) async fn send_applies_configured_line_endings() {
    let harness = Harness::new("send-line-endings");
    harness.set_valid_package(
        HW_ID,
        r#"{"alias":"burn","channel":"serial:0","line_ending":"\r\n"},{"channel":"serial:1","line_ending":""}"#,
    );
    harness.bind().await;

    let sent = harness
        .manager
        .send(None, "burn", b"AT", true)
        .await
        .expect("a text send");
    assert_eq!(sent.dut, "front-lock");
    assert_eq!(sent.channel, SERIAL0);
    assert_eq!(sent.sent, 4);
    assert_eq!(harness.device(SERIAL0).writes(), vec![b"AT\r\n".to_vec()]);

    let sent = harness
        .manager
        .send(Some(HW_ID), "serial:1", b"\x01\x03", false)
        .await
        .expect("a raw send");
    assert_eq!(sent.channel, SERIAL1);
    assert_eq!(sent.sent, 2);
    assert_eq!(harness.device(SERIAL1).writes(), vec![b"\x01\x03".to_vec()]);

    let sent = harness
        .manager
        .send(None, "serial:2", b"AT", true)
        .await
        .expect("the default line ending");
    assert_eq!(sent.sent, 3);
    assert_eq!(harness.device(SERIAL2).writes(), vec![b"AT\n".to_vec()]);
}

/// Command failures are reported before any worker write is attempted.
pub(super) async fn send_reports_not_found_and_offline_without_io() {
    let harness = Harness::new("send-errors");
    harness.set_valid_package(HW_ID, r#"{"alias":"burn","channel":"serial:0"}"#);
    harness.bind().await;

    for name in ["nope", "serial:9"] {
        let error = harness
            .manager
            .send(None, name, b"x", true)
            .await
            .expect_err("an unknown channel");
        assert_eq!(error.kind, ErrorKind::ChannelNotFound);
    }
    assert!(
        harness.device(SERIAL0).writes().is_empty(),
        "resolution failures perform no write"
    );
    let error = harness
        .manager
        .send(Some("other-lock"), "burn", b"x", true)
        .await
        .expect_err("a different DUT");
    assert_eq!(error.kind, ErrorKind::ChannelNotFound);

    harness.world.set(Vec::new());
    harness.manager.reconcile().await;
    harness
        .settle_until("the board is offline", all_offline)
        .await;
    let error = harness
        .manager
        .send(None, "burn", b"x", true)
        .await
        .expect_err("an offline send");
    assert_eq!(error.kind, ErrorKind::ChannelOffline);
    assert!(
        harness.device(SERIAL0).writes().is_empty(),
        "an offline send queues no write"
    );
}

/// The manager satisfies the serve loop's channel boundary.
pub(super) async fn manager_serves_the_channel_service_contract() {
    let harness = Harness::new("service-contract");
    harness.set_valid_package(HW_ID, r#"{"alias":"burn","channel":"serial:0"}"#);
    harness.bind().await;
    harness.device(SERIAL0).queue(b"hi");
    harness
        .settle_until("the bytes are captured", |state| {
            history(state, SERIAL0) == b"hi"
        })
        .await;

    let service: &dyn crate::server::ChannelService = harness.manager.as_ref();
    let list = service.list(None).await.expect("a list");
    assert_eq!(list.channels.len(), BOUND_CHANNELS.len());
    assert_eq!(list.channels[0].alias.as_deref(), Some("burn"));
    let read = service
        .read(Some(HW_ID), "burn", ChannelTail::All)
        .await
        .expect("a read");
    assert_eq!(read.channel, SERIAL0);
    assert_eq!(read.data.decode(), Some(b"hi".to_vec()));
    let sent = service
        .send(None, "burn", b"AT".to_vec(), true)
        .await
        .expect("a send");
    assert_eq!(sent.sent, 3);
    assert_eq!(harness.device(SERIAL0).writes(), vec![b"AT\n".to_vec()]);

    let attached = harness
        .manager
        .attach(Some(HW_ID), "burn", ChannelTail::All)
        .await
        .expect("an attachment");
    assert_eq!(attached.dut(), "front-lock");
    assert_eq!(attached.channel(), SERIAL0);
    let stream: &dyn crate::server::AttachmentStream = &attached;
    assert_eq!(stream.dut(), "front-lock");
    assert_eq!(stream.channel(), SERIAL0);
    assert_eq!(stream.replay(), b"hi");

    let unknown_dut = harness
        .manager
        .attach(Some("other"), "burn", ChannelTail::All)
        .await
        .expect_err("an unknown DUT is refused");
    assert_eq!(unknown_dut.kind, ErrorKind::ChannelNotFound);
    let unknown_channel = harness
        .manager
        .attach(None, "nope", ChannelTail::All)
        .await
        .expect_err("an unknown channel is refused");
    assert_eq!(unknown_channel.kind, ErrorKind::ChannelNotFound);
}
