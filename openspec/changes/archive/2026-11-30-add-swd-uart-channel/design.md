# Design

## Context

See proposal.md for motivation. The current state that shapes the approach:

- The canonical channels are a closed set of four, `serial:0` to `serial:3`
  (`crates/contracts/src/channel.rs`). The set's size and each channel's index
  are baked in: the index is also the ring slot, and the manager, the resolved
  settings, the binding's port array and the plugin validation all carry
  fixed-size arrays of four (`crates/daemon/src/channel/manager.rs`,
  `attribution.rs`, `crates/daemon/src/plugin.rs`).
- Attribution is CH344-only: binding needs one `hw_id`, taken from the board's
  control interface, and one complete `1a86:55d5` interface set mapped by
  interface number.
- Discovery already projects two ports per board by USB interface number with
  the board's vendor, product and serial: the control port (interface 2) and
  the REPL port (interface 0) (`crates/daemon/src/discovery.rs`). Interface
  numbers identify these ports on Linux and on Windows.
- Channel state is a closed set of three, `capturing`, `offline` and `lent`,
  and daemon and CLI must be the same build at protocol version `1`
  (`channel-management`, "First-version state boundaries").
- The channel's `transport` is an enumeration whose only wire value today is
  `serial`.
- An in-flight change, `cover-download-on-windows`, reworks the download test
  suite.

## Goals / Non-Goals

**Goals:**

- `swd:0` behaves like a channel an existing command can already handle: no
  new command, method, state or JSON member.
- A board that lacks the new interface loses nothing it has today.
- Every place that assumes four channels fails to compile rather than
  silently keeping four.

**Non-Goals:**

- Reporting or changing the board's line function.
- A second transport kind, a mux-aware state, a new error kind.

## Decisions

- **D1 — A fifth canonical channel, not a parallel concept.** `swd:0` joins
  the canonical set and flows through the manager, the IPC methods, the CLI
  and the leases unchanged. Alternative rejected: a separate "board serial
  port" object outside the channel manager. Every command would need a second
  path to reach it, and leases, rings and settings would be duplicated.

- **D2 — Attribution by the bound board's identity and interface 6; optional
  for binding.** The port belongs to the board whose control interface is
  bound: same vendor, product and serial, interface number 6. A board without
  it still binds its four CH344 channels, and `swd:0` is `offline`. Two ports
  of the bound board claiming interface 6 are an attribution conflict, like a
  duplicate CH344 interface. Alternatives rejected: making the interface
  required for binding (older firmware would lose all channels), and a state
  such as `unsupported` (the state set is fixed, and an older CLI could not
  decode a new value).

- **D3 — `swd:0` sorts after `serial:3` and takes the next index.** Indexes
  0 to 3 keep their meaning as ring slots and ordering keys, so existing
  tests, JSON order and any saved ordering are undisturbed.

- **D4 — Transport stays `serial`.** The column says what kind of link a row
  is, and the locator already says where its lines are. Alternative rejected:
  a second transport variant, which would add a wire value for no behavior.

- **D5 — Flow control `none` only, enforced where a product document is
  validated.** One rule covers both sources — the cached package manifest and a
  local `.hand/plugin.json` — across `plugin check`, `device setup`, bind-time
  package load and lease resolution. Alternative rejected: accepting another
  value and ignoring it. A user would believe RTS/CTS or XON/XOFF is in effect
  on two wires that cannot carry the first and a port that does not interpret
  the second.

- **D6 — No inference of the line function.** The daemon opens the port and
  reports `capturing` exactly as for any channel. Nothing is added to the IPC
  and protocol version `1` stays. The cost is stated in the spec: `send`
  reports what the port accepted, which the board may discard.

- **D7 — The port projection mirrors the REPL projection.** Same vendor,
  product and serial, interface 6, one enumeration, name that sorts first, no
  port opened. The mechanism already works on both platforms.

- **D8 — No host-side bit-rate ceiling.** The host keeps its one rule, a
  non-zero `u32`, and the board clamps silently, as the firmware's capability
  states.

## Risks / Trade-offs

- [A board on older firmware shows `swd:0` as `offline` all the time] →
  expected and specified; the four CH344 channels are unaffected. The retry
  for a missing interface must stay an enumeration lookup, with no repeated
  open attempts or log noise.
- [`send` on `swd:0` reports bytes the board discards while the lines carry
  SWD] → stated in the spec and the README; a script function can print the
  function through `hand call`.
- [A newer daemon with an older CLI] → excluded by the existing same-build
  rule; no new state or member is introduced anyway.
- [Overlap with `cover-download-on-windows` in download code and tests] →
  sequence the two changes or rebase; a `download` target on `swd:0` touches
  validation and the download suite's fixtures.
- [Everything sized to four is spread across crates] → size the arrays from
  the canonical set's length so a miss is a compile error, and add a test per
  affected surface.
- [Interface numbers on Windows] → the same mechanism the control and REPL
  projections rely on; verified natively on Windows in this change.
- [A download target on `swd:0` hands an external tool the board's own CDC
  port] → intended: that is how a UART bootloader tool reaches the debug
  header's lines, through the lease's port exactly as for a CH344 channel.

## Migration Plan

Additive: `channel.list` gains one row per bound board and one locator
becomes valid. Daemon and CLI are deployed together as today. Rollback is a
revert; no persisted state changes shape.
