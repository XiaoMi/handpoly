# Proposal

## Why

A product wired onto a Pico 2 often has a spare UART on pins nothing else uses,
and the board cannot know which: only the product document does. Today the
document's `carriers` can name an attached USB device, never the board's own
peripheral. Letting a `board` carrier name a peripheral type and its pins, and
having the firmware instantiate it at boot from its own copy of the package,
turns the spare UART into a channel with no firmware change per product and no
USB interface. The firmware refuses a carrier it cannot apply and says why.

This is the third of three changes. It builds on `rebuild-channel-model`'s
declaration and channel table and on `carry-channels-on-control-link`'s control
endpoint, which carries the channel.

## What Changes

- **BREAKING** (document): a `carriers` entry loses `kind` and gains `device`:
  `attached`, which is what `kind: usb` was, or `board`. A `board` entry carries
  `peripheral` (this version defines `uart`) and its pins by role (`tx`, `rx`).
  It states no transport — the peripheral's — and no instance; the firmware
  allocates the first PL011 no build-time channel uses. Strict validation is
  retained: a `board` entry carrying `transport`, `vid`, `pid`, `interface` or
  `serial`, an unknown peripheral, a missing or extra pin role, or a pin out of
  range fails as `config-invalid`.
- The package gains a type-`3` section: the `board` entries as a CBOR array with
  keys `channel`, `peripheral`, then the pins in role order, derived from the
  manifest alone so that a dumped document rebuilds the same package byte for
  byte. `plugin check` reports `carriers` and the `channels` section.
- The firmware reads the section once at boot, applies what it can, appends the
  channels to its table, reserves their pins, and reports the rest in
  `board.describe`'s new `refused` list, each `{channel, reason}`. A publish takes
  effect at the next boot. A malformed section refuses every carrier.
- A carrier is refused for a pin that does not exist, is reserved (a rail, a mux,
  a debug line) or is taken by an earlier carrier, for a peripheral type the
  firmware does not instantiate, or when no instance is free.
- The daemon merges only `attached` entries over the description and learns
  `board` channels from the description alone. A document's `channels` entry for
  a `board` carrier's channel is judged at load — members by the peripheral's
  transport, `flow_control: none` only — without a board attached.
- A refusal reaches only the commands that need the document (`download`, a
  lease) as `config-invalid` naming the document, the channel and the board's
  reason; `channel ls` and `channel read` say nothing about it.
- The `pico2` board's build-time `uart:0` entry from `carry-channels-on-control-link`
  is removed: a carrier declares the same lines on any free locator.
- The manual states the `carriers` wording for the two device kinds, that a
  `board` entry takes effect at the next boot, is refused when its pins or
  peripheral are unavailable, and that its channel cannot be handed to an
  external tool. No endpoint, stream or control-link wording enters the manual.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `control-link`: `board.describe` carries `refused`; the refusals requirement;
  the describe vector pins an empty list.
- `control-link-protocol`: the description answer carries `refusals`; the
  firmware encodes the pinned description including it.
- `channel-management`: only `attached` entries overlay the description; a
  `board` carrier's settings are judged at load; a refusal is reported to
  document-dependent commands.
- `product-plugin`: the `carriers` shape with `device: attached | board`; the
  type-`3` section and its encoding; the check's reporting; the carrier rules.
- `mcu-target`: the boot-time application of `board` carriers, the refusals, the
  carrier's UART instance; the `pico2` build-time control channel removed.
- `skill-manual`: the `carriers` wording for the two device kinds.

## Impact

- **Document**: `carriers` entries change shape; a document written for
  `kind: usb` fails `hand plugin check` as `config-invalid` naming the entry.
- **Host**: `crates/daemon/src/plugin/mod.rs` (carriers decode and rules, the
  peripheral-to-transport table, the load-time settings rule),
  `plugin_package/mod.rs` (the type-`3` builder, `inspect`, section names),
  `channel/attribution/` (attached-only overlay), `channel/manager/` (surfacing
  `refused`), the `plugin check` output, `device dump`'s round trip.
- **Firmware**: a new boot-time reader over `file_store` (locate the type-`3`
  section, QCBor decode), allocation and pin reservation with refusals, the
  table's run-time tail, `board.describe` with `refused` in `ctl_proto.c`;
  `boards/pico2/board_ctrl.c` loses `uart:0`.
- **Fixtures**: `openspec/fixtures/plugin-package/plugin.pkg` regenerated from a
  tree with one `board` carrier; `describe.res.bin` gains `refused`.
- **Docs**: the skill manual's carriers section, `doc/design.md`'s
  product-document paragraph, `firmware/docs/hand-module.md`.
- **Verification**: host gates on Linux; both boards build; a `pico2` board run
  with a carrier on GPIO4/5 through `ls/send/read/attach`, three refusals, and
  `device dump` → `plugin check` reproducing the package.
