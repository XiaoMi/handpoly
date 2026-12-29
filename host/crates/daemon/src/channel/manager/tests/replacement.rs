use super::super::Owner;
use super::harness::{
    all_capturing, complete_ports, download_params, hand_port, history, lend_params, opens_on,
    port_for, ports_on, release_params, settled_states, states, Harness, BOUND_CHANNELS,
    EVENT_WAIT, NEW_PORTS, PORTS, SERIAL0, SERIAL1, SERIAL2,
};
use crate::channel::worker::WorkerCommand;
use crate::test_support::{HW_ID, OTHER_HW_ID};
use hand_contracts::{CanonicalChannel, ChannelState, ChannelTail, ErrorKind};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::{sleep, timeout};

/// The serial baud, ring capacity and OS port a slot currently runs with.
async fn slot_shape(harness: &Harness, channel: CanonicalChannel) -> (u32, usize, String) {
    let state = harness.manager.state.lock().await;
    let slot = &state.binding.as_ref().expect("a binding").channels[&channel];
    (
        slot.settings.serial.baud_rate,
        slot.ring.capacity(),
        slot.port.clone().unwrap_or_default(),
    )
}

/// The `hw_id` of the retained lifecycle, if any.
async fn bound_hw_id(harness: &Harness) -> Option<String> {
    harness
        .manager
        .state
        .lock()
        .await
        .binding
        .as_ref()
        .map(|lifecycle| lifecycle.hw_id.clone())
}

/// The token of the active lease that holds `channel`.
async fn active_token(harness: &Harness, channel: CanonicalChannel) -> String {
    harness
        .manager
        .state
        .lock()
        .await
        .leases
        .active
        .iter()
        .find(|lease| {
            lease
                .result
                .channels
                .iter()
                .any(|port| port.channel == channel)
        })
        .map(|lease| lease.result.lease.clone())
        .expect("an active lease on the channel")
}

