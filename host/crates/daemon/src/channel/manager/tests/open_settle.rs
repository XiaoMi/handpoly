use super::super::Owner;
use super::harness::{
    all_capturing, lend_params, release_params, Harness, BOUND_CHANNELS, EVENT_WAIT,
    NO_WAIT_MARGIN, OPEN_SETTLE, POLL_INTERVAL, SERIAL0, SERIAL1, WAIT_FLOOR,
};
use hand_contracts::{ChannelState, ChannelTail, ErrorKind};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::time::{sleep, timeout};

/// A cold start reports the opens it is waiting for, not the race they lose.
///
/// The background loop owns the event receiver here, exactly as in the
/// daemon: nothing drains events for the command, so only the command's own
/// wait can turn the first opens into `capturing` rows.
pub(super) async fn cold_start_waits_for_the_first_opens_and_lists_capturing() {
    let harness = Harness::new("cold-start-waits");
    harness.hold_opens();
    let background = Arc::clone(&harness.manager)
        .spawn_background(POLL_INTERVAL)
        .await;
    harness.complete();
    let listing = tokio::spawn({
        let manager = Arc::clone(&harness.manager);
        async move { manager.list(None).await }
    });
    harness.wait_for_open_attempts().await;
    // Well inside the bound, an unfixed manager has already answered - with
    // five `offline` rows.
    sleep(Duration::from_millis(50)).await;
    assert!(
        !listing.is_finished(),
        "the list must wait for the opens in flight instead of reporting them offline"
    );
    harness.release_opens();
    let list = timeout(EVENT_WAIT, listing)
        .await
        .expect("the list returns once every open landed")
        .expect("the listing task")
        .expect("a listing");
    background.abort();
    assert_eq!(list.channels.len(), BOUND_CHANNELS.len());
    for entry in &list.channels {
        assert_eq!(
            entry.state,
            ChannelState::Capturing,
            "{} was reported before its open settled",
            entry.channel
        );
    }
}

/// An attempt that neither opens nor fails costs one command one bound.
pub(super) async fn an_open_that_never_answers_returns_offline_within_the_bound() {
    let harness = Harness::new("cold-start-never-answers");
    harness.hold_opens();
    let background = Arc::clone(&harness.manager)
        .spawn_background(POLL_INTERVAL)
        .await;
    harness.complete();
    let started = Instant::now();
    let listing = tokio::spawn({
        let manager = Arc::clone(&harness.manager);
        async move { manager.list(None).await }
    });
    harness.wait_for_open_attempts().await;
    sleep(Duration::from_millis(50)).await;
    assert!(
        !listing.is_finished(),
        "the list must wait while the open attempt is in flight"
    );
    // The gate never moves: only the bound can end this wait.
    let list = timeout(OPEN_SETTLE + Duration::from_millis(400), listing)
        .await
        .expect("the bound ends the wait without the gate moving")
        .expect("the listing task")
        .expect("a listing");
    let elapsed = started.elapsed();
    background.abort();
    assert!(
        elapsed <= OPEN_SETTLE + Duration::from_millis(400),
        "the answer sits out the bound: {elapsed:?}"
    );
    assert_eq!(list.channels.len(), BOUND_CHANNELS.len());
    for entry in &list.channels {
        assert_eq!(entry.state, ChannelState::Offline);
    }
    harness.release_opens();
}

/// A failed open ends the wait at once and keeps its reason.
pub(super) async fn a_failed_open_is_not_masked_by_the_wait() {
    const FAILURE: &str = "the port was revoked mid-open";
    let harness = Harness::new("failed-open-not-masked");
    harness.hold_opens();
    for &channel in BOUND_CHANNELS {
        harness.device(channel).fail_open(FAILURE);
    }
    let background = Arc::clone(&harness.manager)
        .spawn_background(POLL_INTERVAL)
        .await;
    harness.complete();
    let listing = tokio::spawn({
        let manager = Arc::clone(&harness.manager);
        async move { manager.list(None).await }
    });
    harness.wait_for_open_attempts().await;
    sleep(Duration::from_millis(50)).await;
    assert!(
        !listing.is_finished(),
        "the list must not answer before the attempt settles"
    );
    // Clocked from the release rather than from before the observation sleep:
    // what is asserted is that the failure ends the wait here, well before the
    // bound, not that the whole case is quick.
    let released = Instant::now();
    harness.release_opens();
    let list = timeout(EVENT_WAIT, listing)
        .await
        .expect("the list returns at the failure")
        .expect("the listing task")
        .expect("a listing");
    let elapsed = released.elapsed();
    background.abort();
    assert!(
        elapsed < OPEN_SETTLE,
        "a failed open must not sit out the bound: {elapsed:?}"
    );
    assert_eq!(list.channels.len(), BOUND_CHANNELS.len());
    for entry in &list.channels {
        assert_eq!(entry.state, ChannelState::Offline);
    }
    // `channel.list` carries no detail member; the rows the daemon keeps - the
    // ones `channels()` reports - still name the failure.
    for row in harness.rows().await {
        assert_eq!(row.state, ChannelState::Offline);
        assert_eq!(row.detail.as_deref(), Some(FAILURE));
    }
}

