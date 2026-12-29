use super::super::{AttachmentInput, Owner};
use super::harness::{
    all_offline, five_channel_description, history, lend_params, port_for, recv_lease,
    recv_refused, release_params, settled_states, states, warning_lines, Harness, BOUND_CHANNELS,
    EVENT_WAIT, PORTS, SERIAL0, SERIAL1, SERIAL2, SERIAL3,
};
use crate::control::PACKAGE_PATH;
use crate::discovery::DiscoveryError;
use crate::test_support::HW_ID;
use hand_contracts::channel::{ChannelLeasePhase, ChannelLeasePort};
use hand_contracts::{ChannelState, ChannelTail, ErrorKind};
use hand_control_link::message::DescribeRefusal;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::{sleep, timeout};

/// A lease reserves a whole group, drops every target fd and commits `lent`
/// for all of it, while rings and unrelated capture survive.
pub(super) async fn lend_closes_every_target_and_commits_the_whole_group() {
    let harness = Harness::new("lend-success");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"before");
    harness
        .settle_until("the pre-lease bytes are captured", |state| {
            history(state, SERIAL0) == b"before"
        })
        .await;
    let mut attached = harness
        .manager
        .attach(None, "serial:0", ChannelTail::All)
        .await
        .expect("an attachment before the lease");

    let lent = harness
        .manager
        .lend(
            Owner::mint(),
            &lend_params(None, &["serial:3", "serial:0"], "burn-tool"),
        )
        .await
        .expect("a lease");
    assert!(
        lent.lease.starts_with("lease-") && lent.lease.len() > "lease-".len(),
        "the token is opaque but present: {}",
        lent.lease
    );
    assert_eq!(lent.hw_id, HW_ID);
    assert_eq!(lent.dut, HW_ID);
    assert_eq!(
        lent.channels,
        vec![
            ChannelLeasePort {
                channel: SERIAL0,
                port: port_for(PORTS, SERIAL0).to_owned(),
            },
            ChannelLeasePort {
                channel: SERIAL3,
                port: port_for(PORTS, SERIAL3).to_owned(),
            },
        ],
        "the result is sorted by locator, not by request order"
    );
    for channel in [SERIAL0, SERIAL3] {
        assert_eq!(
            harness.device(channel).close_calls(),
            1,
            "{channel} acknowledged its fd drop before the result"
        );
    }
    assert_eq!(
        settled_states(&harness).await,
        [
            ChannelState::Lent,
            ChannelState::Capturing,
            ChannelState::Capturing,
            ChannelState::Lent,
            ChannelState::Capturing,
        ]
    );

    let notice = recv_lease(&mut attached).await;
    assert_eq!(notice.dut, HW_ID);
    assert_eq!(notice.channel, SERIAL0);
    assert_eq!(
        notice.phase,
        ChannelLeasePhase::Lent {
            holder: "burn-tool".to_owned(),
        },
        "the committed lease is announced to the live attachment"
    );

    harness.device(SERIAL0).queue(b"external");
    harness.manager.settle().await;
    assert_eq!(harness.history(SERIAL0).await, b"before");
    let read = harness
        .manager
        .read(None, "serial:0", ChannelTail::All)
        .await
        .expect("a frozen read");
    assert_eq!(read.channel, SERIAL0);
    assert_eq!(read.data.decode(), Some(b"before".to_vec()));

    harness.device(SERIAL2).queue(b"still");
    harness
        .settle_until("unrelated capture continues", |state| {
            history(state, SERIAL2) == b"still"
        })
        .await;
    assert_eq!(
        harness
            .manager
            .send(None, "serial:2", b"ok", false)
            .await
            .expect("an unrelated send")
            .sent,
        2
    );
}

