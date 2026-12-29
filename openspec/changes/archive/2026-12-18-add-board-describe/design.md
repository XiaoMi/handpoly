# Design

## Context

See `proposal.md` for the motivation and `specs/` for the required behavior. This document
records how the change is built.

The current state that shapes the approach:

- `host/crates/daemon/src/channel/attribution.rs` decides a binding from the USB snapshot
  alone: it hardcodes the CH344 vendor/product and the interface-to-locator table, and it
  requires a complete bridge set before any channel binds — including the board's own
  interface, which is why a bridge-less board binds nothing at all.
- `host/crates/daemon/src/discovery.rs` hardcodes the board's own DUT serial interface as
  interface `6`, next to the fixed control (`2`) and REPL (`0`) projections.
- `host/crates/daemon/src/control.rs` holds one control session per board and caches that
  board's package for the session; a session is dropped when an exchange fails, and a
  publish whose read-back agrees replaces the cached entry immediately.
- `host/crates/daemon/src/channel/manager.rs` keeps channel state keyed by locator since
  `generalize-channel-locator`, so a declared set of any size can become the channel table
  without a second structural change.
- The firmware already has a data-driven board layer (`hand_board_desc_t` in
  `firmware/port/hand_board.h`, per-board directories under `firmware/boards/`) and a
  single source for the USB interface numbers (`firmware/port/usb_desc.h`, which includes
  TinyUSB and pico headers).
- The control link is COBS-framed definite-length CBOR with a fixed key order and a
  4608-byte frame ceiling; unknown map keys are ignored at every level, and an unknown
  method answers `unsupported-method`.

## Goals / Non-Goals

**Goals:**

- The board states which channels it carries because they are part of it; the daemon binds
  only those.
- One matching rule for every kind of carrier: the board's own interfaces and other USB
  devices alike, by identity and interface number.
- No new board requires a daemon release to be usable.
- No carrier's vendor or product id is hardcoded on the host.
- The daemon stores no configuration of its own.

**Non-Goals:**

- Multiple boards bound at once. The daemon still binds exactly one board.
- A product-document overlay for devices attached to a board. That is the follow-up change
  `add-carriers-overlay`; this change binds exactly what the board's own description says.
- A bench-scoped override.
- Uniqueness by USB position. It is not portable across Linux, Windows, macOS and WSL2, so
  it is not offered at all.
- A second board directory in this change. The mechanism is verified on `hand_rp2354b`; a
  MCU-only board is a follow-up change.
- A CLI command that writes declarations.
- Changing the USB identity of any surface (`device-identity` stays untouched).
- Per-declaration optionality or line settings from the board. A `self` channel is optional
  and a `usb` channel is required; serial settings stay the document's.
- A locator kind beyond `serial` and `swd`, which `generalize-channel-locator` owns.

## Decisions

### 1. A new method, not a new `ping` member

`board.describe` is added as the sixth request method.

Alternative: add an optional `board` and channel list to the `ping` result. The decoder
tolerates unknown keys at every level, but that would change `pong.res.bin`, which is
compared byte for byte, and it would carry a static description on every sweep of every
board.

A separate method keeps `ping` and its vector byte-identical and keeps the static description
out of the high-frequency ping path.

The request carries no parameters. A `params` member that is not a map answers
`invalid-params` with `params: expected a map`, the same rule `ping` obeys, so the two
requests share one decoder path.

### 2. The board reports a baseline; the host keeps no board table

The alternative — a host-side table of board models and their channels — was rejected: every
new board and every packaged variant would need a daemon release, and the daemon would
accumulate knowledge the board already has.

A third alternative, carrying the board model in the USB `iProduct`, was rejected by
`device-identity`, which fixes the USB identity as board-agnostic on purpose.

### 3. The baseline is what is soldered onto the board

The baseline names the board's own USB interfaces and the USB devices that are part of the
board: a bridge soldered onto the PCB is as objective as an interface number, and it does not
change when the board moves to another bench. A device attached afterwards is not part of the
board.

`firmware/port/hand_topology.h` holds the description and is included by the board's control
file and by the control-link handler. Its self channels are written against interface
constants, so the numbers are never written twice. Because `usb_desc.h` includes TinyUSB and
pico headers, the interface numbers move to a new `firmware/port/hand_usb_itf.h` that
includes nothing; `usb_desc.h` and `hand_topology.h` both include it, and `hand_topology.h`
stays free of SDK headers.

Compile-time checks (`static_assert`) cover the failure modes that would otherwise appear
only on a bench:

- a self channel's interface number must not collide with another function's interface;
- a soldered carrier's vendor and product id must be non-zero and must not impersonate the
  board's own vendor and product id;
- the reported board model must be the same value as `HAND_BOARD_ID` and the one the REPL
  prints.

`hand_rp2354b` declares the CH344 as four `usb` carriers, one per bridge interface; a board
with no soldered bridge declares none. A board built without a description is not a
supported configuration.

Because the interface that carries `swd:0` is now the board's own declaration, the
discovery projection pinned to interface 6 has no consumer left: attribution matches the
declared interface itself, and the projection's port-name tie-break is never needed, since
two distinct ports claiming one interface are a conflict rather than a choice. It is
deleted rather than generalized.