/// Nothing in flight means nothing to wait for: steady state pays no latency.
pub(super) async fn a_steady_state_reconciliation_adds_no_wait() {
    let harness = Harness::new("steady-state-no-wait");
    let background = Arc::clone(&harness.manager)
        .spawn_background(POLL_INTERVAL)
        .await;
    harness.complete();
    harness
        .wait_until("five channels capture", all_capturing)
        .await;
    let opens = BOUND_CHANNELS
        .iter()
        .map(|&channel| harness.device(channel).open_calls())
        .collect::<Vec<_>>();
    for _ in 0..2 {
        let started = Instant::now();
        let list = harness.manager.list(None).await.expect("a listing");
        let elapsed = started.elapsed();
        // A steady-state listing must wait for nothing, so it is held to the
        // no-wait budget rather than to the bound: the bound would also pass
        // for a wait that ran out on an open this pass never had.
        assert!(
            elapsed < NO_WAIT_MARGIN,
            "a steady-state listing waits for nothing: {elapsed:?}"
        );
        assert_eq!(list.channels.len(), BOUND_CHANNELS.len());
        for entry in &list.channels {
            assert_eq!(entry.state, ChannelState::Capturing);
        }
    }
    for (channel, before) in BOUND_CHANNELS.iter().copied().zip(opens) {
        assert_eq!(
            harness.device(channel).open_calls(),
            before,
            "{channel} must not reopen"
        );
    }
    background.abort();
}

/// A release answers its lease, not the recovery opens it started.
pub(super) async fn release_recovery_does_not_wait_for_opens() {
    let harness = Harness::new("release-recovery-no-wait");
    let background = Arc::clone(&harness.manager)
        .spawn_background(POLL_INTERVAL)
        .await;
    harness.complete();
    harness
        .wait_until("five channels capture", all_capturing)
        .await;

    let owner = Owner::mint();
    let lent = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "tool"))
        .await
        .expect("a lease");
    let device = harness.device(SERIAL0);
    let opens = device.open_calls();
    // The lease ended the capture session, so the next open is recovery's.
    device.hold_open();
    let started = Instant::now();
    let released = harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("a release");
    let elapsed = started.elapsed();
    assert_eq!(released.channels, vec![SERIAL0]);
    // The release must answer without waiting for its recovery opens, so it is
    // held to the no-wait budget rather than to the bound.
    assert!(
        elapsed < NO_WAIT_MARGIN,
        "release must not wait for its recovery opens: {elapsed:?}"
    );
    for _ in 0..400 {
        if device.open_calls() > opens {
            break;
        }
        sleep(Duration::from_millis(5)).await;
    }
    assert!(
        device.open_calls() > opens,
        "the recovery open was dispatched before the release answered"
    );
    device.release_open();
    background.abort();
}

/// A read of history answers while an open is in flight; its bytes do not
/// depend on the port's state. Attach and lend share this entry point.
pub(super) async fn a_read_does_not_wait_for_an_open_in_flight() {
    let harness = Harness::new("read-no-wait");
    harness.hold_opens();
    let background = Arc::clone(&harness.manager)
        .spawn_background(POLL_INTERVAL)
        .await;
    harness.complete();
    let reading = tokio::spawn({
        let manager = Arc::clone(&harness.manager);
        async move { manager.read(None, "serial:0", ChannelTail::All).await }
    });
    harness.wait_for_open_attempts().await;
    // The no-wait budget, not the bound: a read that performed the wait would
    // sit on the gated open until the bound expired.
    let read = timeout(NO_WAIT_MARGIN, reading)
        .await
        .expect("a read performs no open-settle wait")
        .expect("the read task")
        .expect("a read");
    assert_eq!(read.channel, SERIAL0);
    assert_eq!(read.data.decode(), Some(Vec::new()));
    // The state-reporting answers of this same gated cold start are the ones
    // that wait; `cold_start_waits_for_the_first_opens_and_lists_capturing`
    // holds them to it, so this guard keeps its answer out of that wait.
    harness.release_opens();
    background.abort();
}

/// A `send` waits for the cold-start opens like the state-reporting answers,
/// then writes into the port that opened.
pub(super) async fn a_send_waits_for_the_cold_start_opens_and_then_writes() {
    let harness = Harness::new("send-cold-start-waits");
    harness.hold_opens();
    let background = Arc::clone(&harness.manager)
        .spawn_background(POLL_INTERVAL)
        .await;
    harness.complete();
    let sending = tokio::spawn({
        let manager = Arc::clone(&harness.manager);
        async move { manager.send(None, "serial:0", b"hello", false).await }
    });
    harness.wait_for_open_attempts().await;
    sleep(Duration::from_millis(50)).await;
    assert!(
        !sending.is_finished(),
        "a send waits for the opens in flight before it checks the channel"
    );
    harness.release_opens();
    let sent = timeout(EVENT_WAIT, sending)
        .await
        .expect("the send returns once every open landed")
        .expect("the send task")
        .expect("a send");
    background.abort();
    assert_eq!(sent.channel, SERIAL0);
    assert_eq!(sent.sent, 5);
    assert_eq!(harness.device(SERIAL0).writes(), vec![b"hello".to_vec()]);
}

