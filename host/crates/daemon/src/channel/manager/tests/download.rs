use super::super::Owner;
use super::harness::{
    all_capturing, download_params, five_channel_description, hand_port, history, lend_params,
    port_for, release_params, settled_states, Harness, BOUND_CHANNELS, PORTS, SERIAL0, SERIAL1,
    SERIAL2,
};
use crate::control::PACKAGE_PATH;
use crate::test_support::{HW_ID, OTHER_HW_ID};
use hand_contracts::channel::ChannelLeasePort;
use hand_contracts::{CallSource, ChannelState, ChannelTail, ErrorKind};
use hand_control_link::message::DescribeRefusal;
use std::sync::Arc;

fn download_manifest() -> String {
    serde_json::json!({
        "model": "front-lock",
        "script": "actions.py",
        "channels": [
            {"channel": "serial:1", "alias": "burn", "baud_rate": 921_600},
            {"channel": "serial:2", "alias": "uart", "baud_rate": 115_200},
        ],
        "download": {"targets": [
            {
                "name": "app",
                "channel": "uart",
                "command": ["prog", "{port}", "{baud_rate}", "{image}"],
                "image": "app.bin",
            },
            {"name": "swd", "command": ["probe-rs", "run", "{image}"], "image": "app.bin"},
        ]},
    })
    .to_string()
}

/// Automatic download mode borrows exactly the selected target's channel,
/// resolved from the request's document, and reports that document.
pub(super) async fn automatic_lend_borrows_the_target_channel() {
    let harness = Harness::new("download-uart");
    harness.packages.set_document(HW_ID, &download_manifest());
    harness.bind().await;

    let lent = harness
        .manager
        .lend(
            Owner::mint(),
            &download_params(None, Some("app"), "hand download"),
        )
        .await
        .expect("an automatic download lease");
    assert_eq!(
        lent.channels,
        vec![ChannelLeasePort {
            channel: SERIAL2,
            port: port_for(PORTS, SERIAL2).to_owned(),
        }],
        "only the target's own channel is borrowed"
    );
    assert_eq!(
        harness.device(SERIAL2).close_calls(),
        1,
        "the borrowed channel closed before the result"
    );
    assert_eq!(harness.device(SERIAL1).close_calls(), 0);
    assert_eq!(lent.document.source, CallSource::Board);
    assert_eq!(lent.document.target, "app");
    assert_eq!(lent.document.image_base, None);
    assert_eq!(
        lent.document.download.targets.len(),
        2,
        "the whole validated block is carried"
    );
    let entry = lent
        .document
        .channels
        .iter()
        .find(|entry| entry.channel == "serial:2")
        .expect("the target's entry");
    assert_eq!(entry.alias.as_deref(), Some("uart"));
    assert_eq!(
        entry.baud_rate,
        Some(115_200),
        "the request's document decides the baud rate"
    );
}

/// A target without a channel owns the board and lends nothing: no close, no
/// attribution, ordinary capture untouched, and direct groups still allowed.
pub(super) async fn a_no_uart_download_owns_the_board_without_lending_a_channel() {
    let harness = Harness::new("download-swd");
    harness.packages.set_document(HW_ID, &download_manifest());
    harness.bind().await;
    let owner = Owner::mint();

    let board = harness
        .manager
        .lend(owner, &download_params(None, Some("swd"), "hand download"))
        .await
        .expect("a no-UART download lease");
    assert!(board.channels.is_empty(), "no port is borrowed");
    assert_eq!(board.document.target, "swd");
    for &channel in BOUND_CHANNELS {
        assert_eq!(
            harness.device(channel).close_calls(),
            0,
            "{channel} stays open for ordinary capture"
        );
    }
    harness.device(SERIAL0).queue(b"live");
    harness
        .settle_until("capture continues under a board lease", |state| {
            history(state, SERIAL0) == b"live"
        })
        .await;

    let another = harness
        .manager
        .lend(Owner::mint(), &download_params(None, Some("app"), "x"))
        .await
        .expect_err("the board is already owned");
    assert_eq!(another.kind, ErrorKind::ChannelLent);
    assert!(another.message.contains(HW_ID), "{}", another.message);
    let again = harness
        .manager
        .lend(owner, &download_params(None, Some("swd"), "hand download"))
        .await
        .expect_err("a retry by the same owner");
    assert_eq!(again.kind, ErrorKind::ChannelLent);

    let mut direct = lend_params(None, &["serial:0"], "other-tool");
    direct.target = Some("app".to_owned());
    let direct = harness
        .manager
        .lend(Owner::mint(), &direct)
        .await
        .expect("a direct group is independent of board ownership");
    assert_eq!(direct.channels.len(), 1);

    let released = harness
        .manager
        .release(owner, &release_params(&board.lease))
        .await
        .expect("the board is released");
    assert!(released.channels.is_empty());
    assert_eq!(
        harness
            .manager
            .release(owner, &release_params(&board.lease))
            .await
            .expect("a replay"),
        released
    );
    let next = harness
        .manager
        .lend(Owner::mint(), &download_params(None, Some("app"), "x"))
        .await
        .expect("the board is free again");
    assert_eq!(next.channels.len(), 1);
}

