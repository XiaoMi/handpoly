# Proposal

## Why

The firmware gains a DUT serial port on the debug header's two lines, SWCLK
and SWDIO, reachable from the host as a CDC interface appended at interface 6
(`hand-fw` changes `add-hand-board-module` and `add-swd-uart-bridge`). The host
today knows only the four CH344 channels: their locators are `serial:N`,
attribution requires a complete CH344 bridge, and nothing looks for a port on
the board's own USB device. Without this change the new port is an unnamed tty
that no `hand channel` command can select, configure, attach to, read or lend.

## What Changes

- A fifth canonical channel, `swd:0`, on every bound board: the board's own
  DUT serial interface, found by USB interface number 6 with the same vendor,
  product and serial as the board's control interface.
- It is managed together with the CH344 channels: `channel ls`, `read`,
  `attach` and `send`, the capture ring, offline detection and leases all apply
  to it. A product document may declare its settings, and a `download` target
  may name it.
- It is optional by nature: a board without that interface (older firmware)
  still binds its four CH344 channels, and `swd:0` then reports `offline`.
- Serial settings apply as for every channel, with one exception: `swd:0`
  accepts no flow control other than `none`.
- Limits stated up front: the host cannot see whether the board's debug lines
  currently carry the serial function, so `swd:0` reports `capturing`
  whenever its port is open. A bit rate above what the board's UART can
  produce is clamped by the board without telling the host.

Out of scope: switching the line function from the host (a script does that
through `hand call`), any state beyond `capturing`, `offline` and `lent`, a
change to the IPC protocol version, and mux-aware state.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `channel-management`: binding and ambiguity rules cover the board's own
  serial interface; `swd:0` joins the canonical channels; the listing shows
  five rows; offline detection covers the new port; its settings rule; and
  its blindness to the line function is stated.
- `device-management`: discovery projects the board's DUT serial port beside
  the control and REPL ports.
- `product-plugin`: a `download` target may name `swd:0`.

## Impact

- Code: the canonical channel set and everything sized to four
  (`crates/contracts/src/channel.rs`, the binding's per-channel port array and
  the attribution in `crates/daemon/src/channel/attribution.rs`, plugin
  validation in `crates/daemon/src/plugin.rs`, the channel manager's rings and
  lease groups, the channel IPC results and the `hand channel` output); the
  port projection in `crates/daemon/src/discovery.rs`; configuration
  validation for the flow-control rule.
- Protocol: `channel.list` gains one row per bound board. Method names,
  parameter shapes and protocol version `1` do not change, and daemon and CLI
  must still be the same build.
- Platforms: interface numbers identify the port on Linux and Windows the
  same way they already identify the REPL and control ports.
- Firmware dependency: the port exists only with firmware carrying
  `add-swd-uart-bridge`. Before that, `swd:0` is `offline` on every board and
  the four CH344 channels are unaffected.
- Acceptance: the workspace's Cargo checks on Linux and Windows, the bench
  fixtures extended with a board that reports interface 6 and one that does
  not, and an on-bench run against firmware that has the port.