/// Aliases and canonical names resolve from the same snapshot.
pub(super) async fn lend_resolves_aliases_and_canonical_names() {
    let harness = Harness::new("lend-aliases");
    harness.set_valid_package(
        HW_ID,
        r#"{"alias":"burn","channel":"serial:1"},{"alias":"uart","channel":"serial:0"}"#,
    );
    harness.bind().await;

    let lent = harness
        .manager
        .lend(
            Owner::mint(),
            &lend_params(Some(HW_ID), &["burn", "serial:0"], "burn-tool"),
        )
        .await
        .expect("a lease named by alias and canonical name");
    assert_eq!(lent.dut, "front-lock");
    assert_eq!(
        lent.channels,
        vec![
            ChannelLeasePort {
                channel: SERIAL0,
                port: port_for(PORTS, SERIAL0).to_owned(),
            },
            ChannelLeasePort {
                channel: SERIAL1,
                port: port_for(PORTS, SERIAL1).to_owned(),
            },
        ]
    );

    let error = harness
        .manager
        .lend(
            Owner::mint(),
            &lend_params(None, &["burn", "serial:1"], "tool"),
        )
        .await
        .expect_err("a duplicate group");
    assert_eq!(error.kind, ErrorKind::InvalidRequest);
    assert!(error.message.contains("serial:1"), "{}", error.message);
}

/// Every request-shape and resolution failure leaves the daemon untouched.
pub(super) async fn lend_rejects_invalid_groups_without_side_effects() {
    let harness = Harness::new("lend-invalid");
    harness.bind().await;
    let closes: Vec<usize> = BOUND_CHANNELS
        .iter()
        .map(|&channel| harness.device(channel).close_calls())
        .collect();

    for (params, kind) in [
        (lend_params(None, &[], "tool"), ErrorKind::InvalidRequest),
        (
            lend_params(None, &["serial:0"], ""),
            ErrorKind::InvalidRequest,
        ),
        (
            lend_params(None, &["serial:1", "serial:1"], "tool"),
            ErrorKind::InvalidRequest,
        ),
        (
            lend_params(None, &["nope"], "tool"),
            ErrorKind::ChannelNotFound,
        ),
        (
            lend_params(None, &["serial:0", "serial:9"], "tool"),
            ErrorKind::ChannelNotFound,
        ),
        (
            lend_params(Some("other-lock"), &["serial:0"], "tool"),
            ErrorKind::ChannelNotFound,
        ),
    ] {
        let error = harness
            .manager
            .lend(Owner::mint(), &params)
            .await
            .expect_err("an invalid lend");
        assert_eq!(error.kind, kind, "{}", error.message);
    }
    assert_eq!(
        settled_states(&harness).await,
        vec![ChannelState::Capturing; BOUND_CHANNELS.len()],
        "a rejected lend reserves nothing"
    );
    for (channel, expected) in BOUND_CHANNELS.iter().copied().zip(closes) {
        assert_eq!(
            harness.device(channel).close_calls(),
            expected,
            "{channel} keeps its handle"
        );
    }
    assert_eq!(
        harness
            .manager
            .send(None, "serial:0", b"x", false)
            .await
            .expect("an untouched channel still writes")
            .sent,
        1
    );

    harness.set_broken_package(HW_ID);
    let error = harness
        .manager
        .lend(Owner::mint(), &lend_params(None, &["serial:0"], "tool"))
        .await
        .expect_err("a broken package serves no lease");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid);
    assert!(
        error.message.contains(PACKAGE_PATH),
        "the refusal names the package: {}",
        error.message
    );
    assert_eq!(
        warning_lines(&harness),
        Vec::<String>::new(),
        "a broken package is never a warning"
    );
}