/// A document fault and an offline UART are refused before any handle closes,
/// and a cold request waits for the cache fill without reading anything itself.
pub(super) async fn automatic_lend_validates_before_closing_and_waits_for_a_cold_fill() {
    let harness = Harness::new("download-validation");
    harness.bind().await;

    harness.clear_package(HW_ID);
    let mut waiting = harness.packages.waiting.subscribe();
    let owner = Owner::mint();
    let cold = tokio::spawn({
        let manager = Arc::clone(&harness.manager);
        let params = download_params(None, Some("app"), "x");
        async move { manager.lend(owner, &params).await }
    });
    waiting
        .changed()
        .await
        .expect("the lease waits for the fill");
    assert!(!cold.is_finished(), "the cold lease is still waiting");
    harness.packages.set_document(HW_ID, &download_manifest());
    let cold = cold
        .await
        .expect("the lease task")
        .expect("the fill is awaited");
    assert_eq!(cold.channels.len(), 1);

    harness
        .manager
        .release(owner, &release_params(&cold.lease))
        .await
        .expect("the cold lease is released");
    harness
        .settle_until("capture resumes on the released channel", all_capturing)
        .await;

    harness.device(SERIAL2).fail_open("busy");
    harness.packages.set_document(
        HW_ID,
        &serde_json::json!({
            "model": "front-lock",
            "script": "actions.py",
            "channels": [{"channel": "serial:2", "alias": "uart", "baud_rate": 57_600}],
            "download": {"targets": [
                {"name": "app", "channel": "uart", "command": ["prog", "{port}"], "image": "app.bin"},
            ]},
        })
        .to_string(),
    );
    harness.manager.reconcile().await;
    harness
        .settle_until("the reconfigured UART is offline", |state| {
            state.rows()[2].state == ChannelState::Offline
        })
        .await;
    let closes: Vec<usize> = BOUND_CHANNELS
        .iter()
        .map(|&channel| harness.device(channel).close_calls())
        .collect();
    let offline = harness
        .manager
        .lend(Owner::mint(), &download_params(None, Some("app"), "x"))
        .await
        .expect_err("an offline download channel");
    assert_eq!(offline.kind, ErrorKind::ChannelOffline);
    assert_eq!(
        BOUND_CHANNELS
            .iter()
            .map(|&channel| harness.device(channel).close_calls())
            .collect::<Vec<_>>(),
        closes,
        "no handle closed for a refused download"
    );

    harness.packages.set_broken(HW_ID);
    let error = harness
        .manager
        .lend(Owner::mint(), &download_params(None, Some("app"), "x"))
        .await
        .expect_err("no valid package");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid);
    assert!(error.message.contains(PACKAGE_PATH), "{}", error.message);
    assert_eq!(
        BOUND_CHANNELS
            .iter()
            .map(|&channel| harness.device(channel).close_calls())
            .collect::<Vec<_>>(),
        closes,
        "a package fault closes nothing"
    );
}

