# Proposal

## Why

A future download workflow must let a vendor tool open a daemon-attributed serial port without racing daemon capture, hotplug recovery, or stale cleanup. The channel manager currently has no way to prove that a worker has closed its fd, no connection-scoped ownership for temporary exclusive use, and no safe way to resume capture afterward.

## What Changes

- Add the public channel state `lent` and structured `channel-lent` domain error while retaining the existing list fields, newline-delimited JSON-RPC transport, and protocol version `1`; require same-version daemon/CLI deployment rather than unknown-state compatibility.
- Add internal `channel.lend` and `channel.release` IPC methods. Lend resolves a nonempty canonical/alias group, returns an opaque lease token and canonical channel/OS-port pairs, and succeeds only after every target worker acknowledges that it dropped its fd. No user-level lend/release CLI is added.
- Make group acquisition atomic through reservation, attachment termination, concurrent worker close acknowledgements, and one commit point. A conflicting lend, including an identical retry by the same owner, returns `channel-lent`; no idempotent lend is provided.
- Bind leases to their IPC connection. Release requires token and owner, is idempotent for that owner's completed token, prevents stale-token ABA, and immediately triggers recovery without promising that capture has resumed. Normal disconnect and abort-safe connection cleanup release all owned leases without a timer or force-release operation.
- Preserve frozen pre-lease rings for reads, reject lent send/attach/input, keep lent channels stable through hotplug and global errors, and prevent a different `hw_id` from retiring or inheriting an actively leased lifecycle.
- Document daemon restart as best-effort exclusive-open/offline retry, with no persisted lease or ring. Document `hand daemon stop` as the operator escape hatch, including that it does not terminate an external vendor tool.
- Add a long-lived internal lease client session and focused worker, manager, IPC, connection-cleanup, hotplug, and external-opener tests.

## Capabilities

### New Capabilities

None. Lease behavior extends the existing channel-management capability.

### Modified Capabilities

- `channel-management`: Adds lease acquisition/release, `lent` state and command behavior, connection ownership, hotplug/replacement rules, and daemon-restart boundaries; updates the ten affected existing requirements and adds five lease requirements.

## Impact

- `crates/contracts`: channel state, lend/release method and payload contracts, and the new error kind; protocol version remains unchanged.
- `crates/daemon`: worker close acknowledgement, manager lease state and reconciliation, IPC dispatch, connection ownership and abort-safe cleanup, logs, and focused fake-port/socket tests.
- `crates/hand`: an internal long-lived lease client session only; no public CLI command or rendering changes.
- Documentation: channel lease semantics, same-version deployment, frozen-read limits, and the `hand daemon stop` recovery procedure.
- Dependencies and unrelated behavior: no new dependency is required. Target configuration, vendor tools, download orchestration, `download --target all`, flash-result handling, public lease CLI, mux awareness, persistent leases, lease timeouts, and force release are excluded.
