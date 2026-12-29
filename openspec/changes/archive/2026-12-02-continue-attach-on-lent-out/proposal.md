# Proposal

## Why

Lending an attached channel to an external tool currently terminates the attachment, forcing the operator to reconnect after each download. The existing attachment should instead wait through the exclusive handoff, explain what is happening, and resume automatically when the same channel is available again.

## What Changes

- **BREAKING**: Existing attachments survive reservation and committed lending instead of ending with `channel-lent`; new attachments to reserved or lent channels still fail immediately.
- Add ordered daemon-to-attachment `channel.lease` notifications for committed lending (`lent`), lease end (`released`), and actual post-lease capture recovery (`resumed`). Release alone must not claim that the port has reopened.
- Add an ordered, id-less `channel.inputRefused` notification for input refused while the channel is reserved, lent, or recovering. Refusal is never delivered as a structured error, and every structured error on an attachment remains terminal.
- Render three English progress lines on stderr, prefixed by CLI-local RFC 3339 UTC timestamps at second resolution. The lending line names the holder and tells the operator to wait or detach with `Ctrl-A Ctrl-C`.
- Keep paused input rejected, never buffered for later writing. Warn once per continuous pause in an established CLI attachment, including the offline recovery window.
- Preserve the attachment connection, ring cursor, raw terminal mode, and open recording file throughout the pause. Deliver only actual captured bytes, without replaying history or inventing external-tool output.
- Keep lifecycle notices and byte delivery ordered and bounded. Preserve EOF/escape detach, slow-client isolation, owner cleanup, replacement-board boundaries, and shutdown safety.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `channel-management`: Change existing-attachment lease behavior; specify lifecycle and input-refusal notifications, timestamped progress, nonterminal paused-input refusal, terminal structured errors, and same-board recovery while preserving the existing channel payload contracts.

## Impact

- Contracts: `crates/contracts/src/channel.rs` and its exports gain the lifecycle and input-refusal notification shapes; channel data, attach acknowledgements, list states, lease tokens, and request/result shapes stay unchanged.
- Daemon: `crates/daemon/src/channel/manager.rs` retains subscriptions and publishes ordered lifecycle and refusal events; `crates/daemon/src/server.rs` carries those events through the dedicated connection and its existing input-end drain.
- CLI: `crates/hand/src/client.rs`, `attach.rs`, and `output.rs` decode/render notices, treat `channel.inputRefused` as nonterminal, and keep every structured error terminal. Reuse the existing `hand-daemon` timestamp formatter; no new dependency or platform-specific time API is needed.
- Tests and documentation: Update affected manager/server doubles, Unix PTY and Windows pipe/console cases, `crates/hand/src/skill.md`, README attachment/lease guidance, and matching design notes. Do not correct unrelated stale download documentation in this change.
- Daemon and CLI remain a same-build deployment using IPC protocol `1`; older clients are not promised to understand the new notifications. No firmware, control-link protocol, public lend/release CLI, lease timeout, reconnect loop, or new-attach waiting behavior is added.
- Required implementation verification hosts: native Windows, Linux, and macOS. The proposal adds no platform capability deferral.