/// A local document decides a lease's aliases, baud rate and image base, while
/// ordinary channel commands keep the cached package's aliases.
pub(super) async fn a_local_document_decides_the_lease_aliases_and_baud() {
    let harness = Harness::new("download-local");
    harness.set_valid_package(HW_ID, r#"{"channel":"serial:0","alias":"com"}"#);
    let directory = harness._scratch.path().join("product");
    std::fs::create_dir_all(directory.join(".hand")).expect("the request directory");
    std::fs::write(
        directory.join(".hand").join("plugin.json"),
        concat!(
            r#"{"model":"front-lock","script":"actions.py","#,
            r#""channels":[{"channel":"serial:2","alias":"console","baud_rate":9600}],"#,
            r#""download":{"targets":[{"name":"app","channel":"console","#,
            r#""command":["prog","{baud_rate}"]}]}}"#
        ),
    )
    .expect("the document");
    std::fs::write(directory.join(".hand").join("actions.py"), "print(1)\n").expect("the script");
    harness.bind().await;

    let mut params = download_params(None, Some("app"), "hand download");
    params.cwd = directory.display().to_string();
    let lent = harness
        .manager
        .lend(Owner::mint(), &params)
        .await
        .expect("the local document decides the lease");
    assert_eq!(lent.document.source, CallSource::Local);
    assert_eq!(
        lent.document.image_base.as_deref(),
        Some(directory.join(".hand").display().to_string().as_str()),
        "a local lease resolves its image against the document's own directory"
    );
    assert_eq!(
        lent.channels[0].channel, SERIAL2,
        "the local alias resolves through the local document"
    );
    assert_eq!(
        lent.document.channels[0].baud_rate,
        Some(9_600),
        "the local document's baud rate is the lease's"
    );
    let mut params = lend_params(None, &["com"], "tool");
    params.cwd = directory.display().to_string();
    let error = harness
        .manager
        .lend(Owner::mint(), &params)
        .await
        .expect_err("a package alias is not the lease's");
    assert_eq!(error.kind, ErrorKind::ChannelNotFound);
    assert_eq!(
        harness.manager.list(None).await.expect("a list").channels[0]
            .alias
            .as_deref(),
        Some("com"),
        "ordinary commands keep the cached alias"
    );
}

/// A board with no CH344 bridge still lends a no-UART automatic download, and
/// the selector that names a board is its enumerated `hw_id` alone.
pub(super) async fn a_board_without_a_bridge_lends_a_no_uart_download() {
    let harness = Harness::new("download-no-bridge");
    harness.world.set(vec![hand_port(HW_ID)]);
    harness.packages.set_document(HW_ID, &download_manifest());
    harness.manager.reconcile().await;

    let lent = harness
        .manager
        .lend(Owner::mint(), &download_params(None, Some("swd"), "probe"))
        .await
        .expect("a no-UART download needs no bridge");
    assert_eq!(lent.hw_id, HW_ID);
    assert_eq!(lent.dut, "front-lock");
    assert!(lent.channels.is_empty(), "a no-UART lease lends no channel");
    assert_eq!(lent.document.source, CallSource::Board);
    assert_eq!(lent.document.image_base, None);

    let error = harness
        .manager
        .lend(Owner::mint(), &download_params(None, Some("app"), "other"))
        .await
        .expect_err("the board is already held");
    assert_eq!(error.kind, ErrorKind::ChannelLent);
    assert!(error.message.contains(HW_ID), "{}", error.message);

    let error = harness
        .manager
        .lend(
            Owner::mint(),
            &download_params(Some("front-lock"), Some("swd"), "probe"),
        )
        .await
        .expect_err("the model is not an identity");
    assert_eq!(error.kind, ErrorKind::ChannelNotFound);

    harness.world.set(Vec::new());
    harness.manager.reconcile().await;
    let error = harness
        .manager
        .lend(
            Owner::mint(),
            &download_params(Some(HW_ID), Some("swd"), "probe"),
        )
        .await
        .expect_err("a vanished board");
    assert_eq!(error.kind, ErrorKind::ChannelNotFound);
}

/// Two control-only boards each lend their own no-UART download, and an
/// unselected request is ambiguous.
pub(super) async fn two_control_only_boards_lend_independently_and_refuse_ambiguity() {
    let harness = Harness::new("download-two-boards");
    harness
        .world
        .set(vec![hand_port(HW_ID), hand_port(OTHER_HW_ID)]);
    harness.packages.set_document(HW_ID, &download_manifest());
    harness
        .packages
        .set_document(OTHER_HW_ID, &download_manifest());
    harness.manager.reconcile().await;

    let owner = Owner::mint();
    let first = harness
        .manager
        .lend(owner, &download_params(Some(HW_ID), Some("swd"), "a"))
        .await
        .expect("the first board");
    let second = harness
        .manager
        .lend(
            Owner::mint(),
            &download_params(Some(OTHER_HW_ID), Some("swd"), "b"),
        )
        .await
        .expect("a distinct board is independent");
    assert_eq!(first.hw_id, HW_ID);
    assert_eq!(second.hw_id, OTHER_HW_ID);
    assert!(first.channels.is_empty() && second.channels.is_empty());

    let error = harness
        .manager
        .lend(Owner::mint(), &download_params(None, Some("swd"), "c"))
        .await
        .expect_err("two boards need a selector");
    assert_eq!(error.kind, ErrorKind::ChannelAttributionAmbiguous);
    assert!(
        error.message.contains(HW_ID) && error.message.contains(OTHER_HW_ID),
        "both boards are named: {}",
        error.message
    );

    harness
        .manager
        .release(owner, &release_params(&first.lease))
        .await
        .expect("the first board is released");
    harness.packages.clear(HW_ID);
    let error = harness
        .manager
        .lend(
            Owner::mint(),
            &download_params(Some(HW_ID), Some("swd"), "d"),
        )
        .await
        .expect_err("no published package");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid);
    assert!(error.message.contains(PACKAGE_PATH), "{}", error.message);
}