/// Wait until a worker accepted an open on `port`.
///
/// A worker opens on its own thread, so the manager's slot is already
/// remapped before the fake host sees the call.
async fn opened(harness: &Harness, port: &str) {
    for _ in 0..100 {
        harness.manager.settle().await;
        if harness.backends.device(port).open_calls() >= 1 {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("the fake host never opened {port}");
}

/// A lent channel survives its board vanishing and returning with its frozen
/// ring, and same-board recovery resumes into that ring after release.
pub(super) async fn lent_channels_stay_lent_through_a_board_vanish_and_return() {
    let harness = Harness::new("lease-hotplug");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"pre");
    harness
        .settle_until("the pre-lease bytes are captured", |state| {
            history(state, SERIAL0) == b"pre"
        })
        .await;
    let owner = Owner::mint();
    harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0", "serial:2"], "tool"))
        .await
        .expect("a lease");
    let token = active_token(&harness, SERIAL0).await;
    let opens = opens_on(&harness, PORTS);

    // The board disappears: only the channels the lease does not hold go
    // offline, and no port is reopened under the external tool.
    harness.world.set(Vec::new());
    harness.manager.reconcile().await;
    assert_eq!(
        settled_states(&harness).await,
        [
            ChannelState::Lent,
            ChannelState::Offline,
            ChannelState::Lent,
            ChannelState::Offline,
            ChannelState::Offline,
        ]
    );
    assert_eq!(opens_on(&harness, PORTS), opens, "nothing reopens");
    // The retained lifecycle is still the old DUT and no global failure
    // hides it, so listing and the frozen read both work.
    let listing = harness.manager.list(None).await.expect("a listing");
    assert_eq!(listing.channels.len(), BOUND_CHANNELS.len());
    assert!(listing.channels.iter().all(|entry| entry.dut == HW_ID));
    assert_eq!(
        harness
            .manager
            .read(None, "serial:0", ChannelTail::All)
            .await
            .expect("the frozen ring")
            .data
            .decode()
            .expect("base64 data"),
        b"pre"
    );
    let error = harness
        .manager
        .send(None, "serial:0", b"x", false)
        .await
        .expect_err("a lent channel refuses writes even while its board is gone");
    assert_eq!(error.kind, ErrorKind::ChannelLent);

    // The original board returns: the channels the lease does not hold
    // capture again, and the lent ones stay exactly where they were.
    harness.complete();
    harness.manager.reconcile().await;
    harness
        .settle_until("the unleased channels capture again", |state| {
            states(state)
                == [
                    ChannelState::Lent,
                    ChannelState::Capturing,
                    ChannelState::Lent,
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                ]
        })
        .await;
    assert_eq!(opens_on(&harness, PORTS)[0], opens[0], "still closed");

    // Bytes the external tool exchanged are not in the daemon's ring and are
    // not delivered later either.
    harness.device(SERIAL0).queue(b"external");
    harness.device(SERIAL0).clear_reads();

    harness
        .manager
        .release(owner, &release_params(&token))
        .await
        .expect("the release");
    harness
        .settle_until("same-board capture resumes", all_capturing)
        .await;
    harness.device(SERIAL0).queue(b"after");
    harness
        .settle_until("capture appends after the unobserved gap", |state| {
            history(state, SERIAL0) == b"preafter"
        })
        .await;
}

/// A lent channel keeps its state and ring through an attribution conflict
/// and stays releasable, while ordinary commands report the conflict.
pub(super) async fn lent_channels_stay_lent_and_releasable_during_a_conflict() {
    let harness = Harness::new("lease-conflict");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"pre");
    harness
        .settle_until("the pre-lease bytes are captured", |state| {
            history(state, SERIAL0) == b"pre"
        })
        .await;
    let owner = Owner::mint();
    harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "tool"))
        .await
        .expect("a lease");
    let token = active_token(&harness, SERIAL0).await;
    let opens = opens_on(&harness, PORTS);

    let mut ports = complete_ports(HW_ID);
    ports.push(hand_port(OTHER_HW_ID));
    harness.world.set(ports);
    harness.manager.reconcile().await;
    assert_eq!(
        settled_states(&harness).await,
        [
            ChannelState::Lent,
            ChannelState::Offline,
            ChannelState::Offline,
            ChannelState::Offline,
            ChannelState::Offline,
        ]
    );
    assert_eq!(opens_on(&harness, PORTS), opens, "no handle is reopened");
    let error = harness
        .manager
        .channels()
        .await
        .expect_err("a conflict still reports ambiguity");
    assert_eq!(error.kind, ErrorKind::ChannelAttributionAmbiguous);
    let error = harness
        .manager
        .read(None, "serial:0", ChannelTail::All)
        .await
        .expect_err("the conflict blocks reads too");
    assert_eq!(error.kind, ErrorKind::ChannelAttributionAmbiguous);
    let error = harness
        .manager
        .lend(Owner::mint(), &lend_params(None, &["serial:1"], "other"))
        .await
        .expect_err("a conflict blocks new acquisitions");
    assert_eq!(error.kind, ErrorKind::ChannelAttributionAmbiguous);

    // Release bypasses the global failure and only ends the lease; recovery
    // keeps reporting the conflict instead of opening an unsafe port.
    let released = harness
        .manager
        .release(owner, &release_params(&token))
        .await
        .expect("a release through the conflict");
    assert_eq!(released.channels, vec![SERIAL0]);
    assert_eq!(
        settled_states(&harness).await,
        vec![ChannelState::Offline; BOUND_CHANNELS.len()],
        "the released channel waits for the conflict to clear"
    );
    assert_eq!(
        harness.history(SERIAL0).await,
        b"pre",
        "the pre-lease ring survives the conflict"
    );
    assert_eq!(
        harness
            .manager
            .channels()
            .await
            .expect_err("the conflict remains")
            .kind,
        ErrorKind::ChannelAttributionAmbiguous
    );

    harness.complete();
    harness.manager.reconcile().await;
    harness
        .settle_until("the conflict clears and capture resumes", all_capturing)
        .await;
    harness.device(SERIAL0).queue(b"after");
    harness
        .settle_until("the pre-conflict ring is extended", |state| {
            history(state, SERIAL0) == b"preafter"
        })
        .await;
}

