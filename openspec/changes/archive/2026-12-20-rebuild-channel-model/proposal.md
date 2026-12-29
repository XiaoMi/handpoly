# Proposal

## Why

A channel is one concept wearing three unrelated facts in one field: its name
(`serial:0`, `swd:0`), the protocol its bytes speak (UART) and how the host
reaches it (an OS serial port). Today `kind: self | usb` conflates the last two
and the locator prefix carries the first; the DUT serial port is named `swd:0`
although it is a UART, and the host derives a flow-control rule from the `swd:`
prefix. I2C, SPI, SWO and SEGGER RTT do not fit this shape, and neither does a
product that turns a Pico 2's spare UART into a channel.

This is the first of three changes that rebuild the model before the first new
transport lands, so that each of them adds one thing and nothing else:

1. `rebuild-channel-model` (this one): the declaration, the locator and the
   firmware's statement of its channels.
2. `carry-channels-on-control-link`: the `control` endpoint and its streams.
3. `instantiate-board-carriers`: a product document's `board` carriers.

## What Changes

- **BREAKING**: a channel declaration becomes three orthogonal facts — `channel`
  (a stable name), `transport` (the protocol the bytes speak; this change
  defines `uart`) and `endpoint` (how the host reaches it: a `usb` interface on
  the board's own device or on an attached one). `kind: self | usb` is removed.
- **BREAKING**: a channel locator is `<word>:<n>`, where `<word>` is a lowercase
  identifier of one to sixteen characters, not a closed set of `serial` and
  `swd`. The word names nothing but the channel; the host derives no behavior
  from it, and orders channels by word, then number. `swd:0` keeps its name.
- **BREAKING**: control-link protocol version `1`. `board.describe` carries the
  new declaration shape; no method is added or removed. The canonical vectors
  are regenerated.
- The daemon binds a channel by its endpoint and judges a document's settings
  against the channel's `transport`. The `swd:` flow-control rule becomes a rule
  the daemon derives from the declaration: a UART the firmware drives — a `usb`
  endpoint on the `board` device — is an instance of the firmware's `uart`
  peripheral, which has no handshake lines, so it accepts `flow_control: none`
  only; an attached device's UART takes the setting through its OS port as before.
- **BREAKING** (CLI JSON): `hand channel ls` prints the declared `transport` in
  the `TRANSPORT` column and the JSON row carries it, so a UART row reads `uart`
  where it read `serial`. No endpoint member appears in any CLI output, document
  or error text.
- The firmware keeps one channel table per board. `hand_topology.h`, the
  `HAND_BOARD_SWD_INTERFACE` and `HAND_BOARD_USB_CARRIER_*` macros and the
  `self`/`usb` encoder branch are removed; `board.describe` is encoded by
  walking the table.
- The product document's `carriers` member is unchanged: an entry still carries
  `kind: usb`, still overlays an attached device, and may now name any locator.
  `carriers` itself changes in `instantiate-board-carriers`.

## Capabilities

### New Capabilities

None: the change rebuilds the model inside the capabilities that already own it.

### Modified Capabilities

- `control-link`: protocol version `1`; the declaration shape (`channel`,
  `transport`, `endpoint` with a `usb` endpoint on a `board` or `attached`
  device); the open locator spelling and its order; the canonical vectors.
- `control-link-protocol`: the firmware encodes `board.describe` from its
  channel table and reproduces the regenerated vectors.
- `channel-management`: attribution by endpoint, settings judged by the
  channel's transport, the endpoint-derived flow-control rule, the `TRANSPORT`
  column, and the overlay restated in the endpoint vocabulary.
- `product-plugin`: the two rules that assumed a closed locator set — a
  carrier's `kind` and a download target's channel value.
- `mcu-target`: one channel table per board replaces the descriptor-derived
  baseline.
- `skill-manual`: the manual says a locator's word decides nothing and names
  `transport` as the one fact the host reports beyond name and state.

## Impact

- **Wire**: control-link protocol `1`. Daemon and firmware are rebuilt together;
  no mixed-version deployment is supported (design.md).
- **Firmware**: `port/hand_board.h` (the channel table), both
  `boards/*/board_ctrl.c` and `board_config.h`, `port/ctl_proto.c` (describe
  from the table, `protocol` `1`); `port/hand_topology.h` deleted.
- **Host**: `crates/control-link/src/message/`, `crates/contracts/src/channel/`,
  `crates/daemon/src/channel/attribution/` and `config.rs`, `plugin/mod.rs` (the
  two locator rules, the transport-member table), `crates/hand/src/` (the
  `TRANSPORT` column).
- **Fixtures**: `openspec/fixtures/control-link/pong.res.bin` and
  `describe.res.bin` regenerated; the README byte tables updated.
- **Docs**: `doc/design.md` §1.3, `doc/hardware.md` §10,
  `firmware/docs/hand-module.md`, `host/crates/hand/src/skill.md`.
- **Verification**: host gates on Linux; firmware builds for both boards; a
  `pico2` board run through `hand channel ls/send/read/attach` on `swd:0` and a
  `download` to it.