/// A board-only lease is released and cleaned up without reopening a UART, and
/// its token still obeys the owner and stale-token rules.
pub(super) async fn board_only_leases_are_cleaned_up_without_reopening_a_uart() {
    let harness = Harness::new("download-cleanup");
    harness.set_valid_package(HW_ID, "");
    harness.bind().await;
    let opens = || {
        BOUND_CHANNELS
            .iter()
            .map(|&channel| harness.device(channel).open_calls())
            .collect::<Vec<_>>()
    };

    let mut attached = harness
        .manager
        .attach(None, "serial:0", ChannelTail::All)
        .await
        .expect("an ordinary attachment");

    let before = opens();
    let owner = Owner::mint();
    let lent = harness
        .manager
        .lend(owner, &download_params(None, Some("app"), "download"))
        .await
        .expect("a board-only lease");
    assert!(lent.channels.is_empty());
    assert!(
        attached
            .try_recv()
            .expect("a board-only lease pauses no attachment")
            .is_none(),
        "a lease that borrows no UART is never announced"
    );
    let released = harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("the release");
    assert_eq!(
        (released.lease.as_str(), released.channels.clone()),
        (
            lent.lease.as_str(),
            lent.channels
                .iter()
                .map(|port| port.channel)
                .collect::<Vec<_>>()
        ),
        "the release repeats the recorded result"
    );
    assert_eq!(opens(), before, "a board-only release reopens no UART");
    assert_eq!(
        settled_states(&harness).await,
        vec![ChannelState::Capturing; BOUND_CHANNELS.len()],
        "ordinary capture never stopped for a board-only lease"
    );

    let replay = harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("a replay");
    assert_eq!(
        (replay.lease.as_str(), replay.channels),
        (
            lent.lease.as_str(),
            lent.channels
                .iter()
                .map(|port| port.channel)
                .collect::<Vec<_>>()
        )
    );
    let next_owner = Owner::mint();
    let next = harness
        .manager
        .lend(next_owner, &download_params(None, Some("app"), "next"))
        .await
        .expect("the board is free again");
    assert_eq!(
        harness
            .manager
            .release(owner, &release_params(&lent.lease))
            .await
            .expect("the recorded result")
            .lease,
        lent.lease,
        "the replay answers with the recorded token"
    );
    let error = harness
        .manager
        .lend(Owner::mint(), &download_params(None, Some("app"), "third"))
        .await
        .expect_err("the replay left the newer lease alone");
    assert_eq!(error.kind, ErrorKind::ChannelLent);
    let error = harness
        .manager
        .release(Owner::mint(), &release_params(&next.lease))
        .await
        .expect_err("a wrong owner cannot release it");
    assert_eq!(error.kind, ErrorKind::ChannelLent);

    let after_abort = opens();
    assert_eq!(harness.manager.release_owner(next_owner).await, 1);
    assert_eq!(opens(), after_abort, "owner cleanup reopens no UART");
    let after_owner = Owner::mint();
    let after = harness
        .manager
        .lend(after_owner, &download_params(None, Some("app"), "after"))
        .await
        .expect("the board is free after owner cleanup");
    harness
        .manager
        .release(after_owner, &release_params(&after.lease))
        .await
        .expect("the probe lease is released before the next acquisition");
    assert_eq!(opens(), after_abort, "a board-only release reopens no UART");

    let guard = harness.manager.connection_guard();
    let guard_owner = guard.owner();
    harness
        .manager
        .lend(guard_owner, &download_params(None, Some("app"), "shutdown"))
        .await
        .expect("a lease before shutdown");
    let after_shutdown = opens();
    harness.manager.begin_shutdown();
    drop(guard);
    assert_eq!(harness.manager.release_queued_owners().await, 1);
    assert_eq!(opens(), after_shutdown, "shutdown cleanup reopens no UART");
}

