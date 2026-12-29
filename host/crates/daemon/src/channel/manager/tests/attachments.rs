use super::super::{AttachmentInput, ChannelManager, ATTACHMENT_QUEUE_BYTES, CHUNK_SIZE};
use super::harness::{
    all_capturing, all_offline, delivered_bytes, history, recv_bytes, recv_refused, warning_lines,
    Harness, SERIAL0,
};
use crate::channel::worker::{WorkerEvent, WorkerEventKind};
use crate::test_support::HW_ID;
use hand_contracts::{CanonicalChannel, ChannelTail, ErrorKind};

/// The worker event `apply` needs for one synthetic capture at `channel`.
async fn capture(manager: &ChannelManager, channel: CanonicalChannel, bytes: &[u8]) {
    let generation = {
        let state = manager.state.lock().await;
        state.binding.as_ref().expect("a binding").channels[&channel].generation
    };
    manager
        .apply(WorkerEvent {
            channel,
            generation,
            kind: WorkerEventKind::Data {
                at: std::time::Instant::now(),
                bytes: bytes.to_vec(),
            },
        })
        .await;
}

/// Replay and live delivery meet exactly at the attach-time end.
pub(super) async fn attachment_replay_joins_live_capture_without_a_gap_or_duplicate() {
    let harness = Harness::new("attach-boundary");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"hello");
    harness
        .settle_until("the first bytes are captured", |state| {
            history(state, SERIAL0) == b"hello"
        })
        .await;

    let mut live = harness
        .manager
        .attach(None, "serial:0", ChannelTail::Bytes(0))
        .await
        .expect("attach");
    assert_eq!(live.replay(), b"");
    assert_eq!(
        live.position(),
        5,
        "live delivery starts at the current end"
    );
    harness.device(SERIAL0).queue(b"!");
    harness
        .settle_until("the live byte is captured", |state| {
            history(state, SERIAL0) == b"hello!"
        })
        .await;
    assert_eq!(recv_bytes(&mut live).await.as_slice(), b"!");

    // These bytes may reach the worker before or after the attach; whichever
    // side of the handoff they land on, replay plus live is contiguous.
    harness.device(SERIAL0).queue(b"world");
    let mut attached = harness
        .manager
        .attach(None, "serial:0", ChannelTail::Bytes(2))
        .await
        .expect("attach");
    assert_eq!(
        attached.replay(),
        b"o!",
        "the tail is selected at that moment"
    );
    assert_eq!(attached.position(), 6);
    harness
        .settle_until("the queued bytes are captured", |state| {
            history(state, SERIAL0) == b"hello!world"
        })
        .await;
    let start = attached.position() - attached.replay().len() as u64;
    assert_eq!(start, 4);
    let mut received = attached.replay().to_vec();
    while let Some(item) = attached.try_recv().expect("the attachment stays open") {
        received.extend_from_slice(&delivered_bytes(item));
    }
    assert_eq!(
        received,
        b"hello!world"[start as usize..],
        "replay and live cover each byte exactly once"
    );
}

/// Attachments have independent cursors, and dropping one detaches only it.
pub(super) async fn attachments_share_capture_and_detach_independently() {
    let harness = Harness::new("attach-shared");
    harness.bind().await;
    let mut first = harness
        .manager
        .attach(None, "serial:0", ChannelTail::All)
        .await
        .expect("attach");
    let mut second = harness
        .manager
        .attach(None, "serial:0", ChannelTail::Bytes(0))
        .await
        .expect("attach");
    assert_eq!(first.position(), 0);
    assert_eq!(second.position(), 0);
    assert_eq!(harness.manager.attachment_count(SERIAL0).await, 2);

    harness.device(SERIAL0).queue(b"abcd");
    harness
        .settle_until("both attachments see the same capture", |state| {
            history(state, SERIAL0) == b"abcd"
        })
        .await;
    // Exercise the serve loop's boxed stream seam, not just the inherent
    // method: `Attachment` is what production boxes for attachment mode.
    let stream: &mut dyn crate::server::AttachmentStream = &mut first;
    assert_eq!(
        delivered_bytes(stream.recv().await.expect("first")).as_slice(),
        b"abcd"
    );
    assert_eq!(recv_bytes(&mut second).await.as_slice(), b"abcd");

    drop(first);
    assert_eq!(
        harness.manager.attachment_count(SERIAL0).await,
        1,
        "a detached attachment is pruned"
    );
    harness.device(SERIAL0).queue(b"ef");
    harness
        .settle_until("capture continues after detach", |state| {
            history(state, SERIAL0) == b"abcdef"
        })
        .await;
    assert_eq!(recv_bytes(&mut second).await.as_slice(), b"ef");

    drop(second);
    assert_eq!(harness.manager.attachment_count(SERIAL0).await, 0);
}

