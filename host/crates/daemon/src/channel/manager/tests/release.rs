use super::super::{AttachmentInput, LeaseCycle, Owner, Subscription, ATTACHMENT_QUEUE_BYTES};
use super::harness::{
    all_capturing, all_offline, history, lend_params, port_for, ports_on, recv_bytes, recv_error,
    recv_lease, recv_refused, release_params, settled_states, warning_lines, Harness,
    BOUND_CHANNELS, NEW_PORTS, PORTS, SERIAL0, SERIAL1, SERIAL3,
};
use crate::channel::worker::WorkerCommand;
use crate::test_support::{HW_ID, OTHER_HW_ID};
use hand_contracts::channel::{ChannelLeaseParams, ChannelLeasePhase, ChannelReleaseResult};
use hand_contracts::{ChannelState, ChannelTail, ErrorKind};
use std::sync::Arc;

/// A release returns the recorded result, keeps the ring, and lets same-board
/// capture resume after the unobserved interval.
pub(super) async fn release_ends_the_lease_and_resumes_into_the_same_ring() {
    let harness = Harness::new("release-success");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"before");
    harness
        .settle_until("the pre-lease bytes are captured", |state| {
            history(state, SERIAL0) == b"before"
        })
        .await;
    let owner = Owner::mint();
    let lent = harness
        .manager
        .lend(
            owner,
            &lend_params(None, &["serial:3", "serial:0"], "burn-tool"),
        )
        .await
        .expect("a lease");

    // The external tool owns the ports meanwhile; the daemon sees none of its
    // bytes and invents none of them.
    harness.device(SERIAL0).queue(b"external");
    harness.device(SERIAL0).clear_reads();

    let released = harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("a release");
    assert_eq!(
        released,
        ChannelReleaseResult {
            lease: lent.lease.clone(),
            channels: vec![SERIAL0, SERIAL3],
        }
    );
    // The lease ended; the result does not claim that capture already resumed.
    assert_eq!(
        settled_states(&harness).await,
        [
            ChannelState::Offline,
            ChannelState::Capturing,
            ChannelState::Capturing,
            ChannelState::Offline,
            ChannelState::Capturing,
        ]
    );

    harness.device(SERIAL0).queue(b"after");
    harness
        .settle_until("capture resumes after the gap", |state| {
            history(state, SERIAL0) == b"beforeafter"
        })
        .await;
    harness
        .settle_until("every channel captures again", all_capturing)
        .await;
}

/// Release queues the recovery open before it returns and never waits for the
/// `Opened` event that would turn the channel `capturing`.
pub(super) async fn release_starts_recovery_without_waiting_for_opened() {
    let harness = Harness::new("release-immediate");
    harness.bind().await;
    harness.device(SERIAL1).queue(b"kept");
    harness
        .settle_until("the pre-lease bytes are captured", |state| {
            history(state, SERIAL1) == b"kept"
        })
        .await;
    let target = harness.take_worker(SERIAL1).await;
    let owner = Owner::mint();
    let lending = tokio::spawn({
        let manager = Arc::clone(&harness.manager);
        async move {
            manager
                .lend(owner, &lend_params(None, &["serial:1"], "tool"))
                .await
        }
    });
    let acknowledgement = target.expect_close().await;
    acknowledgement.send(()).expect("the acknowledgement");
    let lent = lending.await.expect("the task").expect("a lease");

    let released = harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("a release");
    assert_eq!(released.channels, vec![SERIAL1]);
    match target.next().await {
        WorkerCommand::Open { port, .. } => {
            assert_eq!(port, port_for(PORTS, SERIAL1));
        }
        other => panic!("expected the recovery open, got {other:?}"),
    }
    assert_eq!(
        harness.rows().await[1].state,
        ChannelState::Offline,
        "release reports the lease ending, not capture resuming"
    );
    assert_eq!(
        harness.history(SERIAL1).await,
        b"kept",
        "the ring survives the lease"
    );
}

