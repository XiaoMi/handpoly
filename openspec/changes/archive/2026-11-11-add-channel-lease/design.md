# Design

## Context

See proposal.md — Why and `specs/channel-management/spec.md` for the behavior contract.

Each channel currently has one detached blocking worker. `Channel::close` sends fire-and-forget `WorkerCommand::Close`, changes public state immediately, and cannot prove that the backend was dropped; the worker's `JoinHandle` is intentionally discarded. Reconciliation runs every second and before ordinary channel commands, so an uncoordinated lease would race open attempts. Attachment input deliberately skips reconciliation and therefore needs its own lease check.

The server already has one task per connection and normal connection cleanup, but shutdown can abort tasks after a grace period. An async epilogue is therefore insufficient for lease cleanup. The existing blocking client opens a new socket for every ordinary request, which would immediately drop a connection-scoped lease.

## Goals / Non-Goals

**Goals:**

- Prove fd closure before lending without joining workers or stalling the Tokio runtime.
- Serialize acquisition/release with reconciliation while allowing worker events and unrelated capture to continue.
- Make lease ownership, stale-token handling, and aborted-connection cleanup deterministic.
- Preserve existing attribution, ring, attachment, and offline behavior outside the leased channels.
- Exercise the real IPC lifetime and external-opener boundary without adding a public lease CLI.

**Non-Goals:**

- No persistent lease journal, lease timer, administrator force release, or mixed-version protocol negotiation.
- No idempotent lend, fd passing, new public channel state beyond `lent`, or per-lease fields in `channel.list`.
- No vendor-process supervision in this change; only the client/session primitive and operational documentation are provided.

## Decisions

### D1 — Add narrow lease contracts without changing protocol version

Add these shared wire types and method constants:

```text
ChannelLendParams    { dut: Option<String>, channels: Vec<String>, holder: String }
ChannelLeasePort     { channel: CanonicalChannel, port: String }
ChannelLendResult    { lease: String, hw_id: String, dut: String, channels: Vec<ChannelLeasePort> }
ChannelReleaseParams { lease: String }
ChannelReleaseResult { lease: String, channels: Vec<CanonicalChannel> }
```

Add `ChannelState::Lent` and `ErrorKind::ChannelLent`, with literal wire tests for `lent` and `channel-lent`. Lend sorts its result by canonical locator. Release repeats the token and canonical channel list from acquisition. The lease token is opaque to callers; the manager can use a process-local monotonic counter encoded as a string, avoiding a UUID dependency and token reuse within a daemon lifetime.

`channel-lent` is a `-32000` domain error. Malformed requests, empty/duplicate groups, empty holders, missing ids, and unknown tokens use the existing `invalid-request`; unknown DUT/channel uses `channel-not-found`; an active token presented by another owner uses `channel-lent`. Lend and release notifications receive an `invalid-request` response with a null id and have no side effects.

Keep `PROTOCOL_VERSION == 1` and do not add an unknown-state variant or fallback. Daemon and CLI are deployed from the same version. This is an explicit deployment constraint, not a claim that an older binary can parse a newly added enum value.

### D2 — Acknowledge fd drop in the existing worker

Change the close command to carry a oneshot reply:

```text
Close { reply: oneshot::Sender<()> }
```

The worker sets `backend = None`, dropping the serial handle, and only then sends the reply. It remains alive with no backend and waits for later commands. Always send this close during acquisition, including for an offline slot or a slot with a pending open: the FIFO command order makes any earlier open/write finish before close, and the ack proves the resulting backend was also dropped.

Bump the manager generation when reserving so `Opened`, `Data`, and error events from an earlier attempt cannot alter a reserved or lent slot. A write already queued before Close can finish before the ack; later send/input is rejected by reservation and generation checks. No join is introduced. The detached-thread lifecycle remains unchanged.

Acquisition sends Close to all targets before awaiting their replies. It does not hold the manager state lock while awaiting, so event drain and unrelated channel capture continue. A normal read yields within its existing short timeout; blocking driver open/write has no fixed upper bound and the design deliberately adds no artificial acquisition deadline.

A dropped/failed acknowledgement is not proof of closure. Keep the affected operation in its internal closing state and never return success or reopen merely because the caller cancelled. Do not infer quiescence or roll back from cancellation alone; only definitive close evidence establishes that the fd is gone. This favors safety over fabricating recovery from an uncertain worker state.