/// Any overlap fails the whole request, including the same owner's retry.
pub(super) async fn lend_conflicts_reject_the_whole_group_including_a_same_owner_retry() {
    let harness = Harness::new("lend-conflict");
    harness.bind().await;
    let owner = Owner::mint();
    let first = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "first-tool"))
        .await
        .expect("a first lease");

    let other = Owner::mint();
    let error = harness
        .manager
        .lend(
            other,
            &lend_params(None, &["serial:0", "serial:1"], "second-tool"),
        )
        .await
        .expect_err("an overlapping group");
    assert_eq!(error.kind, ErrorKind::ChannelLent);
    assert_eq!(
        harness.rows().await[1].state,
        ChannelState::Capturing,
        "a nonconflicting member is not lent"
    );
    assert_eq!(
        harness
            .manager
            .send(None, "serial:1", b"ok", false)
            .await
            .expect("serial:1 is untouched")
            .sent,
        2
    );

    let error = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "first-tool"))
        .await
        .expect_err("an identical retry by the owner");
    assert_eq!(error.kind, ErrorKind::ChannelLent);

    let second = harness
        .manager
        .lend(
            other,
            &lend_params(None, &["serial:2", "serial:3"], "second"),
        )
        .await
        .expect("a disjoint lease");
    assert_ne!(first.lease, second.lease);
    assert_eq!(
        settled_states(&harness).await,
        [
            ChannelState::Lent,
            ChannelState::Capturing,
            ChannelState::Lent,
            ChannelState::Lent,
            ChannelState::Capturing,
        ]
    );
    let error = harness
        .manager
        .lend(Owner::mint(), &lend_params(None, &["serial:2"], "third"))
        .await
        .expect_err("another owner cannot take a lent channel");
    assert_eq!(error.kind, ErrorKind::ChannelLent);
}

/// An offline channel of a currently enumerated board is eligible, and lending
/// opens nothing; the same channel is refused once its board leaves.
pub(super) async fn lend_accepts_a_bound_offline_channel_without_opening_it() {
    let harness = Harness::new("lend-offline");
    harness.bind().await;
    harness.device(SERIAL2).queue(b"pre-lease");
    harness
        .settle_until("the history is captured", |state| {
            history(state, SERIAL2) == b"pre-lease"
        })
        .await;
    harness.world.set(Vec::new());
    harness.manager.reconcile().await;
    harness
        .settle_until("the board is offline", all_offline)
        .await;
    harness.device(SERIAL2).fail_open("busy");
    harness.complete();
    harness.manager.reconcile().await;
    harness
        .settle_until("the board is enumerated and serial:2 is offline", |state| {
            states(state)
                == [
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                    ChannelState::Offline,
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                ]
        })
        .await;
    for _ in 0..200 {
        if harness.device(SERIAL2).open_calls() >= 2 {
            break;
        }
        sleep(Duration::from_millis(5)).await;
    }
    let opens = harness.device(SERIAL2).open_calls();

    let lent = harness
        .manager
        .lend(
            Owner::mint(),
            &lend_params(None, &["serial:2"], "offline-tool"),
        )
        .await
        .expect("a bound offline channel is eligible");
    assert_eq!(
        lent.channels,
        vec![ChannelLeasePort {
            channel: SERIAL2,
            port: port_for(PORTS, SERIAL2).to_owned(),
        }]
    );
    assert_eq!(
        harness.device(SERIAL2).open_calls(),
        opens,
        "lending an offline channel opens nothing"
    );
    let rows = harness.rows().await;
    assert_eq!(rows[2].state, ChannelState::Lent);
    assert!(
        rows.iter()
            .enumerate()
            .all(|(index, row)| index == 2 || row.state == ChannelState::Capturing),
        "only the lent channel leaves the offline state"
    );
    assert_eq!(
        harness
            .manager
            .read(None, "serial:2", ChannelTail::All)
            .await
            .expect("a frozen read")
            .data
            .decode(),
        Some(b"pre-lease".to_vec())
    );
    let error = harness
        .manager
        .send(None, "serial:2", b"x", false)
        .await
        .expect_err("a lent channel refuses writes");
    assert_eq!(error.kind, ErrorKind::ChannelLent);

    harness.world.set(Vec::new());
    harness.manager.reconcile().await;
    let error = harness
        .manager
        .lend(
            Owner::mint(),
            &lend_params(None, &["serial:3"], "offline-tool"),
        )
        .await
        .expect_err("a vanished board cannot be lent from");
    assert_eq!(error.kind, ErrorKind::ChannelNotFound);
}