/// A full lease cycle delivers the bytes queued before the reservation, both
/// ends of the pause and the recovery bytes in channel order.
pub(super) async fn a_lease_cycle_keeps_bytes_and_notices_in_channel_order() {
    let harness = Harness::new("lease-order");
    harness.bind().await;
    let mut attached = harness
        .manager
        .attach(None, "serial:0", ChannelTail::All)
        .await
        .expect("an attachment before the lease");
    harness.device(SERIAL0).queue(b"pre");
    harness
        .settle_until("the pre-lease bytes are captured", |state| {
            history(state, SERIAL0) == b"pre"
        })
        .await;

    let owner = Owner::mint();
    let lent = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "download"))
        .await
        .expect("a lease");
    assert_eq!(
        recv_bytes(&mut attached).await.as_slice(),
        b"pre",
        "bytes queued before the reservation precede the notice"
    );
    let notice = recv_lease(&mut attached).await;
    assert_eq!(notice.dut, HW_ID);
    assert_eq!(notice.channel, SERIAL0);
    assert_eq!(
        notice.phase,
        ChannelLeasePhase::Lent {
            holder: "download".to_owned(),
        }
    );

    harness.device(SERIAL0).hold_open();
    let released = harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("a release");
    assert_eq!(released.channels, vec![SERIAL0]);
    assert_eq!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Released
    );
    assert!(
        attached
            .try_recv()
            .expect("the attachment waits for capture")
            .is_none(),
        "a release is not a recovery"
    );

    harness.device(SERIAL0).release_open();
    harness
        .settle_until("capture resumes after the lease", all_capturing)
        .await;
    assert_eq!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Resumed
    );

    harness.device(SERIAL0).queue(b"after");
    harness
        .settle_until("the recovery bytes are captured", |state| {
            history(state, SERIAL0) == b"preafter"
        })
        .await;
    assert_eq!(
        recv_bytes(&mut attached).await.as_slice(),
        b"after",
        "recovery bytes follow the resumed notice"
    );
    assert!(
        attached.try_recv().expect("the attachment stays").is_none(),
        "one notice per transition"
    );
}

/// A failed recovery open leaves the attachment waiting, and exactly one
/// `resumed` follows the attempt that finally captures.
pub(super) async fn recovery_announces_resumed_only_when_capture_returns() {
    let harness = Harness::new("lease-recovery-retry");
    harness.bind().await;
    let mut attached = harness
        .manager
        .attach(None, "serial:0", ChannelTail::Bytes(0))
        .await
        .expect("an attachment");
    let owner = Owner::mint();
    let lent = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "tool"))
        .await
        .expect("a lease");
    assert!(matches!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Lent { .. }
    ));

    harness.device(SERIAL0).fail_open("the port is busy");
    harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("a release");
    assert_eq!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Released
    );
    harness.settle_offline(SERIAL0).await;
    assert!(
        attached
            .try_recv()
            .expect("a failed open keeps the attachment")
            .is_none(),
        "a failed open is not a recovery"
    );

    harness.device(SERIAL0).allow_open();
    harness.manager.reconcile().await;
    harness
        .settle_until("capture resumes through the retry", all_capturing)
        .await;
    assert_eq!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Resumed
    );
    assert!(
        attached.try_recv().expect("the attachment stays").is_none(),
        "one resumed notice for the completed lease"
    );
}

/// An attachment accepted after the lease ended starts idle and receives no
/// retrospective notice when the ordinary recovery later captures.
pub(super) async fn an_attachment_accepted_after_release_gets_no_retrospective_notice() {
    let harness = Harness::new("lease-late-attach");
    harness.bind().await;
    let owner = Owner::mint();
    let lent = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "tool"))
        .await
        .expect("a lease");
    harness.device(SERIAL0).hold_open();
    harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("a release");

    let mut late = harness
        .manager
        .attach(None, "serial:0", ChannelTail::All)
        .await
        .expect("an attachment on the recovering channel");
    assert_eq!(late.replay(), b"", "the lease window captured no bytes");

    harness.device(SERIAL0).release_open();
    harness
        .settle_until("capture resumes for the late attachment", all_capturing)
        .await;
    assert!(
        late.try_recv()
            .expect("the late attachment stays")
            .is_none(),
        "a lease it never observed is not announced to it"
    );

    harness.device(SERIAL0).queue(b"live");
    harness
        .settle_until("the late attachment receives capture", |state| {
            history(state, SERIAL0) == b"live"
        })
        .await;
    assert_eq!(recv_bytes(&mut late).await.as_slice(), b"live");
}

/// A replacement board ends the waiting attachment instead of announcing a
/// recovery the original hardware never performed.
pub(super) async fn a_replacement_board_ends_the_waiting_attachment() {
    let harness = Harness::new("lease-replacement-attach");
    harness.bind().await;
    let mut attached = harness
        .manager
        .attach(None, "serial:0", ChannelTail::All)
        .await
        .expect("an attachment");
    let owner = Owner::mint();
    let lent = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "tool"))
        .await
        .expect("a lease");
    assert!(matches!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Lent { .. }
    ));
    harness.device(SERIAL0).fail_open("the port is busy");
    harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("a release");
    assert_eq!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Released
    );

    harness.world.set(ports_on(OTHER_HW_ID, NEW_PORTS));
    harness.manager.reconcile().await;
    let error = recv_error(&mut attached).await;
    assert_eq!(
        error.kind,
        ErrorKind::ChannelOffline,
        "the replaced board ends the attachment instead of resuming it"
    );
    assert_eq!(
        harness.history(SERIAL0).await,
        b"",
        "the replacement board inherits no history"
    );
}

