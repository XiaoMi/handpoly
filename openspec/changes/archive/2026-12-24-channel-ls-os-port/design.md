# Design

## Context

See `proposal.md` — Why. The state this change touches:

- **The row on the wire.** `hand_contracts::ChannelEntry` (`host/crates/contracts/src/channel/mod.rs:335`)
  has `dut`, `channel`, `alias`, `transport`, `state` and the two `#[serde(default)]` rates. It has no
  `deny_unknown_fields`, so a build that predates a member already ignores it. `hand` decodes the
  `channel.list` answer into `ChannelList` and re-serializes it for `--json`
  (`host/crates/hand/src/channel.rs:19`, `host/crates/hand/src/output/mod.rs:225`), so the contracts
  type decides both the JSON and the table.
- **The port the daemon already holds.** `Channel` (`host/crates/daemon/src/channel/manager/mod.rs:3019`)
  carries `port: Option<String>`. `Lifecycle::new` seeds it from `AttributedChannel.port` — the
  `SerialPortInfo.port_name` USB attribution resolved for that channel
  (`host/crates/daemon/src/channel/attribution/mod.rs:25`). `apply_binding` sets it when the attributed
  name changes (`:2707`), clears it when the online board reports the channel's interface missing
  (`:2694`) and clears it in `bind_control_stream`; it skips a leased slot before touching it;
  `apply_offline` (`:2722`) closes handles without touching it; `lease_ports` (`:2138`) lends
  exactly `slot.port` (`:2165`). No other state tracks a port, and nothing reads it back as a key.
- **How a row is built.** `ChannelManager::list` (`:1019`) maps `lifecycle.channels` — a `BTreeMap`
  keyed by `CanonicalChannel`, so rows already run in locator order — into `ChannelEntry`.
- **The table.** `channels_to` prints an absent alias as `-` and a missing rate as `N/A`; `optional()`
  prints any other missing value as `-`.
- **The tests that pin the row.** Contracts: `entry` (`contracts/src/channel/tests.rs:17`),
  `channel_list_shapes_are_exact`, `locator_payloads_round_trip_unchanged`. Daemon integration:
  `entry` and `list_returns_the_five_field_rows_in_locator_order`
  (`daemon/tests/serve_channel.rs:340`, `:363`). Manager: `row_for` and `assert_rates`
  (`daemon/src/channel/manager/tests/throughput.rs:15`, `:26`). CLI: `entry`, the JSON-exactness case,
  the table case and the no-`warning` case (`hand/tests/channel_commands.rs:129`, `:155`, `:211`,
  `:290`).
- **The documents that state the complete channel facts.** `host/crates/hand/src/skill.md` (the
  "Three nouns" sentence and the `hand channel ls` paragraph) and `doc/design.md:66` and `:183`.

## Goals / Non-Goals

**Goals:**

- One row member, one column, one source: the daemon's existing per-channel binding state.
- Identical behavior on Windows, Linux and macOS, with no `cfg`-gated difference and no new
  dependency, enumeration, port open or board call.
- Both wire directions stay compatible at protocol version `1`.

**Non-Goals:**

- Any change to attribution, lease behavior, the control-link wire, the firmware or the CLI surface.
- A stable or canonical port identity: `/dev/serial/by-id`, persistent USB port paths, Windows COM
  alias mapping and symlink resolution stay out.
- Any presence, freeness or openability claim about a port.

## Decisions

**D1 — `port` is a plain optional member of `ChannelEntry`.** `port: Option<String>` with
`#[serde(default)]` and no `skip_serializing_if`, placed after `alias` and before `transport`, so the
serialized order is `dut`, `channel`, `alias`, `port`, `transport`, `state`, `tx_bytes_per_sec`,
`rx_bytes_per_sec` and every encoding writes the member (`null` where there is none). *Alternative
rejected:* a nested object (`endpoint`, or a `port` object carrying VID/PID/interface). It would
change the row from a flat list of facts into a declaration object the listing deliberately does not
expose.

**D2 — The value is `slot.port.clone()` in `ChannelManager::list`, and nothing else.** The listing
already reconciles and already holds the binding; cloning the slot's assigned port adds no
enumeration, no open and no board call, and cannot disagree with the port the daemon actually opened
or lent. *Alternatives rejected:* enumerating `serialport::available_ports()` again in `list` (a second
snapshot that can disagree with the binding and makes the answer depend on enumeration at answer
time); asking the board (a protocol call the listing must not make).

**D3 — The name is passed through verbatim.** It is `SerialPortInfo.port_name` as the OS reports it:
`COM5` on Windows, `/dev/ttyUSB0` or `/dev/ttyACM1` on Linux, `/dev/cu.*` on macOS. No prefix is
synthesized from VID/PID or transport, no path is canonicalized and no symlink is resolved, because a
synthesized or normalized name is a name the OS never reported and may not open.

**D4 — Per-state behavior is the existing `slot.port` lifecycle, not a new rule.** `capturing`:
the currently attributed name. `lent`: the assigned name, which `apply_binding` leaves untouched for a
leased slot, so it equals what `channel.lend` returned and stays that for the whole lease. `offline`:
the last assigned name where the daemon retains it (open failure, occupied port, a board that
vanished with the binding retained), and `null` where it has none (the online board reports the
interface missing, which already clears it). A control-stream channel is `null` in every state,
because `bind_control_stream` clears the slot's port and the board's control-link port is not this
channel's port. `list` therefore needs no state machine: one clone per row.

**D5 — A missing port prints `-`; `N/A` stays for rates.** `-` is what the table already prints for an
absent alias and what the download report prints for a missing port, and a port is a name, not a
measurement. `--json` prints `null` because the member is never skipped.

**D6 — `port` is output only.** Attribution keeps deriving locators from `board.describe` declarations
and USB VID/PID/interface/serial matching; the listing never uses a port name as a lookup key, so a
name that changes between enumerations cannot change which channel a locator names.

**D7 — The manual describes a channel without a port without naming internals.** `skill.md` says such
a channel reports `null` (JSON) and `-` (table) and that a `port` name is mapping information, not a
promise that an external tool may open it while the daemon captures. It does not add `endpoint`,
`stream` or control-link wording to the channel or carriers sections, which the `skill-manual`
carriers requirement forbids there.

**D8 — `doc/design.md` changes only where it is falsified.** The `channel ls` bullet gains `port` and
the `PORT` header, and the sentence that says a `lent` row adds no port field is corrected. No other
line of that file is touched.

## Risks / Trade-offs

- [A reader takes a reported `port` as "this port is free for my tool"] → The spec and the manual state
  that `port` is the logical-to-OS-port mapping only; `state` alone expresses availability, and a
  `lent` row's port is held by the lease.
- [An `offline` row keeps a name the OS no longer reports] → By design it is the last port the daemon
  assigned; the slot's port is replaced at the next attribution and cleared when the online board
  reports the interface missing, and a channel the daemon holds no port for reports `null`.
- [A mixed daemon/CLI pair] → `port` is additive and optional in both directions: an older daemon's
  row decodes to `None` and renders `null` / `-`, and an older CLI ignores the member. Contracts tests
  pin the present, the absent and the unknown-member forms.
- [Cross-platform assurance] → The value is `port_name` from the existing `serialport` enumeration with
  no platform branch, so the capability is the same on every host; native Windows and macOS execution
  is not available on this Linux host and is reported as not verified rather than assumed.