/// No lock is held while the targets close, and one missing acknowledgement
/// keeps the whole group out of `lent`.
pub(super) async fn lend_waits_for_every_close_ack_while_other_clients_progress() {
    let harness = Harness::new("lend-gating");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"frozen");
    harness
        .settle_until("the pre-lease bytes are captured", |state| {
            history(state, SERIAL0) == b"frozen"
        })
        .await;
    let mut attached = harness
        .manager
        .attach(None, "serial:0", ChannelTail::All)
        .await
        .expect("an attachment");
    let first = harness.take_worker(SERIAL0).await;
    let second = harness.take_worker(SERIAL1).await;

    let lending = tokio::spawn({
        let manager = Arc::clone(&harness.manager);
        async move {
            manager
                .lend(
                    Owner::mint(),
                    &lend_params(None, &["serial:0", "serial:1"], "gate-tool"),
                )
                .await
        }
    });
    let ack_zero = first.expect_close().await;
    let ack_one = second.expect_close().await;

    assert!(
        attached
            .try_recv()
            .expect("the reservation keeps the attachment open")
            .is_none(),
        "a pending reservation is not a committed lease"
    );

    let rows = timeout(EVENT_WAIT, harness.manager.channels())
        .await
        .expect("listing waits for no acknowledgement")
        .expect("a listing");
    assert!(
        rows.iter().all(|row| row.state != ChannelState::Lent),
        "no partial lent group is published"
    );
    assert_eq!(
        rows[0].state,
        ChannelState::Capturing,
        "a reserved slot keeps its pre-lease snapshot"
    );
    let read = timeout(
        EVENT_WAIT,
        harness.manager.read(None, "serial:0", ChannelTail::All),
    )
    .await
    .expect("reading waits for no acknowledgement")
    .expect("a read");
    assert_eq!(read.data.decode(), Some(b"frozen".to_vec()));
    for name in ["serial:0", "serial:1"] {
        let error = timeout(EVENT_WAIT, harness.manager.send(None, name, b"x", false))
            .await
            .expect("a reserved write answers immediately")
            .expect_err("a reserved channel refuses writes");
        assert_eq!(error.kind, ErrorKind::ChannelLent);
        let error = timeout(
            EVENT_WAIT,
            harness.manager.attach(None, name, ChannelTail::Bytes(0)),
        )
        .await
        .expect("a reserved attach answers immediately")
        .expect_err("a reserved channel refuses attachments");
        assert_eq!(error.kind, ErrorKind::ChannelLent);
    }
    harness.device(SERIAL2).queue(b"live");
    harness
        .settle_until("unrelated capture continues", |state| {
            history(state, SERIAL2) == b"live"
        })
        .await;
    let sent = timeout(
        EVENT_WAIT,
        harness.manager.send(None, "serial:2", b"ok", false),
    )
    .await
    .expect("an unrelated send is not held up")
    .expect("an unrelated send");
    assert_eq!(sent.sent, 2);

    let opens: Vec<usize> = BOUND_CHANNELS
        .iter()
        .map(|&channel| harness.device(channel).open_calls())
        .collect();
    harness.set_valid_package(HW_ID, r#"{"channel":"serial:0","baud_rate":9600}"#);
    harness.manager.reconcile().await;
    assert_eq!(
        BOUND_CHANNELS
            .iter()
            .map(|&channel| harness.device(channel).open_calls())
            .collect::<Vec<_>>(),
        opens,
        "reconciliation does not reopen a reserved slot"
    );
    assert!(
        first.quiet(Duration::from_millis(100)).await,
        "a reserved slot is sent no reopen"
    );
    assert!(second.quiet(Duration::from_millis(100)).await);

    ack_zero.send(()).expect("the first acknowledgement");
    sleep(Duration::from_millis(50)).await;
    assert!(
        !lending.is_finished(),
        "the lease still waits for the remaining acknowledgement"
    );
    assert!(harness
        .rows()
        .await
        .iter()
        .all(|row| row.state != ChannelState::Lent));

    ack_one.send(()).expect("the second acknowledgement");
    let lent = timeout(EVENT_WAIT, lending)
        .await
        .expect("the lease finishes once every target acknowledged")
        .expect("the task")
        .expect("a lease");
    assert_eq!(
        lent.channels,
        vec![
            ChannelLeasePort {
                channel: SERIAL0,
                port: port_for(PORTS, SERIAL0).to_owned(),
            },
            ChannelLeasePort {
                channel: SERIAL1,
                port: port_for(PORTS, SERIAL1).to_owned(),
            },
        ]
    );
    assert_eq!(
        settled_states(&harness).await,
        [
            ChannelState::Lent,
            ChannelState::Lent,
            ChannelState::Capturing,
            ChannelState::Capturing,
            ChannelState::Capturing,
        ]
    );
    let notice = recv_lease(&mut attached).await;
    assert_eq!(notice.channel, SERIAL0);
    assert_eq!(
        notice.phase,
        ChannelLeasePhase::Lent {
            holder: "gate-tool".to_owned(),
        }
    );
}