/// Valid settings, capacity and port changes wait for the lease to end, then
/// apply through the ordinary recovery open.
pub(super) async fn configuration_changes_are_deferred_until_release() {
    let harness = Harness::new("lease-config");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"pre");
    harness
        .settle_until("the pre-lease bytes are captured", |state| {
            history(state, SERIAL0) == b"pre"
        })
        .await;
    let before = slot_shape(&harness, SERIAL0).await;
    let owner = Owner::mint();
    harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0"], "tool"))
        .await
        .expect("a lease");
    let token = active_token(&harness, SERIAL0).await;
    assert_eq!(
        slot_shape(&harness, SERIAL0).await,
        before,
        "the acquisition changes no slot shape"
    );

    // New line settings, a larger ring and different OS names, all for the
    // same board, arrive while the channel is lent.
    harness.set_valid_package(
        HW_ID,
        r#"{"channel":"serial:0","baud_rate":9600,"buffer_bytes":524288}"#,
    );
    harness.world.set(ports_on(HW_ID, NEW_PORTS));
    harness.manager.reconcile().await;
    // The deferred snapshot is valid: only the lent slot's application waits.
    assert_eq!(
        harness
            .manager
            .channels()
            .await
            .expect("a valid snapshot")
            .len(),
        BOUND_CHANNELS.len()
    );
    assert_eq!(
        slot_shape(&harness, SERIAL0).await,
        before,
        "settings, capacity and port of a lent slot are deferred"
    );
    assert_eq!(
        harness.rows().await[0].state,
        ChannelState::Lent,
        "the snapshot does not offline the lent slot"
    );
    assert_eq!(
        harness.history(SERIAL0).await,
        b"pre",
        "the deferred resize has not touched the ring"
    );
    assert_eq!(
        harness
            .backends
            .device(port_for(NEW_PORTS, SERIAL0))
            .open_calls(),
        0,
        "nothing opens the remapped port under the tool"
    );
    // The same snapshot was applied to the channels the lease does not hold,
    // which proves the deferral is per slot and not a skipped snapshot.
    harness
        .settle_until("the other channels move to the remapped ports", |state| {
            states(state)
                == [
                    ChannelState::Lent,
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                    ChannelState::Capturing,
                ]
        })
        .await;
    opened(&harness, port_for(NEW_PORTS, SERIAL1)).await;

    harness
        .manager
        .release(owner, &release_params(&token))
        .await
        .expect("the release");
    let after = slot_shape(&harness, SERIAL0).await;
    assert_eq!(after.0, 9600, "the deferred line settings apply");
    assert_eq!(after.1, 524_288, "the deferred capacity applies");
    assert_eq!(
        after.2,
        port_for(NEW_PORTS, SERIAL0),
        "the deferred port applies"
    );
    harness
        .settle_until("the deferred settings are applied", all_capturing)
        .await;
    harness
        .backends
        .device(port_for(NEW_PORTS, SERIAL0))
        .queue(b"after");
    harness
        .settle_until("the retained ring continues on the new port", |state| {
            history(state, SERIAL0) == b"preafter"
        })
        .await;
}