/// A refusal is queued once per continuous pause: repeated input, a missed
/// recovery and a fresh pause after recovery each announce themselves once.
pub(super) async fn refusals_are_queued_once_per_pause() {
    let harness = Harness::new("input-refused-once");
    harness.bind().await;
    let mut attached = harness
        .manager
        .attach(None, "serial:0", ChannelTail::All)
        .await
        .expect("an attachment");
    harness.device(SERIAL0).hold_open();

    let owner = Owner::mint();
    let lent = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "tool"))
        .await
        .expect("a lease");
    assert!(matches!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Lent { .. }
    ));
    for _ in 0..3 {
        assert_eq!(
            harness
                .manager
                .input(attached.hw_id(), SERIAL0, b"typed", &attached.delivery(),)
                .await
                .expect("a refusal is queued, not answered"),
            AttachmentInput::Refused
        );
    }
    recv_refused(&mut attached).await;
    assert!(
        attached.try_recv().expect("the attachment stays").is_none(),
        "one refusal answers a whole pause"
    );

    harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("a release");
    assert_eq!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Released
    );
    assert_eq!(
        harness
            .manager
            .input(attached.hw_id(), SERIAL0, b"still", &attached.delivery(),)
            .await
            .expect("a refusal is queued, not answered"),
        AttachmentInput::Refused
    );
    assert!(
        attached.try_recv().expect("the attachment waits").is_none(),
        "a release continues the same pause instead of opening a new one"
    );

    harness.device(SERIAL0).release_open();
    harness
        .settle_until("capture resumes after the lease", all_capturing)
        .await;
    assert_eq!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Resumed
    );

    harness.world.set(Vec::new());
    harness.manager.reconcile().await;
    harness
        .settle_until("the board is offline again", all_offline)
        .await;
    assert_eq!(
        harness
            .manager
            .input(attached.hw_id(), SERIAL0, b"later", &attached.delivery(),)
            .await
            .expect("a refusal is queued, not answered"),
        AttachmentInput::Refused
    );
    recv_refused(&mut attached).await;
    assert!(
        attached.try_recv().expect("the attachment stays").is_none(),
        "a later pause has its own first refusal"
    );
}

/// Repeated notices on a quiet channel are bounded by their serialized size,
/// so a client that stops reading notices cannot accumulate them for free.
pub(super) async fn notice_only_delivery_is_bounded() {
    let subscription = Subscription::new(0);
    let phases = [
        (
            LeaseCycle::Lent,
            ChannelLeasePhase::Lent {
                holder: "download".to_owned(),
            },
        ),
        (LeaseCycle::Recovering, ChannelLeasePhase::Released),
        (LeaseCycle::Idle, ChannelLeasePhase::Resumed),
    ];
    let mut announced = 0usize;
    loop {
        let (next, phase) = &phases[announced % phases.len()];
        subscription.announce(
            *next,
            ChannelLeaseParams {
                dut: HW_ID.to_owned(),
                channel: SERIAL0,
                phase: phase.clone(),
            },
        );
        announced += 1;
        let queue = subscription.lock();
        if let Some(error) = &queue.closed {
            assert_eq!(error.kind, ErrorKind::ChannelClientTooSlow);
            assert!(
                queue.items.is_empty(),
                "a closed queue discards its notices"
            );
            assert!(queue.queued <= ATTACHMENT_QUEUE_BYTES);
            break;
        }
        assert!(
            queue.queued <= ATTACHMENT_QUEUE_BYTES,
            "queued notices stay inside the bound"
        );
        assert!(
            announced < ATTACHMENT_QUEUE_BYTES,
            "a zero-byte notice flood would never fill the bound"
        );
    }
    assert!(
        announced > phases.len(),
        "the cycle has to announce more than one round"
    );
}

