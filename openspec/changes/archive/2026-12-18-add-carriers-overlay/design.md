# Design

## Context

See `proposal.md` for the motivation and `specs/` for the required behavior. This document
records how the change is built.

The current state that shapes the approach:

- `host/crates/daemon/src/plugin.rs` loads the product document, ignores unknown members on
  purpose, and validates `channels` and `download`; the manifest section of a published
  package is the document's exact bytes, so a member the loader keeps travels through
  `hand device setup` and `hand device dump` unchanged.
- `host/crates/daemon/src/control.rs` caches the board's package for the session, and a
  publish whose read-back agrees replaces the cached entry immediately.
- `add-board-describe` makes the daemon bind the channels a board's baseline declares and
  recompute them for every binding attempt, so an overlay needs no stored merge: it is
  another set of declarations read at the same moment.
- A board's baseline can name a device's vendor, product, interface and serial, but it
  cannot know what a packager will attach or program into an attached device.

## Goals / Non-Goals

**Goals:**

- A product states the devices attached to the board it was packaged into, and the daemon
  binds them with the board's own channels.
- An overlay can never weaken the baseline: it cannot re-point, remove or replace a channel
  the board declares.
- A mistyped carrier declaration fails loudly instead of silently dropping a channel's
  device.
- A published overlay takes effect on the next binding attempt, with no restart.

**Non-Goals:**

- A bench-scoped override. An overlay travels with the product, not with the bench: the same
  board wired differently on two benches is two products, each with its own document.
- A CLI command that writes `carriers`. `hand device setup` publishes the document.
- A local `.hand/plugin.json` changing a binding. The overlay is read from the board's
  published package, as channel settings are.
- Any firmware or wire change.

## Decisions

### 1. The product document overlays carriers sparsely

`plugin.json` gains one `carriers` member: an array of `usb` declarations for channels the
packaging adds. The overlay is a sparse patch, not a second baseline:

- it adds a channel the baseline does not declare; that entry carries `vid`, `pid` and
  `interface`;
- for a channel the baseline already declares, it may add only `serial`;
- it never changes a baseline entry's `vid`, `pid` or `interface`, never removes an entry,
  and never declares a `self` channel — a `self` channel is something only the board can
  state;
- an entry whose `vid`, `pid` or `interface` differs from the baseline entry for the same
  channel fails as `config-invalid` naming the document, so a baseline that changed under a
  newer firmware cannot be silently re-pointed at another device.

Why a sparse patch rather than a second baseline: a document that restated the whole channel
set would go stale the moment a board's firmware changed, and a stale restatement is a wrong
binding. A patch can only add, and an addition that contradicts the board is refused.

### 2. `carriers` is validated strictly

`carriers` is validated strictly, unlike the rest of the document: an unknown member or a
malformed value inside it fails as `config-invalid` naming the document. Unknown members are
ignored elsewhere because a document may carry members of a newer version; a typo in a
carrier declaration would otherwise drop a channel's device without a word.

### 3. The overlay is read from the cached manifest, for every binding attempt

The binding reads the overlay from the cached manifest of the board's published package —
the same document the daemon already uses for channel settings — so `hand device setup` is
the writer, `hand device dump` round-trips it, and a local `.hand/plugin.json` is checked but
never changes a binding. A board that publishes no package, or whose package failed
validation, has no overlay.

The merge is recomputed whenever attribution runs and is never persisted, so there is no
stored result to go stale. A publish whose read-back agrees replaces the cached package, and
the next binding attempt therefore uses the new `carriers` without a restart, a replug or a
new session.

### 4. The daemon writes no configuration

Nothing about an overlay is stored on the host. The overlay lives in the package published
to the board, the baseline lives in the board's firmware, and the merge happens in memory.

## Risks / Trade-offs

- **An overlay outlives the baseline it was written against** → an entry whose identity
  differs from the baseline fails as `config-invalid` naming the document, and an overlay
  can never remove or re-point a baseline channel.
- **The overlay is product-scoped** → the same board wired differently on two benches needs
  two documents and two packages. A bench-scoped override would need a host-side store,
  which this design deliberately does not add.
- **Two identical attached devices cannot be told apart** → the refusal names the remedy: a
  carrier entry may declare a serial for one of them.

## Migration Plan

None beyond publishing. A product that adds `carriers` to its document and publishes it takes
effect on the next binding attempt; removing the member restores the baseline. A document
without `carriers` is unaffected.

## Open Questions

None that change the specs, the approach or the tasks. Deferred, each with the condition
that would bring it back:

- a bench-scoped override, when one board must be wired differently on two benches without
  republishing;
- a command that writes `carriers` without editing the document, when packaging needs it.