/// Release and automatic cleanup work while enumeration is failing, and the
/// failure stays visible for ordinary commands afterwards.
pub(super) async fn release_and_cleanup_bypass_an_enumeration_failure() {
    let harness = Harness::new("lease-enumeration-failure");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"pre");
    harness
        .settle_until("the pre-lease bytes are captured", |state| {
            history(state, SERIAL0) == b"pre"
        })
        .await;
    let guard = harness.manager.connection_guard();
    let guard_token = harness
        .manager
        .lend(guard.owner(), &lend_params(None, &["serial:0"], "tool"))
        .await
        .expect("a lease")
        .lease;
    let other = Owner::mint();
    let other_lease = harness
        .manager
        .lend(other, &lend_params(None, &["serial:2"], "other-tool"))
        .await
        .expect("another lease");
    let opens = opens_on(&harness, PORTS);

    harness.world.fail("the USB bus is unreadable");
    harness.manager.reconcile().await;
    let error = harness
        .manager
        .channels()
        .await
        .expect_err("an enumeration fault is a discovery failure");
    assert_eq!(error.kind, ErrorKind::DeviceDiscoveryFailed);
    assert_eq!(
        settled_states(&harness).await,
        [
            ChannelState::Lent,
            ChannelState::Capturing,
            ChannelState::Lent,
            ChannelState::Capturing,
            ChannelState::Capturing,
        ],
        "an enumeration fault changes no slot"
    );

    // The abort-safe path releases asynchronously through the queue.
    drop(guard);
    harness.manager.reconcile().await;
    assert_eq!(
        harness.rows().await[0].state,
        ChannelState::Offline,
        "cleanup releases the lease while enumeration is failing"
    );
    // The explicit path still answers the owner.
    let released = harness
        .manager
        .release(other, &release_params(&other_lease.lease))
        .await
        .expect("a release while enumeration is failing");
    assert_eq!(released.channels, vec![SERIAL2]);
    assert_eq!(
        opens_on(&harness, PORTS),
        opens,
        "no recovery open was attempted without a snapshot"
    );
    let error = harness
        .manager
        .lend(Owner::mint(), &lend_params(None, &["serial:0"], "new"))
        .await
        .expect_err("new acquisitions stay blocked");
    assert_eq!(error.kind, ErrorKind::DeviceDiscoveryFailed);
    assert_eq!(
        harness
            .manager
            .release(other, &release_params(&guard_token))
            .await
            .expect_err("another owner's recorded token is unknown here")
            .kind,
        ErrorKind::InvalidRequest
    );

    harness.world.recover();
    harness.manager.reconcile().await;
    harness
        .settle_until("recovery resumes after the fault clears", all_capturing)
        .await;
    assert_eq!(harness.history(SERIAL0).await, b"pre");
}