/// A competing board download never double-grants while a UART close is
/// pending: the UART acquisition rolls back and leaks no reservation.
pub(super) async fn a_competing_board_download_never_double_grants_while_a_close_is_pending() {
    let harness = Harness::new("download-race");
    harness.packages.set_document(HW_ID, &download_manifest());
    harness.bind().await;

    let target = harness.take_worker(SERIAL2).await;
    let uart = tokio::spawn({
        let manager = Arc::clone(&harness.manager);
        let params = download_params(None, Some("app"), "uart");
        async move { manager.lend(Owner::mint(), &params).await }
    });
    let acknowledgement = target.expect_close().await;

    let board_owner = Owner::mint();
    let board = harness
        .manager
        .lend(board_owner, &download_params(None, Some("swd"), "probe"))
        .await
        .expect("the board is still free while the close is pending");
    assert!(board.channels.is_empty());

    acknowledgement.send(()).expect("the acknowledgement");
    let error = uart
        .await
        .expect("the lend task")
        .expect_err("the UART acquisition lost the board");
    assert_eq!(error.kind, ErrorKind::ChannelLent);
    assert!(error.message.contains(HW_ID), "{}", error.message);
    assert!(
        !settled_states(&harness).await.contains(&ChannelState::Lent),
        "the rolled-back group lent nothing"
    );

    harness
        .manager
        .release(board_owner, &release_params(&board.lease))
        .await
        .expect("the board lease ends");
    let error = harness
        .manager
        .lend(Owner::mint(), &download_params(None, Some("app"), "uart"))
        .await
        .expect_err("the port closed by the rollback");
    assert_eq!(
        error.kind,
        ErrorKind::ChannelOffline,
        "a leftover reservation would have answered channel-lent: {}",
        error.message
    );
}

/// A channel lent by a direct group is refused as `channel-lent` - a lent port
/// is not a missing one - when an automatic download asks for it.
pub(super) async fn a_direct_lent_channel_precedes_an_offline_refusal() {
    let harness = Harness::new("download-direct-conflict");
    harness.packages.set_document(HW_ID, &download_manifest());
    harness.bind().await;

    let mut direct_params = lend_params(None, &["serial:2"], "tool");
    direct_params.target = Some("app".to_owned());
    let direct = harness
        .manager
        .lend(Owner::mint(), &direct_params)
        .await
        .expect("a direct group");
    assert_eq!(direct.channels[0].channel, SERIAL2);
    let closes = harness.device(SERIAL2).close_calls();

    let error = harness
        .manager
        .lend(
            Owner::mint(),
            &download_params(None, Some("app"), "hand download"),
        )
        .await
        .expect_err("the channel is lent");
    assert_eq!(error.kind, ErrorKind::ChannelLent);
    assert!(
        error.message.contains("serial:2"),
        "the refusal names the lent channel: {}",
        error.message
    );
    assert_eq!(
        harness.device(SERIAL2).close_calls(),
        closes,
        "a conflict refuses before any close"
    );
}

/// A refused carrier for the channel the selected download target names fails
/// the download as `config-invalid` naming the document, the channel and the
/// board's reason, and no lease commits.
pub(super) async fn a_refused_carrier_fails_the_download() {
    let harness = Harness::new("download-refused-carrier");
    harness.packages.set_document(
        HW_ID,
        concat!(
            r#"{"model":"front-lock","script":"actions.py","#,
            r#""channels":[{"channel":"serial:1","alias":"burn","baud_rate":921600}],"#,
            r#""carriers":[{"channel":"serial:4","device":"board","peripheral":"uart","tx":4,"rx":5}],"#,
            r#""download":{"targets":[{"name":"app","channel":"serial:4","command":["prog","{port}"]}]}}"#
        ),
    );
    let mut refused = five_channel_description();
    refused.refused = vec![DescribeRefusal {
        channel: "serial:4".to_owned(),
        reason: "pin 16 is reserved for the DUT UART".to_owned(),
    }];
    harness.descriptions.set_cached(
        HW_ID,
        &format!("/dev/hand-manager-test-control-{HW_ID}"),
        refused,
    );
    harness.bind().await;

    let error = harness
        .manager
        .lend(
            Owner::mint(),
            &download_params(None, Some("app"), "hand download"),
        )
        .await
        .expect_err("the board refused the carrier the document declares");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains(PACKAGE_PATH),
        "the failure names the document: {error}"
    );
    assert!(
        error.message.contains("serial:4"),
        "the failure names the channel: {error}"
    );
    assert!(
        error
            .message
            .contains("pin 16 is reserved for the DUT UART"),
        "the failure names the board's reason: {error}"
    );
    super::lend::assert_correction_publish_restart_hint(&error);
}