/// A lost acknowledgement is not closure: the group stays reserved, unlent and
/// closed, and unrelated clients keep working.
pub(super) async fn an_unanswered_close_keeps_the_group_reserved_and_closed() {
    let harness = Harness::new("lend-uncertain");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"pre-lease");
    harness
        .settle_until("the pre-lease bytes are captured", |state| {
            history(state, SERIAL0) == b"pre-lease"
        })
        .await;
    let target = harness.take_worker(SERIAL0).await;
    for _ in 0..200 {
        if harness.device(SERIAL0).close_calls() == 1 {
            break;
        }
        sleep(Duration::from_millis(5)).await;
    }
    let opens = harness.device(SERIAL0).open_calls();
    let closes = harness.device(SERIAL0).close_calls();
    assert_eq!(closes, 1, "the test seam closed the real handle");

    let lending = tokio::spawn({
        let manager = Arc::clone(&harness.manager);
        async move {
            manager
                .lend(
                    Owner::mint(),
                    &lend_params(None, &["serial:0"], "lost-tool"),
                )
                .await
        }
    });
    drop(target.expect_close().await);

    let error = timeout(EVENT_WAIT, lending)
        .await
        .expect("the lease fails instead of hanging")
        .expect("the task")
        .expect_err("no lease without a close acknowledgement");
    assert_eq!(error.kind, ErrorKind::Internal);
    assert!(
        error.message.contains("did not acknowledge"),
        "{}",
        error.message
    );

    let rows = harness
        .manager
        .channels()
        .await
        .expect("the daemon keeps answering");
    assert_eq!(
        rows[0].state,
        ChannelState::Capturing,
        "the slot keeps its pre-lease snapshot"
    );
    harness.manager.reconcile().await;
    assert_eq!(
        harness.device(SERIAL0).open_calls(),
        opens,
        "an unresolved close never reopens the port"
    );
    assert_eq!(
        harness.device(SERIAL0).close_calls(),
        closes,
        "the daemon does not pretend to have closed again"
    );
    assert!(
        target.quiet(Duration::from_millis(100)).await,
        "no further command reaches the unresolved slot"
    );
    let error = harness
        .manager
        .send(None, "serial:0", b"x", false)
        .await
        .expect_err("a reserved channel refuses writes");
    assert_eq!(error.kind, ErrorKind::ChannelLent);
    let error = harness
        .manager
        .attach(None, "serial:0", ChannelTail::Bytes(0))
        .await
        .expect_err("a reserved channel refuses attachments");
    assert_eq!(error.kind, ErrorKind::ChannelLent);
    let error = harness
        .manager
        .lend(Owner::mint(), &lend_params(None, &["serial:0"], "retry"))
        .await
        .expect_err("the unresolved group stays reserved");
    assert_eq!(error.kind, ErrorKind::ChannelLent);

    harness.device(SERIAL1).queue(b"live");
    harness
        .settle_until("unrelated capture continues", |state| {
            history(state, SERIAL1) == b"live"
        })
        .await;
    assert_eq!(
        harness
            .manager
            .read(None, "serial:0", ChannelTail::All)
            .await
            .expect("a frozen read")
            .data
            .decode(),
        Some(b"pre-lease".to_vec())
    );
}