Alternatives rejected: joining workers (requires replacing the detached lifecycle and recreating workers on release); waiting a fixed duration (does not prove closure); and assuming oneshot cancellation means the fd is already closed (the sender can disappear during unwinding before every resource's drop is observed).

### D3 — Reserve groups, then commit them atomically

Add an internal per-slot reservation and a manager lease registry. Reservation records the owner and requested group but is not a public state. The registry holds active token records and per-owner completed release records. Disjoint active groups may coexist; any overlap is a conflict, including an identical retry by the same owner.

Reservation and each reconciliation apply are serialized, but no operation/reconciliation mutex is held across close waits. From whole-group reservation until commit or failure, every subsequent reconciliation skips the reserved slot's open/close, lifecycle replacement, port/settings changes, and ring changes:

1. Refresh and validate configuration/enumeration/attribution; resolve the DUT and all canonical/alias targets from one snapshot. Reject empty or duplicate groups before side effects. Bound offline channels are eligible.
2. Under the state lock, verify that every target is unreserved and unleased, reserve the whole group, and bump generations. Send/attach/input and subsequent lend check this reservation; input checks it despite skipping reconciliation. Other channels are not reserved.
3. Close affected subscriptions with `channel-lent`, discarding queued live data. A replay/data write already issued by a connection may complete, but no new delivery starts after reservation. A failed acquisition does not recreate closed attachments.
4. Send all close commands and await all replies without the state lock or a global operation lock. Reservation itself prevents reconciliation from issuing an open meanwhile; the state lock and reconciliation remain available for event handling and other clients' requests.
5. After every ack, reacquire the state lock and publish `lent` plus the active token/owner/holder record for the entire group in one commit. Only then return the result containing the stable pre-lease OS ports. During the wait, list/read and unrelated-channel operations continue from the current pre-lease snapshot, while operations reserved by the group follow their lending rules; no client waits on the lender's connection or close ack and no partial lent group is exposed.

If validation fails before reservation, no fd or attachment changes occur. If closure fails after reservation, attachments stay closed and the safety rule in D2 applies. If the owner disconnects during acquisition, mark the pending owner disconnected; completion rolls back rather than committing an owned lease to a dead connection, and no reopen occurs before closure is known.

Explicit release does not begin with ordinary reconciliation or `state.failure()`, because configuration, discovery, and ambiguity errors must not trap a lease. Under the state lock it validates token/owner, removes the active record, records the completed result for that owner, clears the group's lent/reservation state, and sets non-lent slots to an offline recovery point while retaining rings. It then immediately reconciles before responding, but does not await worker `Opened`.

A completed-token replay returns its recorded result without reconciliation or touching newer leases. Unknown tokens and foreign active tokens have no side effects. Automatic owner cleanup releases every active token and marks any pending acquisition disconnected, then follows the same recovery path.

Alternatives rejected: channel-only release (ABA can release a newer lease); idempotent lend (requires request fingerprints, stored acquisition responses, and late-response handling); and waiting for `capturing` in release (conflates ownership release with driver recovery).

### D4 — Give every server connection an owner and an abort-safe guard

Assign a process-unique owner id when a connection starts and pass it only to lend/release dispatch; it is not wire-visible. Extend the internal channel-service boundary with lend, release, owner cleanup, connection-close enqueueing, and shutdown marking as needed. Production delegates to `ChannelManager`; focused fakes verify wire behavior without USB.

Each connection owns a guard containing its owner id and a synchronous command sender. Normal cleanup explicitly awaits owner release and disarms the guard only after completion. If the task is aborted or unwinds first, `Drop` synchronously sends `ConnectionClosed(owner)` to an unbounded manager command channel. The manager's background command drain performs asynchronous release. Sending is idempotent because owner cleanup is idempotent.

Mark the manager stopping before draining connection tasks on daemon shutdown. ConnectionClosed commands may still be processed during the drain, but stopping suppresses all recovery opens. Abort background worker-event/reconciliation tasks only after connection cleanup has had its chance to enqueue. This uses the existing current-thread runtime safely: guard Drop never awaits and never tries to acquire a Tokio mutex.

The manager emits lease acquire/release diagnostics with token, `hw_id`, canonical channels, escaped holder text, and explicit/connection-closed reason. Inject the existing diagnostics sink into the production manager; test managers can use a test sink. Server-level logging alone is insufficient because abort cleanup occurs in the manager.

Alternatives rejected: relying only on the connection epilogue (not run on abort); awaiting in Drop (impossible and potentially deadlocking); and a lease timer (cannot distinguish a slow vendor operation from a abandoned session and can reopen under a live tool).

### D5 — Reconcile around lent slots without retiring their lifecycle

A reserved slot retains its `hw_id`, DUT/lifecycle membership, pre-lease port/settings, and ring through commit or failure; after commit, the lent slot retains them and its public `lent` state until release. Reconciliation continues to validate all configuration and enumerate/attribute hardware, and it continues ordinary handling for slots that are neither reserved nor lent.

For reserved and lent slots, skip open/close, lifecycle replacement, serial-setting application, port updates, and ring resize. Apply the latest valid settings only after acquisition fails safely or after release. Worker events with old generations are ignored. Board/bridge absence therefore leaves a committed slot lent rather than offline, while a read that is not blocked by a global failure returns the frozen ring.

When a singleton snapshot has a different `hw_id` while any group is reserved, any acquisition close is unresolved, or any lease is active, do not execute the ordinary `state.binding = None` replacement. Preserve the old lifecycle, close/offline only slots that are neither reserved nor lent, and leave reserved/lent slots intact. The snapshot is not relabeled as ambiguity: list/read may still show the old DUT when no other global failure exists. After failed acquisition or final release, a fresh reconciliation can replace the old lifecycle with the new `hw_id`, fresh workers, and fresh rings. No old token, attachment identity, or ring byte crosses that boundary.

For `NoBinding` and ambiguous snapshots, apply offline/conflict behavior only to slots that are neither reserved nor lent. Existing global failure precedence remains for list/read/send/attach/input/new lend. Release and automatic cleanup bypass that gate; if recovery cannot proceed, slots stay offline and the existing error remains visible to later ordinary commands.

### D6 — Keep the internal client session persistent and test through real sockets

Add a small blocking `LeaseSession` in `crates/hand/src/client.rs`, analogous to the attachment session but without streaming. It owns one Unix socket, a writer, a buffered reader, and monotonically increasing request ids. It exposes typed lend/release calls and closes on Drop. It never silently reconnects: reconnecting creates a new owner and must be an explicit caller decision.

Do not route lend through `call_socket_with_params`, whose one-shot lifetime would release immediately. Do not add clap commands or output rendering. The future download caller owns retry policy: after an ambiguous lend result it drops the session and uses a new session with bounded backoff; a `channel-lent` response is never treated as proof that it owns the earlier lease.

Daemon integration tests use real Unix sockets for exact requests/results/errors, multiple owners, same-owner conflict, idempotent release, stale tokens, EOF, and abrupt connection-task cleanup. Manager/worker fakes prove fd-drop ordering, reservation races, no state-lock or global-operation-lock wait, no join, group atomicity, frozen reads, hotplug, replacement, and shutdown behavior. `LeaseSession` unit tests live inside `crates/hand/src/client.rs` and run in the existing `--bin hand` target; no library target is introduced.

For Linux/WSL2 real-CH344 acceptance, use an isolated daemon and a small external-opener script. After lend, verify the daemon no longer has the target tty open and an external process can exclusively open it. Keep that process open across release and verify daemon recovery remains offline; close it and verify ordinary retry reaches capturing. Record actual commands/output and do not generalize the result to untested native macOS/Windows.

### D7 — Document the operational boundary

Update channel design/operator documentation with the lease command table, internal IPC shapes, frozen-read limitation, same-version requirement, and lack of timeout/force release. State that `hand daemon stop` is the escape hatch for an abandoned connected session, but it stops only the daemon; the operator must ensure the external tool has exited before restarting.

Document restart as best-effort. The system serial backend retains serialport's default exclusive-open behavior. A new daemon may repeatedly attempt open while a tool is running, can win a transient close/reopen window, and cannot exclude a non-cooperating opener. No bytes or tokens survive restart.

## Risks / Trade-offs

- [A stuck worker can leave acquisition waiting without a fixed deadline] → Never claim success or reopen while closure is uncertain; keep blocking I/O on its own worker and use daemon stop as the final operator escape.
- [A connected but abandoned download holds a lease indefinitely] → Accepted by ruling C; normal client timeouts/closure and documented daemon stop replace unsafe timer-based reopening.
- [A lost lend response creates an ambiguous owner outcome] → Ruling A rejects idempotent lend; drop the session, allow automatic release, and retry with a new owner rather than guessing.
- [Shutdown abort can bypass async cleanup] → The guard synchronously enqueues ConnectionClosed, and stopping suppresses recovery opens.
- [A different board can appear while the old lifecycle is leased] → Defer lifecycle replacement until final release; never transfer lease state or rings.
- [Adding `lent` breaks older CLI enum decoding] → Ruling B requires same-version deployment and keeps protocol v1; no ineffective partial compatibility layer is added.
- [Lend success may still be followed by external open failure] → Return attribution rather than an availability guarantee; occupied-port behavior remains the external tool's error and daemon recovery follows ordinary retry.
- [Holding a global lock across close waits would block other clients] → Hold no state or operation lock while awaiting; reservation suppresses target reopen, other requests proceed from the pre-lease snapshot, and group members close concurrently.

## Migration Plan

Deploy daemon and CLI together, stopping the old daemon before starting the new one. Stopping intentionally discards old capture and no lease state is migrated. Existing DUT configuration and public channel commands need no changes; only the shared enum/error decoding must come from the same build.

Rollback also stops the daemon and deploys a matching older daemon/CLI pair. Any active lease disappears with the daemon, so first stop the external tool and confirm its ports are closed. No configuration or persistent-state migration is required.