/// A repeated release replays its own result and never ends a newer lease.
pub(super) async fn repeated_release_replays_its_result_without_ending_a_newer_lease() {
    let harness = Harness::new("release-repeat");
    harness.bind().await;
    harness.device(SERIAL0).fail_open("the port is busy");
    let mut attached = harness
        .manager
        .attach(None, "serial:0", ChannelTail::All)
        .await
        .expect("an attachment");
    let owner = Owner::mint();
    let first = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "first-tool"))
        .await
        .expect("a first lease");
    assert!(matches!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Lent { .. }
    ));
    let released = harness
        .manager
        .release(owner, &release_params(&first.lease))
        .await
        .expect("a first release");
    assert_eq!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Released
    );

    // The channel is free again, under a token that cannot be confused with
    // the recorded one.
    let second = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "second-tool"))
        .await
        .expect("a second lease");
    assert_ne!(first.lease, second.lease);
    assert!(matches!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Lent { .. }
    ));

    let replay = harness
        .manager
        .release(owner, &release_params(&first.lease))
        .await
        .expect("the recorded result");
    assert_eq!(replay, released);
    assert!(
        attached
            .try_recv()
            .expect("the replay leaves the attachment alone")
            .is_none(),
        "a replay is not a second lifecycle event"
    );
    assert_eq!(
        harness.rows().await[0].state,
        ChannelState::Lent,
        "the replay leaves the newer lease alone"
    );
    assert!(
        attached
            .try_recv()
            .expect("the failed recovery announces nothing")
            .is_none(),
        "a superseded recovery is not announced"
    );
    let error = harness
        .manager
        .send(None, "serial:0", b"x", false)
        .await
        .expect_err("the newer lease still owns the channel");
    assert_eq!(error.kind, ErrorKind::ChannelLent);

    let second_release = harness
        .manager
        .release(owner, &release_params(&second.lease))
        .await
        .expect("the second release");
    assert_eq!(second_release.lease, second.lease);
    assert_eq!(second_release.channels, vec![SERIAL0]);
    assert_eq!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Released,
        "the second lease ends with its own released notice"
    );

    harness.settle_offline(SERIAL0).await;
    harness.device(SERIAL0).allow_open();
    harness.manager.reconcile().await;
    harness
        .settle_until("the latest lease recovers", all_capturing)
        .await;
    assert_eq!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Resumed
    );
    assert!(
        attached.try_recv().expect("the attachment stays").is_none(),
        "a superseded open announces nothing"
    );
}

/// Foreign, unknown and empty tokens change nothing, and an idle owner keeps
/// its lease because there is no timer.
pub(super) async fn release_rejects_foreign_and_unknown_tokens_without_side_effects() {
    let harness = Harness::new("release-reject");
    harness.bind().await;
    let owner = Owner::mint();
    let lent = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:2"], "tool"))
        .await
        .expect("a lease");
    let opens: Vec<usize> = BOUND_CHANNELS
        .iter()
        .map(|&channel| harness.device(channel).open_calls())
        .collect();

    let error = harness
        .manager
        .release(Owner::mint(), &release_params(&lent.lease))
        .await
        .expect_err("another connection cannot release an active lease");
    assert_eq!(error.kind, ErrorKind::ChannelLent);
    let error = harness
        .manager
        .release(owner, &release_params("lease-00000000000000ff"))
        .await
        .expect_err("an unknown token");
    assert_eq!(error.kind, ErrorKind::InvalidRequest);
    let error = harness
        .manager
        .release(owner, &release_params(""))
        .await
        .expect_err("an empty token");
    assert_eq!(error.kind, ErrorKind::InvalidRequest);

    assert_eq!(harness.rows().await[2].state, ChannelState::Lent);
    assert_eq!(
        BOUND_CHANNELS
            .iter()
            .map(|&channel| harness.device(channel).open_calls())
            .collect::<Vec<_>>(),
        opens,
        "a rejected release touches no port"
    );
    assert!(
        !harness.log().contains("lease-released"),
        "a rejected release is not a lease event"
    );

    for _ in 0..3 {
        harness.manager.reconcile().await;
    }
    assert_eq!(
        harness.rows().await[2].state,
        ChannelState::Lent,
        "time passing does not end a connected owner's lease"
    );

    harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("the owner's own release");
}