/// A lent channel refuses writes, attachments and attachment input without
/// reaching the port.
pub(super) async fn lent_channels_refuse_send_attach_and_input_without_port_io() {
    let harness = Harness::new("lend-rejections");
    harness.bind().await;
    let mut attached = harness
        .manager
        .attach(None, "serial:0", ChannelTail::Bytes(0))
        .await
        .expect("an attachment before the lease");
    let lent = harness
        .manager
        .lend(Owner::mint(), &lend_params(None, &["serial:0"], "tool"))
        .await
        .expect("a lease");
    assert!(!lent.lease.is_empty());
    let writes = harness.device(SERIAL0).writes();

    let error = harness
        .manager
        .send(None, "serial:0", b"x", true)
        .await
        .expect_err("a write to a lent channel");
    assert_eq!(error.kind, ErrorKind::ChannelLent);
    assert_eq!(
        harness
            .manager
            .input(attached.hw_id(), SERIAL0, b"y", &attached.delivery(),)
            .await
            .expect("the refusal is queued, not answered"),
        AttachmentInput::Refused,
        "attachment input to a lent channel"
    );
    let notice = recv_lease(&mut attached).await;
    assert_eq!(
        notice.phase,
        ChannelLeasePhase::Lent {
            holder: "tool".to_owned(),
        }
    );
    recv_refused(&mut attached).await;
    let error = harness
        .manager
        .attach(None, "serial:0", ChannelTail::All)
        .await
        .expect_err("an attach to a lent channel");
    assert_eq!(error.kind, ErrorKind::ChannelLent);
    assert_eq!(
        harness.device(SERIAL0).writes(),
        writes,
        "no rejected command reaches the port"
    );
}
/// A direct-group lend whose board vanishes while the request waits for the
/// board's package commits on the retained lifecycle once the package lands;
/// the replacement takes over only after the lease is released.
pub(super) async fn board_vanishing_during_the_package_wait() {
    let harness = Harness::new("lend-vanished-during-package-wait");
    harness.bind().await;
    harness.clear_package(HW_ID);
    let mut waiting = harness.packages.waiting.subscribe();
    let owner = Owner::mint();
    let lending = tokio::spawn({
        let manager = Arc::clone(&harness.manager);
        async move {
            manager
                .lend(
                    owner,
                    &lend_params(None, &["serial:0", "serial:1"], "vanished-tool"),
                )
                .await
        }
    });
    waiting
        .changed()
        .await
        .expect("the lease waits for the package");
    assert!(!lending.is_finished(), "the lease is still waiting");

    harness.world.set(Vec::new());
    harness.manager.reconcile().await;
    assert!(
        !lending.is_finished(),
        "the reserved group waits for the package"
    );
    harness.packages.set_document(
        HW_ID,
        &format!(
            r#"{{"model":"{HW_ID}","script":"actions.py","channels":[],"download":{{"targets":[{{"name":"app","command":["prog"]}}]}}}}"#
        ),
    );

    let lent = lending
        .await
        .expect("the task")
        .expect("the acquisition commits on the retained lifecycle");
    assert_eq!(lent.hw_id, HW_ID);
    assert_eq!(lent.channels[0].port, port_for(PORTS, SERIAL0));

    harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("the release");
    harness
        .settle_until("the vanished board is offline", all_offline)
        .await;
}

