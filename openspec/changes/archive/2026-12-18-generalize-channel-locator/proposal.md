# Proposal

## Why

A channel locator is one of five fixed names. `hand_contracts` enumerates `serial:0` through `serial:3` and `swd:0`, and the daemon's channel state is five fixed slots indexed by that enumeration, so a board carrying a fifth UART or a second debug channel needs a new host identifier, a contracts release and a daemon release before it can be used at all. The names themselves are fine — a locator is a spelling — but a fixed enumeration makes the host refuse a channel it could otherwise address.

This change makes a locator a value parsed from its spelling. Which channels a board has does not change here: the daemon still binds the same CH344 profile, and the wire format is unchanged, because a locator is the same text it has always been.

## What Changes

- **A locator is a spelling, not an enumeration.** `hand_contracts` carries a channel locator as a value with a kind — `serial` or `swd` — and a number, parsed from `serial:<n>` or `swd:<n>` where `<n>` is a decimal number with no leading zero that fits an unsigned 16-bit integer. Nothing else is a locator: `serial:00`, `swd:01`, `serial:`, `uart:0` and `serial:65536` are malformed and are refused wherever a locator is read. The wire format is unchanged, so every existing locator, every published document and every canonical vector keeps its meaning.
- **Locator order is numeric within a kind**, with every `serial:` locator before every `swd:` one: `serial:9` precedes `serial:10`, and `serial:10` precedes `swd:0`. A lexicographic order would put `serial:10` between `serial:1` and `serial:2`, so the order is stated rather than inherited from comparing text.
- **A well-formed locator the bound board does not have is absent, not an error.** A command naming it fails as `channel-not-found` naming the locators the board has; a malformed spelling fails as `channel-not-found` and addresses no channel. This covers a channel named directly and a channel reached through an alias the resolved document declares.
- **The daemon keys channel state by locator.** `Binding`, `DutChannels` and the lifecycle's channel table hold one entry per bound locator instead of fixed five-element arrays and index lookups. The bound locators are unchanged, because the profile that binds them is unchanged.
- **A product document's channel names are judged by the spelling.** A download target's `channel` and a `channels` entry accept any well-formed locator and refuse a malformed one, and the `swd:` flow-control rule applies to every `swd:` locator.

## Capabilities

### New Capabilities

<!-- None: the change extends existing capabilities; the locator's spelling and order live in control-link, and the host surfaces that read a locator reference them. -->

### Modified Capabilities

- `control-link`: one new requirement fixes a channel locator's spelling and a second fixes its order.
- `channel-management`: a bound board exposes the locators it has in locator order; a locator the board does not have is not found and the failure names the locators it has; the `swd:` flow-control rule covers every `swd:` locator.
- `product-plugin`: a target's `channel` names any well-formed locator, and a malformed spelling is refused.
- `cli-conventions`: a command accepts every well-formed locator, reports the locator rather than the device that carries it, and refuses a value that is not a locator.

## Impact

- **Specifications**: `openspec/specs/{control-link, channel-management, product-plugin, cli-conventions}/spec.md`.
- **Unchanged specs**: `control-link-protocol`, `mcu-target` and `device-management` (no firmware, wire or discovery change), `device-identity`, `ipc-protocol`, `daemon-lifecycle`, `skill-manual`.
- **Firmware**: none.
- **Host**: `host/crates/contracts/src/channel.rs` (the locator value replaces `CanonicalChannel`); `host/crates/daemon/src/channel/{manager.rs, attribution.rs, config.rs}` (state keyed by locator, no fixed five-element array or index lookup); `host/crates/daemon/src/plugin.rs` (channel names judged by spelling, `swd:` flow-control rule for every `swd:` locator). Every caller of `CanonicalChannel::ALL`, `index()` and `parse()` moves with it.
- **Fixtures**: none; a locator is the same text on the wire.
- **Docs**: `doc/design.md`, where the product document's `channel` and the channel sections name the five locators as the whole vocabulary.
- **Compatibility**: no wire change and no behavior change for the five locators in use. A well-formed locator beyond them — `serial:4` — now parses and is then refused as `channel-not-found` naming the channels the board has, where before it was refused as an unknown name; a malformed spelling is refused as before.
- **Sequence**: first of three changes. `add-board-describe` needs the locator value because a board declares its own channel set, and `add-carriers-overlay` needs the board's declarations to overlay.