/// The wait precedes `send`'s own checks: a lent target pays it, then refuses.
pub(super) async fn a_send_naming_a_lent_channel_pays_the_wait_before_its_check() {
    let harness = Harness::new("send-lent-pays-wait");
    let background = Arc::clone(&harness.manager)
        .spawn_background(POLL_INTERVAL)
        .await;
    harness.lease_and_gate_another_open(SERIAL1, SERIAL0).await;
    let started = Instant::now();
    let error = harness
        .manager
        .send(None, "serial:1", b"x", false)
        .await
        .expect_err("a lent channel refuses a send");
    let elapsed = started.elapsed();
    assert_eq!(error.kind, ErrorKind::ChannelLent);
    // The gated open never answers, so the wait runs its full bound and the
    // refusal follows it: at least [`WAIT_FLOOR`], and never more than one
    // of them.
    assert!(
        elapsed >= WAIT_FLOOR,
        "a send must pay the wait before its own check: {elapsed:?}"
    );
    assert!(
        elapsed <= OPEN_SETTLE + Duration::from_millis(200),
        "a send pays at most one bound: {elapsed:?}"
    );
    assert!(
        harness.device(SERIAL1).writes().is_empty(),
        "the refusal writes nothing"
    );
    harness.release_opens();
    background.abort();
}

/// The other refusal the delta names: an unknown channel pays the wait too,
/// then answers `channel-not-found`.
pub(super) async fn a_send_naming_an_unknown_channel_pays_the_wait_before_its_check() {
    let harness = Harness::new("send-unknown-pays-wait");
    harness.hold_opens();
    let background = Arc::clone(&harness.manager)
        .spawn_background(POLL_INTERVAL)
        .await;
    harness.complete();
    let started = Instant::now();
    let error = harness
        .manager
        .send(None, "serial:9", b"x", false)
        .await
        .expect_err("no channel answers `serial:9`");
    let elapsed = started.elapsed();
    assert_eq!(error.kind, ErrorKind::ChannelNotFound);
    // Same ordering as the lent refusal: the gated open never answers, so the
    // wait runs its full bound before the name is resolved.
    assert!(
        elapsed >= WAIT_FLOOR,
        "a send must pay the wait before its own check: {elapsed:?}"
    );
    assert!(
        elapsed <= OPEN_SETTLE + Duration::from_millis(200),
        "a send pays at most one bound: {elapsed:?}"
    );
    harness.release_opens();
    background.abort();
}

/// An `attach` to a lent channel answers `channel-lent` at once, even while
/// another port's open is in flight.
pub(super) async fn an_attach_to_a_lent_channel_does_not_wait_for_another_channels_open() {
    let harness = Harness::new("attach-lent-no-wait");
    let background = Arc::clone(&harness.manager)
        .spawn_background(POLL_INTERVAL)
        .await;
    harness.lease_and_gate_another_open(SERIAL1, SERIAL0).await;
    let started = Instant::now();
    let error = harness
        .manager
        .attach(None, "serial:1", ChannelTail::All)
        .await
        .expect_err("a lent channel refuses an attachment");
    let elapsed = started.elapsed();
    assert_eq!(error.kind, ErrorKind::ChannelLent);
    assert!(
        elapsed < NO_WAIT_MARGIN,
        "attach performs no open-settle wait: {elapsed:?}"
    );
    harness.release_opens();
    background.abort();
}

/// A `lend` naming a lent channel answers `channel-lent` at once too: moving
/// this path back to `reconcile()` would make it wait for the bound.
pub(super) async fn a_lend_naming_a_lent_channel_does_not_wait_for_another_channels_open() {
    let harness = Harness::new("lend-lent-no-wait");
    let background = Arc::clone(&harness.manager)
        .spawn_background(POLL_INTERVAL)
        .await;
    harness.lease_and_gate_another_open(SERIAL1, SERIAL0).await;
    let started = Instant::now();
    let error = harness
        .manager
        .lend(
            Owner::mint(),
            &lend_params(None, &["serial:1"], "other-tool"),
        )
        .await
        .expect_err("a lent channel is not lent twice");
    let elapsed = started.elapsed();
    assert_eq!(error.kind, ErrorKind::ChannelLent);
    assert!(
        elapsed < NO_WAIT_MARGIN,
        "lend performs no open-settle wait of its own: {elapsed:?}"
    );
    harness.release_opens();
    background.abort();
}