/// A different board cannot replace a leased lifecycle; the replacement
/// happens on release, with fresh rings and no inherited lease.
pub(super) async fn a_different_board_cannot_replace_a_leased_lifecycle() {
    let harness = Harness::new("lease-replacement");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"old");
    harness
        .settle_until("the old board is captured", |state| {
            history(state, SERIAL0) == b"old"
        })
        .await;
    let owner = Owner::mint();
    let lent = harness
        .manager
        .lend(owner, &lend_params(None, &["serial:0", "serial:1"], "tool"))
        .await
        .expect("a lease");
    // Both groups are acquired before the board is replaced, so the deferred
    // replacement waits for two leases and the old board can be named by
    // neither mode once it has left the enumeration.
    let second_owner = Owner::mint();
    let second = harness
        .manager
        .lend(second_owner, &lend_params(None, &["serial:2"], "new"))
        .await
        .expect("a second lease");
    assert_eq!(second.hw_id, HW_ID);

    harness.world.set(ports_on(OTHER_HW_ID, NEW_PORTS));
    harness.manager.reconcile().await;
    assert_eq!(
        bound_hw_id(&harness).await.as_deref(),
        Some(HW_ID),
        "the leased lifecycle is retained instead of retired"
    );
    assert_eq!(
        settled_states(&harness).await,
        [
            ChannelState::Lent,
            ChannelState::Lent,
            ChannelState::Lent,
            ChannelState::Offline,
            ChannelState::Offline,
        ],
        "only the channels no lease holds go offline"
    );
    assert_eq!(
        opens_on(&harness, NEW_PORTS),
        [0, 0, 0, 0, 0],
        "nothing is opened on the replacement board"
    );
    // The deferred replacement is not relabeled as ambiguity.
    let listing = harness.manager.list(None).await.expect("a listing");
    assert!(listing.channels.iter().all(|entry| entry.dut == HW_ID));
    assert_eq!(
        harness
            .manager
            .read(None, "serial:0", ChannelTail::All)
            .await
            .expect("the frozen old ring")
            .data
            .decode()
            .expect("base64 data"),
        b"old"
    );
    // A retained lifecycle supplies no fallback identity: the old board is no
    // longer enumerated, so naming it is refused in both modes before any
    // package wait, close or grant.
    let refused = harness
        .manager
        .lend(
            Owner::mint(),
            &download_params(Some(HW_ID), Some("app"), "hand download"),
        )
        .await
        .expect_err("an absent automatic board is not the retained lifecycle");
    assert_eq!(refused.kind, ErrorKind::ChannelNotFound);
    let refused = harness
        .manager
        .lend(
            Owner::mint(),
            &lend_params(Some(HW_ID), &["serial:2"], "tool"),
        )
        .await
        .expect_err("an absent direct group is not the retained lifecycle");
    assert_eq!(refused.kind, ErrorKind::ChannelNotFound);
    assert_eq!(
        opens_on(&harness, NEW_PORTS),
        [0, 0, 0, 0, 0],
        "a refused lease opens nothing on the replacement"
    );

    // An empty enumeration has no board to select either, with or without the
    // retained lifecycle and its active leases.
    harness.world.set(Vec::new());
    harness.manager.reconcile().await;
    let refused = harness
        .manager
        .lend(
            Owner::mint(),
            &download_params(None, Some("app"), "hand download"),
        )
        .await
        .expect_err("an empty bench has no board to lend");
    assert_eq!(refused.kind, ErrorKind::ChannelNotFound);
    let refused = harness
        .manager
        .lend(Owner::mint(), &lend_params(None, &["serial:3"], "tool"))
        .await
        .expect_err("the retained lifecycle is not a fallback board");
    assert_eq!(refused.kind, ErrorKind::ChannelNotFound);
    assert_eq!(
        settled_states(&harness).await,
        [
            ChannelState::Lent,
            ChannelState::Lent,
            ChannelState::Lent,
            ChannelState::Offline,
            ChannelState::Offline,
        ],
        "both leased groups keep their channels through the empty snapshot"
    );
    harness.world.set(ports_on(OTHER_HW_ID, NEW_PORTS));
    harness.manager.reconcile().await;

    // One lease ending is not enough: the replacement waits for the last one.
    harness
        .manager
        .release(second_owner, &release_params(&second.lease))
        .await
        .expect("the second release");
    assert_eq!(
        bound_hw_id(&harness).await.as_deref(),
        Some(HW_ID),
        "the retained lease still holds the old lifecycle"
    );
    assert_eq!(
        opens_on(&harness, NEW_PORTS),
        [0, 0, 0, 0, 0],
        "the replacement still waits"
    );

    let released = harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("the old release");
    assert_eq!(released.channels, vec![SERIAL0, SERIAL1]);
    assert_eq!(
        bound_hw_id(&harness).await.as_deref(),
        Some(OTHER_HW_ID),
        "the release lets the replacement take over"
    );
    harness
        .settle_until("the replacement board captures", all_capturing)
        .await;
    assert_eq!(
        harness.history(SERIAL0).await,
        Vec::<u8>::new(),
        "no old ring byte crosses into the replacement lifecycle"
    );
    assert!(
        harness
            .backends
            .device(port_for(NEW_PORTS, SERIAL0))
            .open_calls()
            >= 1
    );
    // The retired lifecycle's token replays its recorded result without
    // reaching into the replacement's slots.
    let retired = harness
        .manager
        .release(second_owner, &release_params(&second.lease))
        .await
        .expect("the retired lease's recorded result");
    assert_eq!(retired.channels, vec![SERIAL2]);
    assert_eq!(harness.history(SERIAL0).await, Vec::<u8>::new());

    // The old token replays its recorded result without touching the new
    // lifecycle, and new leases name the replacement's ports.
    let replay = harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("the recorded result");
    assert_eq!(replay, released);
    harness
        .backends
        .device(port_for(NEW_PORTS, SERIAL0))
        .queue(b"new");
    harness
        .settle_until("the replacement captures into its own ring", |state| {
            history(state, SERIAL0) == b"new"
        })
        .await;
    // The replacement board publishes its own package before a lease can name
    // it: a lease without a document is refused, whatever board it selects.
    harness.packages.set_valid(OTHER_HW_ID, "bench-lock", "");
    let fresh = harness
        .manager
        .lend(Owner::mint(), &lend_params(None, &["serial:0"], "tool"))
        .await
        .expect("a lease on the replacement board");
    assert_eq!(fresh.hw_id, OTHER_HW_ID);
    assert_eq!(fresh.channels[0].port, port_for(NEW_PORTS, SERIAL0));
}