/// An offline channel still replays its retained tail and resumes later.
pub(super) async fn attachment_replays_offline_and_resumes_when_capture_returns() {
    let harness = Harness::new("attach-offline");
    harness.bind().await;
    harness.device(SERIAL0).queue(b"hello");
    harness
        .settle_until("the first bytes are captured", |state| {
            history(state, SERIAL0) == b"hello"
        })
        .await;

    harness.world.set(Vec::new());
    harness.manager.reconcile().await;
    harness
        .settle_until("the board is offline", all_offline)
        .await;

    let mut attached = harness
        .manager
        .attach(None, "serial:0", ChannelTail::Bytes(2))
        .await
        .expect("an offline channel can be attached");
    assert_eq!(attached.replay(), b"lo");
    assert_eq!(attached.position(), 5);

    harness.complete();
    harness.manager.reconcile().await;
    harness.settle_until("capture resumes", all_capturing).await;
    harness.device(SERIAL0).queue(b"!");
    harness
        .settle_until("the resumed byte is captured", |state| {
            history(state, SERIAL0) == b"hello!"
        })
        .await;
    assert_eq!(recv_bytes(&mut attached).await.as_slice(), b"!");
}

/// Exceeding the fixed 4 MiB queue closes only that attachment.
pub(super) async fn slow_attachment_closes_at_the_fixed_queue_bound() {
    let harness = Harness::new("attach-slow");
    // A larger ring proves the queue bound, not ring retention, closes it.
    harness.set_valid_package(HW_ID, r#"{"channel":"serial:0","buffer_bytes":8388608}"#);
    harness.bind().await;
    let mut slow = harness
        .manager
        .attach(None, "serial:0", ChannelTail::Bytes(0))
        .await
        .expect("attach");
    let mut fast = harness
        .manager
        .attach(None, "serial:0", ChannelTail::Bytes(0))
        .await
        .expect("attach");
    assert_eq!(ATTACHMENT_QUEUE_BYTES, 4 * 1024 * 1024);

    let chunk = vec![b'x'; CHUNK_SIZE];
    for _ in 0..ATTACHMENT_QUEUE_BYTES / CHUNK_SIZE {
        capture(&harness.manager, SERIAL0, &chunk).await;
        assert_eq!(
            delivered_bytes(
                fast.try_recv()
                    .expect("the fast attachment stays open")
                    .expect("a delivered chunk"),
            )
            .len(),
            CHUNK_SIZE
        );
    }
    // Exactly 4 MiB is still accepted and delivered in order.
    assert_eq!(
        delivered_bytes(
            slow.try_recv()
                .expect("the slow attachment is still open")
                .expect("a delivered chunk"),
        ),
        chunk
    );

    // The freed chunk plus one more chunk fill the bound; the next exceeds it.
    capture(&harness.manager, SERIAL0, &chunk).await;
    assert!(fast.try_recv().expect("fast").is_some());
    capture(&harness.manager, SERIAL0, &chunk).await;
    assert!(fast.try_recv().expect("fast").is_some());
    let error = slow
        .recv()
        .await
        .expect_err("the slow attachment is closed");
    assert_eq!(error.kind, ErrorKind::ChannelClientTooSlow);
    drop(slow);

    // Capture, the ring and the other attachment are unaffected.
    capture(&harness.manager, SERIAL0, b"z").await;
    assert_eq!(
        delivered_bytes(fast.try_recv().expect("fast").expect("live")).as_slice(),
        b"z"
    );
    assert_eq!(
        harness.history(SERIAL0).await.len(),
        ATTACHMENT_QUEUE_BYTES + 2 * CHUNK_SIZE + 1
    );
    assert_eq!(
        harness.manager.attachment_count(SERIAL0).await,
        1,
        "only the fast attachment remains registered"
    );
}

/// Attachment input writes the current binding without a full reconcile.
pub(super) async fn attachment_input_does_not_reconcile_and_preserves_failure_semantics() {
    let harness = Harness::new("attach-input-no-reconcile");
    harness.bind().await;
    let mut attached = harness
        .manager
        .attach(None, "serial:0", ChannelTail::Bytes(0))
        .await
        .expect("an attachment");

    // A broken package becomes visible only when a command reconciles. Input
    // must still use the already-open worker instead of enumerating USB and
    // re-reading the package cache for every stdin chunk. The binding was
    // bound from the defaults, so the flip changes nothing about the slots.
    harness.set_broken_package(HW_ID);
    harness
        .manager
        .input(attached.hw_id(), SERIAL0, b"raw\x00", &attached.delivery())
        .await
        .expect("input uses the current binding without reconciling");
    assert_eq!(harness.device(SERIAL0).writes(), vec![b"raw\x00".to_vec()]);

    // Ordinary commands still reconcile: the send answers from the binding
    // the snapshot just re-applied from the broken package's defaults.
    assert_eq!(
        harness
            .manager
            .send(None, "serial:0", b"x", false)
            .await
            .expect("the re-applied defaults still serve a send")
            .sent,
        1
    );
    assert_eq!(
        harness.device(SERIAL0).writes(),
        vec![b"raw\x00".to_vec(), b"x".to_vec()]
    );
    assert_eq!(
        warning_lines(&harness),
        Vec::<String>::new(),
        "a broken package is never a warning"
    );

    harness.clear_package(HW_ID);
    harness.manager.reconcile().await;
    harness.world.set(Vec::new());
    harness.manager.reconcile().await;
    harness
        .settle_until("all channels offline", all_offline)
        .await;
    assert_eq!(
        harness
            .manager
            .input(attached.hw_id(), SERIAL0, b"again", &attached.delivery(),)
            .await
            .expect("the refusal is queued, not answered"),
        AttachmentInput::Refused,
        "an offline channel refuses input"
    );
    recv_refused(&mut attached).await;
    assert_eq!(
        harness.device(SERIAL0).writes(),
        vec![b"raw\x00".to_vec(), b"x".to_vec()],
        "refused input is discarded"
    );
}

/// A live model rename updates the attachment name, not its stable identity.
pub(super) async fn attachment_dut_is_projected_from_the_current_binding() {
    let harness = Harness::new("attach-alias-rename");
    harness.set_valid_package(HW_ID, "");
    harness.bind().await;
    let attached = harness
        .manager
        .attach(Some(HW_ID), "serial:0", ChannelTail::Bytes(0))
        .await
        .expect("an attachment");
    assert_eq!(attached.dut(), "front-lock");
    assert_eq!(attached.hw_id(), HW_ID);

    harness.packages.set_valid(HW_ID, "bench-lock", "");
    harness.manager.reconcile().await;
    harness
        .settle_until("the renamed DUT is projected", |state| {
            state
                .binding
                .as_ref()
                .is_some_and(|lifecycle| lifecycle.dut() == "bench-lock")
        })
        .await;

    assert_eq!(
        attached.dut(),
        "bench-lock",
        "channel.data and future acknowledgements use the current DUT name"
    );
    harness
        .manager
        .input(attached.hw_id(), SERIAL0, b"raw", &attached.delivery())
        .await
        .expect("input still uses the stable hw_id after the rename");
    assert_eq!(harness.device(SERIAL0).writes(), vec![b"raw".to_vec()]);
}

/// Repeated detach on a quiet channel cannot grow the subscription list.
pub(super) async fn quiet_attachment_cycles_do_not_accumulate_weak_references() {
    let harness = Harness::new("attach-quiet-detach");
    harness.bind().await;
    for _ in 0..32 {
        let attachment = harness
            .manager
            .attach(None, "serial:0", ChannelTail::Bytes(0))
            .await
            .expect("an attachment");
        drop(attachment);
    }
    let held = harness
        .manager
        .attach(None, "serial:0", ChannelTail::Bytes(0))
        .await
        .expect("the final attachment");
    let registrations = {
        let state = harness.manager.state.lock().await;
        state.binding.as_ref().expect("a binding").channels[&SERIAL0]
            .subscriptions
            .len()
    };
    assert_eq!(
        registrations, 1,
        "dead registrations from quiet attach/detach cycles are pruned"
    );
    drop(held);
}