fn refused_carrier_harness(name: &str) -> Harness {
    let harness = Harness::new(name);
    harness.packages.set_document(
        HW_ID,
        concat!(
            r#"{"model":"front-lock","script":"actions.py","#,
            r#""channels":[{"channel":"serial:0","baud_rate":9600}],"#,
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
    harness
}

/// A lease fails as `config-invalid` naming the document, the channel and the
/// board's reason when the description's `refused` list names a channel that
/// document declares - whatever channel the request itself resolves.
pub(super) async fn a_refused_carrier_fails_the_lease() {
    let harness = refused_carrier_harness("lend-refused-carrier");
    harness.bind().await;

    let error = harness
        .manager
        .lend(
            Owner::mint(),
            &lend_params(Some(HW_ID), &["serial:4"], "burn-tool"),
        )
        .await
        .expect_err("the board refused the carrier the document declares");
    assert_refused_carrier_error(&error);

    let error = harness
        .manager
        .lend(
            Owner::mint(),
            &lend_params(Some(HW_ID), &["serial:0"], "burn-tool"),
        )
        .await
        .expect_err("the document itself declares the refused channel");
    assert_refused_carrier_error(&error);
}

fn assert_refused_carrier_error(error: &DiscoveryError) {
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
    assert_correction_publish_restart_hint(error);
}

/// A refused carrier carries the recovery action: correct the carrier or the
/// resource conflict, publish the corrected package and restart the board.
pub(super) fn assert_correction_publish_restart_hint(error: &DiscoveryError) {
    let hint = error
        .hint
        .as_deref()
        .expect("a refused carrier carries a hint");
    assert!(
        hint.contains("correct the carrier or the resource conflict"),
        "the hint names the correction: {hint}"
    );
    assert!(
        hint.contains("hand device setup") && hint.contains(HW_ID),
        "the hint republishes the corrected package to the board: {hint}"
    );
    assert!(
        hint.contains("restart the board"),
        "the hint restarts the board: {hint}"
    );
}

/// A refused carrier leaves reads of the channels the board still declares
/// unaffected: the refusal is decided for commands that need the document's
/// channels, not for what the board already serves.
pub(super) async fn reading_another_channel_is_unaffected_by_a_refused_carrier() {
    let harness = refused_carrier_harness("lend-refused-read");
    harness.bind().await;

    harness.device(SERIAL0).queue(b"still");
    harness
        .settle_until("the declared channel still captures", |state| {
            history(state, SERIAL0) == b"still"
        })
        .await;
    let read = harness
        .manager
        .read(Some(HW_ID), "serial:0", ChannelTail::All)
        .await
        .expect("a declared channel still reads");
    assert_eq!(read.channel, SERIAL0);
    assert_eq!(read.data.decode(), Some(b"still".to_vec()));
}

/// `channel ls` is unaffected by a refusal: it lists the board's declared
/// channels, the refused channel is absent, and nothing fails.
pub(super) async fn listing_is_unaffected_by_a_refused_carrier() {
    let harness = refused_carrier_harness("lend-refused-listing");
    harness.bind().await;

    let rows = harness.manager.channels().await.expect("the list answers");
    let listed: Vec<String> = rows.iter().map(|row| row.channel.to_string()).collect();
    assert!(
        !listed.iter().any(|channel| channel == "serial:4"),
        "the refused channel is not declared: {listed:?}"
    );
    for channel in ["serial:0", "swd:0"] {
        assert!(
            listed.iter().any(|listed| listed == channel),
            "{channel} stays listed: {listed:?}"
        );
    }
}