/// A different board that appears mid-acquisition neither retires the old
/// lifecycle nor changes the ports the lease reports.
pub(super) async fn a_different_board_during_acquisition_is_deferred() {
    let harness = Harness::new("lease-acquisition-replacement");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"pre");
    harness
        .settle_until("the pre-lease bytes are captured", |state| {
            history(state, SERIAL0) == b"pre"
        })
        .await;
    let target = harness.take_worker(SERIAL0).await;
    let owner = Owner::mint();
    let lending = tokio::spawn({
        let manager = Arc::clone(&harness.manager);
        async move {
            manager
                .lend(owner, &lend_params(None, &["serial:0"], "tool"))
                .await
        }
    });
    let acknowledgement = target.expect_close().await;

    // The only board in the snapshot is a different one, while the group is
    // still reserved and its closure is not acknowledged yet.
    harness.world.set(ports_on(OTHER_HW_ID, NEW_PORTS));
    harness.manager.reconcile().await;
    assert_eq!(bound_hw_id(&harness).await.as_deref(), Some(HW_ID));
    assert_eq!(
        harness.rows().await[0].state,
        ChannelState::Capturing,
        "reservation is not a public state and the slot is not offlined"
    );
    assert_eq!(
        slot_shape(&harness, SERIAL0).await.2,
        port_for(PORTS, SERIAL0),
        "the reserved slot keeps its pre-lease port"
    );
    assert_eq!(
        opens_on(&harness, NEW_PORTS),
        [0, 0, 0, 0, 0],
        "the replacement board is not touched during the acquisition"
    );
    assert!(
        target.quiet(Duration::from_millis(100)).await,
        "the reserved slot receives no further worker command"
    );
    assert_eq!(
        harness
            .manager
            .channels()
            .await
            .expect("the deferred replacement is not an ambiguity")
            .len(),
        BOUND_CHANNELS.len()
    );

    acknowledgement.send(()).expect("the acknowledgement");
    let lent = lending
        .await
        .expect("the task")
        .expect("the acquisition commits on the retained lifecycle");
    assert_eq!(lent.hw_id, HW_ID);
    assert_eq!(lent.channels[0].port, port_for(PORTS, SERIAL0));
    assert_eq!(
        harness.history(SERIAL0).await,
        b"pre",
        "the retained ring belongs to the acquisition"
    );

    harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("the release");
    harness
        .settle_until(
            "the deferred replacement takes over after release",
            |state| {
                all_capturing(state)
                    && state
                        .binding
                        .as_ref()
                        .is_some_and(|lifecycle| lifecycle.hw_id == OTHER_HW_ID)
            },
        )
        .await;
    assert_eq!(
        harness.history(SERIAL0).await,
        Vec::<u8>::new(),
        "the replacement starts with a fresh ring"
    );
}

