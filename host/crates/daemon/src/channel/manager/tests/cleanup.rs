use super::super::Owner;
use super::harness::{
    history, lend_params, release_params, settled_states, states, Harness, BOUND_CHANNELS,
    EVENT_WAIT, SERIAL0,
};
use crate::channel::worker::WorkerCommand;
use hand_contracts::{ChannelState, ChannelTail, ErrorKind};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::timeout;

/// A connection that ends releases every lease it held, and no other owner's.
pub(super) async fn connection_cleanup_releases_only_that_owners_leases() {
    let harness = Harness::new("release-cleanup");
    harness.bind().await;
    let guard = harness.manager.connection_guard();
    let owner = guard.owner();
    let first = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "tool"))
        .await
        .expect("a first lease");
    let second = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:2", "serial:3"], "tool"))
        .await
        .expect("a second lease");
    let other = Owner::mint();
    let kept = harness
        .manager
        .lend(other, &lend_params(None, &["serial:1"], "other-tool"))
        .await
        .expect("another connection's lease");

    // Dropping the guard only queues the owner; the release is asynchronous.
    drop(guard);
    assert_eq!(
        settled_states(&harness).await,
        [
            ChannelState::Lent,
            ChannelState::Lent,
            ChannelState::Lent,
            ChannelState::Lent,
            ChannelState::Capturing,
        ],
        "the drop itself changes nothing"
    );
    harness.manager.reconcile().await;
    assert_eq!(
        settled_states(&harness).await,
        [
            ChannelState::Offline,
            ChannelState::Lent,
            ChannelState::Offline,
            ChannelState::Offline,
            ChannelState::Capturing,
        ]
    );
    harness
        .settle_until("the released channels recover", |state| {
            states(state)
                == [
                    ChannelState::Capturing,
                    ChannelState::Lent,
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                ]
        })
        .await;

    // The other owner's lease, and the gone owner's token from its point of
    // view, stay exactly as they were.
    let error = harness
        .manager
        .release(other, &release_params(&first.lease))
        .await
        .expect_err("another owner's token is unknown here");
    assert_eq!(error.kind, ErrorKind::InvalidRequest);
    harness
        .manager
        .release(other, &release_params(&kept.lease))
        .await
        .expect("the other owner's own lease");
    for token in [&first.lease, &second.lease] {
        let replay = harness
            .manager
            .release(owner, &release_params(token))
            .await
            .expect("a recorded result");
        assert_eq!(&replay.lease, token);
    }

    let log = harness.log();
    assert_eq!(
        log.lines()
            .filter(|line| line.contains("channel.lease-released"))
            .count(),
        3,
        "{log}"
    );
    assert_eq!(
        log.lines()
            .filter(|line| line.contains("reason=connection-closed"))
            .count(),
        2,
        "{log}"
    );
    assert_eq!(
        log.lines()
            .filter(|line| line.contains("reason=explicit"))
            .count(),
        1,
        "{log}"
    );
}

/// A connection that ends during acquisition leaves the group reserved while
/// closure is unproven, then rolls it back instead of committing a lease.
pub(super) async fn connection_cleanup_during_acquisition_rolls_the_group_back() {
    let harness = Harness::new("release-pending");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"pre-lease");
    harness
        .settle_until("the pre-lease bytes are captured", |state| {
            history(state, SERIAL0) == b"pre-lease"
        })
        .await;
    let mut attached = harness
        .manager
        .attach(None, "serial:0", ChannelTail::All)
        .await
        .expect("an attachment");
    let target = harness.take_worker(SERIAL0).await;
    let guard = harness.manager.connection_guard();
    let owner = guard.owner();
    let lending = tokio::spawn({
        let manager = Arc::clone(&harness.manager);
        async move {
            manager
                .lend(owner, &lend_params(None, &["serial:0"], "gone-tool"))
                .await
        }
    });
    let acknowledgement = target.expect_close().await;

    // The connection ends while the acquisition still waits for its ack.
    drop(guard);
    harness.manager.reconcile().await;
    assert_eq!(
        harness.rows().await[0].state,
        ChannelState::Capturing,
        "no partial lent group is published"
    );
    assert!(
        target.quiet(Duration::from_millis(100)).await,
        "nothing reopens a port whose closure is unproven"
    );
    let error = harness
        .manager
        .send(None, "serial:0", b"x", false)
        .await
        .expect_err("the group stays reserved");
    assert_eq!(error.kind, ErrorKind::ChannelLent);

    // With the acknowledgement in, the acquisition rolls back and the port
    // recovers instead of staying reserved forever.
    acknowledgement.send(()).expect("the acknowledgement");
    let error = timeout(EVENT_WAIT, lending)
        .await
        .expect("the acquisition finishes")
        .expect("the task")
        .expect_err("no lease is committed");
    assert_eq!(error.kind, ErrorKind::Internal);
    assert!(error.message.contains("rolled back"), "{}", error.message);
    match target.next().await {
        WorkerCommand::Open { .. } => {}
        other => panic!("expected the recovery open, got {other:?}"),
    }
    let error = harness
        .manager
        .send(None, "serial:0", b"x", false)
        .await
        .expect_err("the recovery open is still pending");
    assert_eq!(error.kind, ErrorKind::ChannelOffline);
    assert_eq!(
        harness.history(SERIAL0).await,
        b"pre-lease",
        "the ring survives the rolled-back acquisition"
    );
    assert_eq!(
        attached.replay(),
        b"pre-lease",
        "the attachment keeps the bytes it was already issued"
    );
    assert!(
        attached
            .try_recv()
            .expect("an uncommitted acquisition leaves the attachment usable")
            .is_none(),
        "no lifecycle notice is invented for an uncommitted acquisition"
    );
}

