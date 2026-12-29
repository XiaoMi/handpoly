# Design

## Context

See `proposal.md` for the motivation and `specs/` for the required behavior. This document
records how the change is built.

The current state that shapes the approach:

- `host/crates/contracts/src/channel.rs` fixes the vocabulary: `CanonicalChannel` is a
  five-variant enumeration whose `ALL` array, `index()` and `parse()` are the only way a
  host names a channel, and whose doc comment ties `serial:0` through `serial:3` to the
  CH344 interface map.
- `host/crates/daemon/src/channel/manager.rs` keeps channel state in fixed five-element
  arrays indexed by `CanonicalChannel::index()`, and `attribution.rs`'s `Binding` and
  `config.rs`'s `DutChannels` are fixed five-element arrays too.
- `host/crates/daemon/src/plugin.rs` validates a document's channel names against the same
  enumeration and applies the `swd:0`-only flow-control rule.
- The control link is COBS-framed definite-length CBOR with a fixed key order; a locator
  travels as text, and unknown map keys are ignored at every level.
- `is_reserved_channel_name` already reserves every `serial:<digits>` and `swd:<digits>`
  spelling as an alias, so widening the locator range does not collide with the alias rule.

## Goals / Non-Goals

**Goals:**

- A locator is a value whose validity is its spelling, so no host release is needed for a
  board to carry a channel the host has never seen.
- One stated order for locators, shared by every surface that lists channels.
- No fixed array length or index survives in the daemon's channel state.
- No observable change for the five locators in use, on the wire or in a command's answer.

**Non-Goals:**

- Which channels a board has. Attribution still binds the hardcoded CH344 profile; a board
  that declares its own channels is the follow-up change `add-board-describe`.
- A locator kind beyond `serial` and `swd`. The two prefixes stay the whole vocabulary, so
  a channel is never named after a device or a protocol this version does not know.
- Any firmware, wire or fixture change. A locator is the same text it has always been.
- A new error kind. A locator the board does not have and a value that is not a locator
  both fail as `channel-not-found`.

## Decisions

### 1. A locator is a spelling, not an enumeration

`hand_contracts` stops fixing five channel names. A locator is a value carrying a kind —
`serial` or `swd` — and a number, and it is valid when it is spelled `serial:<n>` or
`swd:<n>` with `<n>` a decimal number with no leading zero that fits an unsigned 16-bit
integer. Nothing else is a locator: `serial:00`, `swd:01`, `serial:`, `uart:0` and
`serial:65536` are malformed and are refused wherever a locator is read, because a malformed
spelling can only be a mistake.

Why a 16-bit bound rather than any number: the bound keeps a locator a small value a host
can hold, compare and print without an allocation, and it is far above any channel count a
board will declare. Why no leading zero: `serial:00` and `serial:0` would otherwise be two
spellings of one channel, and a host could not tell which one a document meant.

The wire format is unchanged — a locator is the same text it has always been — so every
existing locator, every published document and every canonical vector keeps its meaning.

### 2. Locator order is numeric within a kind

Locator order is numeric within a kind, with every `serial:` locator before every `swd:` one:
`serial:0` through `serial:9`, then `serial:10`, then `swd:0`. A lexicographic order would
put `serial:10` between `serial:1` and `serial:2`, so the order is stated rather than
inherited from comparing text, and every surface that lists channels uses it.

### 3. A locator the board does not have is absent, not an error

A well-formed locator the bound board does not have names no channel of that board, so it
is not listed, not lendable and never opened, and a command naming it fails as
`channel-not-found` naming the locators the board has. A malformed spelling fails as
`channel-not-found` and addresses no channel. That is what keeps a board with more channels
than today's five usable without a host change, while a malformed spelling still fails
loudly. How many locators one board may have is bounded by what its description can carry,
not by a count fixed in the host.

### 4. Channel state is keyed by locator

The daemon's channel state is keyed by the locator, not by an index into a fixed array:
`Binding` and `DutChannels` hold one entry per bound locator, and the manager keeps one slot,
worker and ring per bound locator. The bound locators are still the profile's five, because
attribution has not changed; what changes is that nothing in the host assumes there are
five. This is what lets the follow-up change make the channel table follow a board's own
declarations.

### 5. The document's names are judged by the same spelling

A download target's `channel` and a `channels` entry accept any well-formed locator and
refuse a malformed one, so a document may name a channel this host build has never bound.
The `swd:` flow-control rule — flow control is `none` on a debug channel — applies to every
`swd:` locator rather than to `swd:0` alone, because the rule is about the kind, not about
the number.

## Risks / Trade-offs

- **A host accepts a locator it has never bound** → it is then refused as
  `channel-not-found` naming the channels the board has, so a typo and a channel the board
  lacks are told apart by the answer rather than by a parse failure.
- **A locator kind beyond `serial` and `swd` appears on a board** → it is malformed and is
  refused, which is the safe answer for a vocabulary this version does not know.
- **Numeric order differs from the text order a person expects** → the order is stated in
  `control-link` and every listing follows it, so `serial:10` never sorts before `serial:2`.

## Migration Plan

None. No wire change, no fixture change and no behavior change for the five locators in
use; a well-formed locator beyond them is refused as `channel-not-found` naming the board's
channels instead of as an unknown name.

## Open Questions

None that change the specs, the approach or the tasks. Deferred, with the condition that
would bring it back: a locator kind beyond `serial` and `swd`, when a board carries a
channel that is neither a UART nor a debug port.
