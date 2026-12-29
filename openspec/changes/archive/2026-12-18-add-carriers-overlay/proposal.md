# Proposal

## Why

The baseline a board reports covers what is soldered onto it. A device attached afterwards — a packaged CP2102 wired to a board's header — carries a channel the firmware cannot know, so after `add-board-describe` the daemon binds nothing for it. The product document is where a product states what was attached to the board it was packaged into, and `hand device setup` already publishes that document to the board.

## What Changes

- **The product document gains one `carriers` member**: an array of `usb` declarations for channels the packaging adds, at most one entry per channel locator. Each entry carries `channel`, `kind` `usb`, a non-zero `vid` and `pid` and an `interface` number, and may carry a `serial` string of printable ASCII.
- **The overlay is a sparse patch, not a second baseline.** It adds a channel the baseline lacks; for a channel the baseline already declares it may add only a serial number; it never changes a baseline entry's `vid`, `pid` or `interface`, never removes an entry and never declares a `self` channel — a `self` channel is something only the board can state. An entry that breaks one of these rules fails as `config-invalid` naming the document, so a baseline that changed under a newer firmware cannot be silently re-pointed at another device.
- **`carriers` is validated strictly**, unlike the rest of the document: an unknown member or a malformed value inside it fails as `config-invalid` naming the document, because a typo in a carrier declaration would otherwise drop a channel's device without a word.
- **`carriers` declares no channel setting**: a carrier entry carries no serial setting and no alias, and a channel entry's settings do not decide a carrier.
- **The overlay is read from the cached manifest of the board's published package** — the same document the daemon already uses for channel settings — and merged over the baseline for every binding attempt, with no merged result stored. A publish whose read-back agrees therefore takes effect on the next binding attempt, without a daemon restart, a replug or a new session. A board that publishes no package, or whose package failed validation, has no overlay.

Net effect: a packaged board binds `swd:0` plus the attached device its document declares, and a board with no document binds its baseline alone.

## Capabilities

### New Capabilities

<!-- None: the change extends existing capabilities; the member lives in product-plugin and the merge rules in channel-management. -->

### Modified Capabilities

- `product-plugin`: the document's `carriers` member, its strict validation and its independence from channel settings; the offline check validates it without a board.
- `channel-management`: the overlay merge rules, the refusal of an overlay that would change the baseline, and the rule that a published overlay takes effect on the next binding attempt.
- `skill-manual`: where a document overlays carriers and how it is published.

## Impact

- **Specifications**: `openspec/specs/{product-plugin, channel-management, skill-manual}/spec.md`.
- **Unchanged specs**: `control-link`, `control-link-protocol`, `mcu-target` and `device-management` (no wire, firmware or discovery change), `device-identity`, `ipc-protocol`, `daemon-lifecycle`, `cli-conventions`.
- **Firmware**: none.
- **Host**: `host/crates/daemon/src/plugin.rs` (the `carriers` member in the document shape, the validated `Plugin` and the host-independent `Manifest`, and its strict rules); `host/crates/daemon/src/channel/attribution.rs` and `manager.rs` (the sparse merge over the board's baseline for every binding attempt); `hand device setup` and `hand device dump` carry the member through unchanged.
- **Fixtures**: none; the canonical package vector's document declares no carrier.
- **Docs**: `doc/design.md`'s product-document paragraph, and the skill manual in `host/crates/hand/src/skill.md`.
- **Compatibility**: additive document member. A document without `carriers` behaves exactly as before, and a board that publishes no package keeps its baseline.
- **Sequence**: third of three changes. It needs `add-board-describe`, whose baseline it overlays, and `generalize-channel-locator`, whose locator spelling its entries are judged by.