/// The queued-closure drain releases leases without recovering by itself.
///
/// The server calls this after draining connection tasks, so an aborted
/// connection's cleanup is deterministic instead of waiting for the next
/// reconciliation - and a cleanup on its own never opens a port.
pub(super) async fn queued_owner_closures_are_released_without_recovering() {
    let harness = Harness::new("release-queued");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"pre");
    harness
        .settle_until("the pre-lease bytes are captured", |state| {
            history(state, SERIAL0) == b"pre"
        })
        .await;
    let guard = harness.manager.connection_guard();
    let owner = guard.owner();
    let lent = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "queued-tool"))
        .await
        .expect("a lease");
    let opens: Vec<usize> = BOUND_CHANNELS
        .iter()
        .map(|&channel| harness.device(channel).open_calls())
        .collect();

    // Only the guard's drop happened: the queue holds the owner, nothing more.
    drop(guard);
    assert_eq!(
        settled_states(&harness).await,
        [
            ChannelState::Lent,
            ChannelState::Capturing,
            ChannelState::Capturing,
            ChannelState::Capturing,
            ChannelState::Capturing,
        ],
        "queueing the owner changes nothing yet"
    );
    assert_eq!(
        harness.manager.release_queued_owners().await,
        1,
        "the queued owner is released on demand"
    );
    assert_eq!(
        harness.manager.release_queued_owners().await,
        0,
        "the queue is empty afterwards"
    );

    let rows = harness.rows().await;
    assert_eq!(rows[0].state, ChannelState::Offline, "the lease ended");
    assert_eq!(
        BOUND_CHANNELS
            .iter()
            .map(|&channel| harness.device(channel).open_calls())
            .collect::<Vec<_>>(),
        opens,
        "releasing a queued owner opens nothing"
    );
    assert_eq!(
        harness.history(SERIAL0).await,
        b"pre",
        "the pre-lease ring is retained"
    );
    let log = harness.log();
    assert!(
        log.lines()
            .any(|line| line.contains("channel.lease-released")
                && line.contains(&format!("lease={}", lent.lease))
                && line.contains("reason=connection-closed")),
        "{log}"
    );

    // Recovery is still a reconciliation's job: the next pass resumes capture.
    harness.manager.reconcile().await;
    harness
        .settle_until("the released channel recovers", |state| {
            states(state)[0] == ChannelState::Capturing
        })
        .await;
}

/// Lease cleanup during shutdown never opens a port again.
pub(super) async fn shutdown_cleanup_never_reopens_a_port() {
    let harness = Harness::new("release-shutdown");
    harness.bind().await;
    let mut guard = harness.manager.connection_guard();
    harness
        .manager
        .lend(
            guard.owner(),
            &lend_params(None, &["serial:0"], "shutdown-tool"),
        )
        .await
        .expect("a lease");
    harness.manager.begin_shutdown();
    let opens: Vec<usize> = BOUND_CHANNELS
        .iter()
        .map(|&channel| harness.device(channel).open_calls())
        .collect();
    let closes: Vec<usize> = BOUND_CHANNELS
        .iter()
        .map(|&channel| harness.device(channel).close_calls())
        .collect();

    // The normal cleanup path: the server awaits this, then disarms the guard.
    assert_eq!(harness.manager.release_owner(guard.owner()).await, 1);
    guard.disarm();
    let rows = harness.rows().await;
    assert_eq!(rows[0].state, ChannelState::Offline, "the lease ends");
    assert!(
        rows[0]
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("stopping")),
        "{:?}",
        rows[0].detail
    );
    assert_eq!(
        BOUND_CHANNELS
            .iter()
            .map(|&channel| harness.device(channel).open_calls())
            .collect::<Vec<_>>(),
        opens,
        "shutdown cleanup opens nothing"
    );
    assert_eq!(
        BOUND_CHANNELS
            .iter()
            .map(|&channel| harness.device(channel).close_calls())
            .collect::<Vec<_>>(),
        closes,
        "the already closed fd is not closed again"
    );

    // The abort path is suppressed the same way.
    let aborted = harness.manager.connection_guard();
    harness
        .manager
        .lend(
            aborted.owner(),
            &lend_params(None, &["serial:1"], "aborted-tool"),
        )
        .await
        .expect("a lease on another channel");
    drop(aborted);
    for _ in 0..2 {
        harness.manager.reconcile().await;
    }
    assert_eq!(harness.rows().await[1].state, ChannelState::Offline);
    assert_eq!(
        BOUND_CHANNELS
            .iter()
            .map(|&channel| harness.device(channel).open_calls())
            .collect::<Vec<_>>(),
        opens,
        "queued cleanup during shutdown opens nothing either"
    );
}