/// A same-board port remap mid-acquisition leaves the reserved slot on its
/// pre-acquisition port, which is what the lease reports.
pub(super) async fn mid_acquisition_remap_keeps_the_reported_ports() {
    let harness = Harness::new("lease-acquisition-remap");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"pre");
    harness
        .settle_until("the pre-lease bytes are captured", |state| {
            history(state, SERIAL0) == b"pre"
        })
        .await;
    let before = slot_shape(&harness, SERIAL0).await;
    let target = harness.take_worker(SERIAL0).await;
    let owner = Owner::mint();
    let lending = tokio::spawn({
        let manager = Arc::clone(&harness.manager);
        async move {
            manager
                .lend(owner, &lend_params(None, &["serial:0"], "tool"))
                .await
        }
    });
    let acknowledgement = target.expect_close().await;

    // The same board enumerates under different OS names, and the
    // package's settings change while the group is still reserved.
    harness.set_valid_package(
        HW_ID,
        r#"{"channel":"serial:0","baud_rate":9600,"buffer_bytes":524288}"#,
    );
    harness.world.set(ports_on(HW_ID, NEW_PORTS));
    harness.manager.reconcile().await;
    assert_eq!(
        slot_shape(&harness, SERIAL0).await,
        before,
        "a reserved slot defers its settings, capacity and port"
    );
    assert_eq!(
        slot_shape(&harness, SERIAL0).await.2,
        port_for(PORTS, SERIAL0),
        "the reserved slot keeps its pre-lease port"
    );
    assert!(
        target.quiet(Duration::from_millis(100)).await,
        "no open or close reaches the reserved slot"
    );
    assert_eq!(
        harness
            .backends
            .device(port_for(NEW_PORTS, SERIAL0))
            .open_calls(),
        0,
        "the remapped port is not opened either"
    );
    harness
        .settle_until(
            "the unleased channels move to the remapped ports",
            all_capturing,
        )
        .await;
    opened(&harness, port_for(NEW_PORTS, SERIAL1)).await;

    acknowledgement.send(()).expect("the acknowledgement");
    let lent = lending.await.expect("the task").expect("a lease");
    assert_eq!(
        lent.channels[0].port,
        port_for(PORTS, SERIAL0),
        "the lease reports the port it closed, not the remapped one"
    );
    assert_eq!(
        harness
            .manager
            .read(None, "serial:0", ChannelTail::All)
            .await
            .expect("the frozen ring")
            .data
            .decode()
            .expect("base64 data"),
        b"pre"
    );

    harness
        .manager
        .release(owner, &release_params(&lent.lease))
        .await
        .expect("the release");
    // Recovery uses the latest same-board attribution and the deferred
    // configuration: the test worker sees exactly one open, with both applied.
    match target.next().await {
        WorkerCommand::Open { port, settings, .. } => {
            assert_eq!(port, port_for(NEW_PORTS, SERIAL0));
            assert_eq!(settings.baud_rate, 9600, "the deferred baud applies");
        }
        other => panic!("expected the recovery open, got {other:?}"),
    }
    assert_eq!(
        slot_shape(&harness, SERIAL0).await.1,
        524_288,
        "the deferred capacity applies on release"
    );
    assert_eq!(
        harness.history(SERIAL0).await,
        b"pre",
        "the ring survives the remap, the lease and the deferred resize"
    );
}

/// A failed acquisition after a replacement appeared rolls back and only
/// then lets the new lifecycle start with fresh rings.
pub(super) async fn replacement_after_a_failed_acquisition_starts_fresh() {
    let harness = Harness::new("lease-failed-replacement");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"old");
    harness
        .settle_until("the old board is captured", |state| {
            history(state, SERIAL0) == b"old"
        })
        .await;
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

    harness.world.set(ports_on(OTHER_HW_ID, NEW_PORTS));
    harness.manager.reconcile().await;
    assert_eq!(
        bound_hw_id(&harness).await.as_deref(),
        Some(HW_ID),
        "the reservation holds the old lifecycle"
    );
    drop(guard);
    harness.manager.reconcile().await;
    assert_eq!(
        bound_hw_id(&harness).await.as_deref(),
        Some(HW_ID),
        "an abandoned acquisition holds the old lifecycle until its close is proven"
    );
    assert_eq!(
        opens_on(&harness, NEW_PORTS),
        [0, 0, 0, 0, 0],
        "no replacement lifecycle starts before the rollback"
    );

    acknowledgement.send(()).expect("the acknowledgement");
    let error = timeout(EVENT_WAIT, lending)
        .await
        .expect("the acquisition finishes")
        .expect("the task")
        .expect_err("no lease is committed");
    assert_eq!(error.kind, ErrorKind::Internal);
    assert!(error.message.contains("rolled back"), "{}", error.message);
    harness
        .settle_until(
            "the rolled-back group lets the replacement start",
            |state| {
                all_capturing(state)
                    && state
                        .binding
                        .as_ref()
                        .is_some_and(|lifecycle| lifecycle.hw_id == OTHER_HW_ID)
            },
        )
        .await;
    assert_eq!(
        harness.history(SERIAL0).await,
        Vec::<u8>::new(),
        "the replacement starts with a fresh ring"
    );
    assert!(
        harness
            .backends
            .device(port_for(NEW_PORTS, SERIAL0))
            .open_calls()
            >= 1
    );
}
