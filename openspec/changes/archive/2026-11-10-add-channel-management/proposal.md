# Proposal

## Why

The daemon currently discovers boards but does not open or retain their CH344 serial ports, so callers cannot inspect captured logs or interact with a DUT without giving up daemon-owned capture. Add the four serial channels as daemon-managed resources so capture survives CLI sessions and every caller uses the same safe, deterministic port attribution.

## What Changes

- Add `hand channel ls`, `read`, `attach`, and `send`, with the agreed `--dut`, `--tail`, `--record`, `--raw`, and `--json` forms, raw-byte streaming by default, and base64 JSON/JSONL output where applicable.
- Add daemon-owned capture workers and bounded per-channel ring buffers. Retain buffers across attach/detach and link loss, discard them on daemon exit, and retry offline links automatically.
- Attribute channels only for one online HAND board and one complete CH344 bridge: use the MCU control interface's `hw_id` as board identity and map CH344 `1a86:55d5` interfaces `0`, `2`, `4`, and `6` to `serial:0` through `serial:3`.
- Reject incomplete or duplicate interface sets and multi-board attribution as `channel-attribution-ambiguous`; never infer channel order from tty names or enumeration order, and never use CH344 serial numbers as board identity.
- Add `channel.list`, `channel.read`, `channel.attach`, and `channel.send` IPC methods plus `channel.data` and `channel.input` notifications for full-duplex attachments.
- Support configured channel aliases and serial line settings while providing four canonical channels with defaults for an unconfigured board.
- Limit this change to single-board automatic binding and to offline detection for board removal, CH344 removal, and ports that cannot be opened, including ports held by another process. Defer mux-aware offline transitions and download-driven `lent` transitions.
- Update `doc/design.md` to replace the obsolete CH344-serial attribution assumption with the confirmed model.

## Capabilities

### New Capabilities

- `channel-management`: Owns serial-channel attribution, daemon-held capture, buffered reads, full-duplex attachments, writes, and their CLI/IPC contracts.

### Modified Capabilities

None. The existing device, daemon, CLI, and IPC capabilities remain unchanged; channel-specific behavior is defined by the new capability.

## Impact

- `crates/contracts`: channel request/result types, wire method and notification names, channel states, and structured channel errors.
- `crates/daemon`: CH344 attribution, configuration projection, serial workers, capture rings, attachment subscriptions, hotplug/open retry, and asynchronous streaming dispatch.
- `crates/hand`: the `channel` command group, parameterized and streaming IPC client support, raw/JSON rendering, stdin input, and recording.
- Configuration: optional channel aliases, line parameters, line endings, and buffer capacities extend the existing per-DUT JSON files without changing their identity contract.
- Dependencies: `serialport` and `tokio` are already present; base64 support enters for binary JSON payloads. No firmware, persistent capture storage, download flow, or board control-link protocol is included.
- Documentation and validation: update the channel design documentation and cover the new behavior with fake-port/unit tests, daemon and CLI integration tests, and explicit real-CH344 acceptance checks.