/// Shutdown cleanup ends the lease for its attachments without claiming a
/// recovery: no port is opened and no `resumed` is announced.
pub(super) async fn shutdown_cleanup_announces_no_recovery() {
    let harness = Harness::new("lease-shutdown");
    harness.bind().await;
    let mut attached = harness
        .manager
        .attach(None, "serial:0", ChannelTail::All)
        .await
        .expect("an attachment");
    let guard = harness.manager.connection_guard();
    let owner = guard.owner();
    harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "tool"))
        .await
        .expect("a lease");
    assert!(matches!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Lent { .. }
    ));

    let opens: Vec<usize> = BOUND_CHANNELS
        .iter()
        .map(|&channel| harness.device(channel).open_calls())
        .collect();
    harness.manager.begin_shutdown();
    drop(guard);
    assert_eq!(harness.manager.release_queued_owners().await, 1);
    assert_eq!(
        recv_lease(&mut attached).await.phase,
        ChannelLeasePhase::Released,
        "cleanup still tells the attachment that ownership ended"
    );
    assert!(
        attached
            .try_recv()
            .expect("the attachment waits for a capture that will not come")
            .is_none(),
        "shutdown is not recovery"
    );
    assert_eq!(
        BOUND_CHANNELS
            .iter()
            .map(|&channel| harness.device(channel).open_calls())
            .collect::<Vec<_>>(),
        opens,
        "shutdown cleanup opens no port"
    );
    assert_eq!(
        harness.rows().await[0].state,
        ChannelState::Offline,
        "the released slot waits at its offline recovery point"
    );
}

/// Lease lines carry the token, board, canonical channels and escaped holder,
/// and say whether the owner released or its connection ended.
pub(super) async fn lease_lifecycle_is_logged_with_an_escaped_holder() {
    let harness = Harness::new("release-log");
    harness.bind().await;
    let guard = harness.manager.connection_guard();
    let owner = guard.owner();
    let holder = "burn \"tool\"\nsecond line";
    let lent = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:3", "serial:0"], holder))
        .await
        .expect("a lease");
    let log = harness.log();
    let acquired = log
        .lines()
        .find(|line| line.contains("channel.lease-acquired"))
        .expect("an acquire line");
    assert!(
        acquired.contains(&format!("lease={}", lent.lease)),
        "{acquired}"
    );
    assert!(acquired.contains(&format!("hw_id={HW_ID}")), "{acquired}");
    assert!(
        acquired.contains("channels=serial:0,serial:3"),
        "{acquired}"
    );
    assert!(
        acquired.contains("holder=\"burn \\\"tool\\\"\\nsecond line\""),
        "{acquired}"
    );
    assert!(!acquired.contains("reason="), "{acquired}");
    assert_eq!(
        log.lines()
            .filter(|line| line.contains("channel.lease-"))
            .count(),
        1,
        "one line per event, so a holder cannot forge another: {log}"
    );

    harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("a release");
    let log = harness.log();
    let released = log
        .lines()
        .find(|line| line.contains("channel.lease-released"))
        .expect("a release line");
    assert!(released.contains("reason=explicit"), "{released}");
    assert!(
        released.contains("channels=serial:0,serial:3"),
        "{released}"
    );
    assert!(
        released.contains("holder=\"burn \\\"tool\\\"\\nsecond line\""),
        "{released}"
    );

    // The abort path names its own reason.
    let second = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:1"], "second-tool"))
        .await
        .expect("a second lease");
    drop(guard);
    harness.manager.reconcile().await;
    let log = harness.log();
    let closed = log
        .lines()
        .find(|line| {
            line.contains("channel.lease-released") && line.contains("reason=connection-closed")
        })
        .expect("a connection-closed line");
    assert!(
        closed.contains(&format!("lease={}", second.lease)),
        "{closed}"
    );
    assert!(closed.contains("holder=\"second-tool\""), "{closed}");
}

/// A broken package never traps a lease and never reopens its port.
pub(super) async fn release_through_a_configuration_failure_still_ends_the_lease() {
    let harness = Harness::new("release-config-failure");
    harness.bind().await;
    let owner = Owner::mint();
    let lent = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "tool"))
        .await
        .expect("a lease");
    let opens = harness.device(SERIAL0).open_calls();
    harness.set_broken_package(HW_ID);
    harness.manager.reconcile().await;
    assert_eq!(
        harness.rows().await[0].state,
        ChannelState::Lent,
        "a broken package does not disturb a lent slot"
    );

    let released = harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("a release through the broken package");
    assert_eq!(released.channels, vec![SERIAL0]);
    // The re-applied defaults are a valid binding, so the release recovers
    // into them instead of staying offline.
    harness
        .settle_until(
            "the released channel recovers into the defaults",
            all_capturing,
        )
        .await;
    assert!(
        harness.device(SERIAL0).open_calls() > opens,
        "a release opens the port again"
    );
    assert_eq!(
        warning_lines(&harness),
        Vec::<String>::new(),
        "a broken package is never a warning"
    );
    assert_eq!(
        harness
            .manager
            .channels()
            .await
            .expect("the commands keep answering")
            .len(),
        BOUND_CHANNELS.len()
    );
}
