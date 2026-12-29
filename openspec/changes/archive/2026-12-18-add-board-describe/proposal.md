# Proposal

## Why

Channel attribution hardcodes the CH344 bridge: the daemon refuses to bind any channel unless exactly one complete CH344 interface set (VID `0x1a86` / PID `0x55d5`, interfaces 0/2/4/6) is enumerated. A board without that bridge therefore fails attribution outright — observed live on a MCU-only build, where `hand channel ls` returns `channel-attribution-ambiguous (the CH344 interface 0 is missing)` and even the board's own `swd:0` cannot bind. A per-board table hardcoded in the daemon does not scale to new boards.

The board must say what it is. What a board can state objectively is what is soldered onto it; a device attached afterwards is a property of the product it was packaged into, which the follow-up change `add-carriers-overlay` lets a product document declare.

## What Changes

- **Baseline — what the board objectively is.** New `control-link` method `board.describe` (6th method; `ping` and `pong.res.bin` stay byte-identical). The result carries `board` (identical to `HAND_BOARD_ID` and REPL `hand.board`) and `channels`: `self` entries (the board's own USB CDC interfaces, by interface number) and `usb` entries (devices soldered onto the board, by VID:PID plus optional interface and serial). Firmware derives the baseline at build time from the USB descriptor's interface constants through a new `firmware/port/hand_topology.h`, with compile-time cross-checks. Canonical vectors `describe.req.bin` / `describe.res.bin` are added alongside the untouched `pong.res.bin`.
- **The daemon binds only what the board declares.** The hardcoded CH344 profile is dropped: attribution matches each declaration by identity and interface, refuses a description it cannot trust, and binds nothing the board does not declare. No carrier's vendor or product id is hardcoded on the host: the daemon knows only HAND's own USB identity. The declared channels are recomputed for every binding attempt and no merged result is stored.
- **A declared channel whose device is absent is listed and `offline`**; a channel no declaration names is not listed and not lendable, and a command naming it fails as `channel-not-found` naming the locators declared for the board.
- **The description is cached per `hw_id` and control port**, survives a dropped session, and a failed exchange is not cached. A channel command that arrives before the description is known waits for it for a bounded time; a board that answers anything but a description — `unsupported-method` included — is refused as `channel-attribution-ambiguous` saying the description is not yet known.
- **The discovery projection pinned to interface 6 is removed**, because the interface that carries `swd:0` is the board's own declaration.

Net effect: `hand_rp2354b` binds its 5 channels; a build whose baseline declares no carrier binds `swd:0` alone and ignores stray CH344/CP2102 devices.

## Capabilities

### New Capabilities

<!-- None: the change extends existing capabilities; the new method lives in control-link and control-link-protocol, the baseline in mcu-target, and the binding rules in channel-management. -->

### Modified Capabilities

- `control-link`: method set grows from 5 to 6 with `board.describe` (request/response structure, key order, `board` identity constraint); canonical vectors gain `describe.req.bin` / `describe.res.bin` while `pong.res.bin` stays byte-identical.
- `control-link-protocol`: dispatch table gains `board.describe` (answered on core 0, no core 1 dependency); the firmware's encoder reproduces the new response vector and its decoder accepts the new request vector.
- `mcu-target`: each board derives its baseline at build time from the USB descriptor via `hand_topology.h`, with compile-time cross-checks (self interface numbers vs USB descriptor constants, `board` == `HAND_BOARD_ID`, soldered carrier VID/PID non-zero and not impersonating the board).
- `channel-management`: the core change — attribution generalized from the hardcoded CH344 profile to the board's declarations; identity-and-interface matching with explicit refusal rules; host-side validation of the board's description; a per-board declared set that decides which channels exist; the description cache and the bounded wait; a locator the board does not declare is absent rather than an error.
- `device-management`: `channel ls` answers the board's declared channels; the discovery projection pinned to interface 6 is removed, because the interface that carries `swd:0` is the board's own declaration.
- `cli-conventions`: one locator name may be carried by different devices on different boards, and a command naming a locator the board does not declare fails as `channel-not-found`.
- `skill-manual`: a board declares the channels it carries, a locator names a logical channel, the daemon binds only what the board declares, and the host keeps no per-board file.

## Impact

- **Specifications**: `openspec/specs/{control-link, control-link-protocol, mcu-target, channel-management, device-management, cli-conventions, skill-manual}/spec.md`.
- **Unchanged specs**: `device-identity` (USB identity stays board-agnostic — the premise the design builds on), `ipc-protocol` (`channel.list` keeps its shape), `daemon-lifecycle` (the daemon still writes no configuration), `product-plugin` (the document's `carriers` member is the follow-up change).
- **Firmware**: new `firmware/port/hand_usb_itf.h` (interface numbers only) and `firmware/port/hand_topology.h`; touched `firmware/port/{usb_desc.h, hand_board.h, ctl_proto.{h,c}}`, `firmware/boards/hand_rp2354b/board_config.h` (or `board_ctrl.c`) for the soldered CH344 declaration.
- **Host**: `host/crates/control-link/src/message.rs` and `tests/vectors.rs` (new method and vectors); `host/crates/daemon/src/control.rs` (the description exchange and its cache), `host/crates/daemon/src/channel/{attribution.rs, manager.rs}` (declarations, matching, declared set), `host/crates/daemon/src/discovery.rs` (the interface-6 projection is deleted).
- **Fixtures**: `openspec/fixtures/control-link/generate.py` generates and `--check`s `describe.req.bin` / `describe.res.bin`.
- **Docs**: `doc/hardware.md` (what a board declares) and the attribution wording in `doc/design.md` (§1.3 table, §2, §3).
- **Compatibility**: additive on the wire — a protocol-0 optional method, unknown keys ignored at every level, `ping` / `pong.res.bin` byte-identical. The daemon keeps no built-in profile: a board whose firmware does not answer `board.describe` has no baseline, so the daemon refuses it as `channel-attribution-ambiguous` instead of guessing a binding.
- **Sequence**: second of three changes. It needs `generalize-channel-locator`, because a board declares locators the host must be able to hold; `add-carriers-overlay` builds on the baseline this change introduces.