### 4. The declared channels are recomputed for every binding attempt

The channels declared for a board are read from its description whenever attribution runs.
Nothing is persisted, so there is no stored result to go stale.

The description is cached per `hw_id` and control port name. The cache survives the drop of
a control session — a failed exchange ends the session, not the knowledge that this board
on this port described itself this way — and is discarded when the board stops enumerating
or enumerates on another port. A failed exchange is not cached, so the next command asks
again.

A channel command that arrives before the description is known waits for it, bounded by the
limit the package fill uses. No answer within that bound fails as
`channel-attribution-ambiguous` and says the board's description is not yet known — distinct
from the ambiguity of two boards or two devices — and so does an answer that is not a
description, `unsupported-method` included.

More than one enumerated HAND board short-circuits before any read: the daemon answers
`channel-attribution-ambiguous` without asking a board anything, as it does today.

### 5. A description the daemon cannot trust is refused

The board's answer crosses a trust boundary, so the daemon validates it before it decides a
port: every locator is well formed, no locator appears twice, a `self` interface is
not the control or REPL interface, a `usb` entry's vendor and product id are non-zero and are
not the board's own, a device with more than one port is named by interface, `serial` is
printable ASCII, and `board` is a non-empty printable text. A description that breaks a rule
fails as `channel-attribution-ambiguous` with the offending entry named; no port is opened.
The firmware's compile-time checks cover a board author's mistake; this covers everything
else.

### 6. Carriers match by identity and interface, never by position

For each declaration, the daemon collects the enumerated ports that carry it — a `self`
declaration by the board's own vendor, product and `hw_id` plus the interface number, a
`usb` declaration by vendor, product, the interface number when the declaration names one,
and the serial when it names one. Exactly one distinct port binds. No port is ambiguity for
a `usb` declaration; more than one distinct port claiming one declaration is ambiguity.
Identical reports of one OS port and one interface collapse before matching; two distinct
port names claiming the same interface never do.

No carrier's vendor or product id is hardcoded in the daemon: `CH344_VID`, `CH344_PID` and
`CH344_INTERFACES` leave the host crate completely, and the only USB vendor and product id
the host knows is HAND's own (`device-identity`), used to locate the board and to refuse a
carrier impersonating it.

A `self` declaration whose interface is absent leaves that channel `offline` and binds the
others, which is today's behavior for `swd:0`.

Why not match by USB position: `serialport` exposes `Location { bus_id, port_chain }`, but
the three hosts model it differently, and under WSL2 `usbipd` attaches the device to a
virtual host controller, so the physical topology is gone. A match that cannot be promised
on every supported host is not offered.

### 7. A serial number selects a device only when a declaration names one

A declaration may carry a `serial`; the baseline rarely can, because a board cannot know
what a packager will program into an attached device. When a declaration names one, the
reported serial must equal it after both are normalized to ASCII upper case — case folding
because hosts report the same descriptor string differently. A declaration without a serial
matches a device that reports none or any; a serial no declaration names never decides a
locator.

### 8. The declared set is the lifecycle's channel table

The declared set decides which channels exist, and it is not a type of its own: the manager
keeps one slot per declared locator, keyed by the locator, and creates no slot, worker or
ring for a locator no declaration names. The table distinguishes the two states a missing
port cannot: a declared channel whose device is absent, which is listed and `offline`, and a
channel the board does not declare, which is not listed, not lendable and never opened.

That table is read at four gates in `manager.rs` — binding application, channel listing,
locator resolution and reconciliation — and by the worker-event path, which looks a slot up
by the locator its event carries. It is ordered by the locator order `control-link` defines,
so a listing and a lend result need no sort of their own.

### 9. The daemon writes no configuration

Nothing about a board's channels is stored on the host. The description lives in the board's
firmware and is read over the control link. The state directory keeps the lock, the log and
the endpoint it has today.

## Risks / Trade-offs

- **The control link becomes a precondition for binding** → the description is cached per
  `hw_id` and control port and survives a dropped session, so one failed exchange does not
  unbind a board; a board whose control port cannot be opened at all still refuses, which is
  the safe answer.
- **Two identical devices cannot be told apart** → the refusal names the remedy: a `usb`
  declaration may carry a serial for one of them. A bench that only distinguishes two
  bridges by where they are plugged in cannot be bound; that is a deliberate refusal.
- **The description frame is larger than a ping frame** → a five-channel baseline encodes to
  a few hundred bytes, far below the 4608-byte ceiling, and it travels once per board and
  port rather than per ping.
- **A board declares locators the host has never seen** → a well-formed locator is accepted
  whatever its number, and one no declaration names is absent rather than an error, so an
  unknown channel is a `channel-not-found` naming what the board declares.

## Migration Plan

Firmware and daemon ship together: a board must answer `board.describe` to be bound at all,
and a board whose firmware predates the method is refused with the same
`channel-attribution-ambiguous` a board that never answers gets.

## Open Questions

None that change the specs, the approach or the tasks. Deferred, each with the condition
that would bring it back:

- a bench-scoped override, when one board must be wired differently on two benches without
  republishing;
- telling two identical devices apart beyond a declared serial, when a bench must bind both;
- a MCU-only board directory, when such a board joins the repository.
