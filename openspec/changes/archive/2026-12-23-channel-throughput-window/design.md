# Design

## Context

See `proposal.md` — Why. The state this change touches:

- **The row on the wire.** `hand_contracts::ChannelEntry` (`host/crates/contracts/src/channel/mod.rs:335`)
  has `dut`, `channel`, `alias`, `transport`, `state`; `ChannelList` wraps a `Vec<ChannelEntry>`.
  The struct has no `deny_unknown_fields`, so an older CLI already ignores members it does not
  know. `hand` decodes the answer into `ChannelList` and re-serializes it for `--json`
  (`host/crates/hand/src/channel.rs:19`, `host/crates/hand/src/output/mod.rs:225`), so whatever
  the contracts type writes is what the CLI prints.
- **How a row is built.** `ChannelManager::list` (`host/crates/daemon/src/channel/manager/mod.rs:1016`)
  reconciles, then maps `State::rows()` (`:2388`) — the same `ChannelStatus` rows `channels()`
  reports, carrying a `detail` the list drops — into `ChannelEntry` (`:1034`).
- **Where bytes enter a channel.** `Channel::capture` (`manager/mod.rs:2967`) is the one funnel:
  it pushes into the ring and delivers to subscriptions. `apply` (`:1682`) calls it for
  `WorkerEventKind::Data` (`:1713`) after dropping an event whose generation is not the slot's
  current one, so a stale open attempt's bytes never reach it. Serial bytes arrive through the
  worker thread (`worker/mod.rs:111-120`); control-link stream bytes arrive through
  `RouteDelivery::frame` (`manager/mod.rs:2725`), which turns a frame into the same
  `WorkerEventKind::Data`.
- **Where bytes leave a channel.** `send` (`:1068`) and attachment `input` (`:1126`) resolve a
  `WriteTarget` (`:2868`) and await `write_worker` (`:1194`) or `write_stream` (`:1176`). The
  worker replies `Ok(bytes.len())` after `write_all` (`worker/mod.rs:227`); a stream write
  replies the control link's `accepted`, which may be smaller than the request. A failed write
  returns an error and, on the port path, closes the handle.
- **Where a REPL exchange writes.** A call's or a warm-up's exchange writes through
  `Exchange::write` (`host/crates/daemon/src/control/mod.rs:1649-1654`), which calls the
  session backend's `stream_write(REPL_STREAM, data)` directly and returns the board's
  `accepted` count. That path never passes through the channel manager: the manager's own
  stream writes go through `Control::stream_write` (`:1165`) and `serve_stream_turn`'s Write
  arm (`:1539`). The session's inbound frames fan out through `StreamRoutes` (`:511-570`):
  `bind` holds at most one bound route per stream - the channel's `RouteDelivery`, replaced
  whenever the manager rebinds - and `attach` holds the captures of running exchanges
  (`ExchangeCapture`, `:1605`). `StreamRoute` (`:493`) has `frame` and `ended`; its three
  implementors are `RouteDelivery`, `ExchangeCapture` and the tests' `RecordingRoute`
  (`control/tests.rs:3065`).
- **Where a stream channel reopens in place.** `bind_control_stream`
  (`manager/mod.rs:2806`) rebinds the channel's route on every reconciliation and, when it
  is due, bumps the slot's generation and starts a new open (`spawn_stream_open`) without
  ever setting a state other than `Capturing`.
- **Where a channel stops being `capturing`.** `Channel::close` (`:3037`), `Channel::end_lease`
  (`:3030`) and `open_unless_stopping`'s stopping branch (`:3020`); the failure arm of `apply`
  (`:1703`); the session-gone branch of `bind_control_stream`; the lend commit (`:2224`); and a
  replaced binding, which builds a new `Lifecycle` with new `Channel`s
  (`Lifecycle::new`, `:2535`). `Channel::bump_generation` (`:3049`) changes the generation
  without changing the state.
- **Constants.** `POLL_INTERVAL` (`manager/mod.rs:39`) and `OPEN_SETTLE` (`:49`) are the
  manager's timing constants; `channel/mod.rs` declares the channel modules.
- **Tests that pin the row.** Contracts: `entry` (`contracts/src/channel/tests.rs:17`),
  `channel_list_shapes_are_exact` (`:67`) and `locator_payloads_round_trip_unchanged` (`:596`).
  Daemon integration: `entry` (`daemon/tests/serve_channel.rs:340`) and
  `list_returns_the_five_field_rows_in_locator_order` (`:363`). CLI:
  `entry` (`hand/tests/channel_commands.rs:129`), the JSON-exactness case (`:155`), the table
  shape case (`:211`, header list at `:249`) and the no-`warning` case (`:290`).
  `daemon/tests/windows_slow_dispatch.rs` builds empty `ChannelList`s only, so it needs no edit.
- **The stale documentation line.** `doc/design.md:66` still describes the five-member row
  and the five headers of `channel ls`.

## Goals / Non-Goals

**Goals:**

- One structure owns the window: fixed memory, no clock of its own, instants supplied by its
  callers, so its unit test drives synthetic instants.
- One counting point per direction and per write path: `Channel::capture` for received
  bytes, the successful return of a write for written bytes - the manager's own writes and a
  REPL exchange's writes alike.
- One clearing rule: a channel that is not `capturing` has no window content, and a new open
  attempt starts from zero even on a channel that never left `capturing`.
- The two members are optional on the wire and the CLI renders both the present and the
  absent form.

**Non-Goals:**

- No change to `ChannelStatus`, to the status rows, to any state, error kind, IPC method or to
  IPC protocol version `1`.
- No clock in the window structure, no timestamps in the capture ring, no per-byte instants,
  no cumulative counters, no flag or parameter.
- No change to the control link or the firmware.

## Decisions

- **D1 — Two optional members on `ChannelEntry`.** `tx_bytes_per_sec` and
  `rx_bytes_per_sec` are `Option<u64>` with `#[serde(default)]` and no
  `skip_serializing_if`. Absent on the wire decodes to `None`; every encoding writes both
  members, `null` where there is no rate. That is what makes a `lent`/`offline` row carry
  `null` (alignment 6) and an older daemon's row render as `null` after the CLI's
  decode-and-re-emit (alignment 7), with no special case in `hand`. Alternative rejected:
  skipping `None` on encode — the CLI would then print a row without the members and the
  "renders as `null`" rule would need its own path.

- **D2 — The window is one small type in its own module.**
  `host/crates/daemon/src/channel/throughput.rs` (`mod throughput;` in `channel/mod.rs`,
  crate-private like `worker`) holds one direction's window: a fixed array of 30 buckets of
  100 ms, each with its start instant and its byte count, plus the anchor the buckets are
  aligned to. Its API takes instants — `record(at, bytes)`, `bytes(now)`, `clear()` — and
  reads no clock, so the unit test supplies synthetic `Instant`s. `bytes(now)` sums the
  buckets whose start instant is at or after `now - THROUGHPUT_WINDOW` and nothing else
  (whole-bucket expiry, the lead's ruling). `clear()` empties every bucket and drops the
  anchor, so the next `record` aligns a fresh grid. `THROUGHPUT_WINDOW: Duration =
  Duration::from_secs(3)` is declared in `manager/mod.rs` beside `POLL_INTERVAL` and
  `OPEN_SETTLE` (alignment 2); the bucket count and width are derived from it in the window
  module so the two cannot drift. A `Channel` owns two of them, one per direction.
  Alternative rejected: deriving the window from the capture ring's positions — the ring is
  bounded by bytes, so a high rate evicts bytes the window still needs (alignment, out of
  scope).

- **D3 — The instant travels with the event.** `std::time::Instant` is the time base. The
  worker stamps `Instant::now()` right after a read returns bytes and carries it in
  `WorkerEventKind::Data { at, bytes }`; `RouteDelivery::frame` stamps at frame arrival; a
  successful write is stamped where it returns. `apply` passes the event's instant into
  `Channel::capture(bytes, at, exchange_held)`, which records the received bytes; `apply`
  reads no clock (alignment 4). The manager's own `Instant::now()` is read once per `list`
  call, as the query instant.

- **D4 — Written bytes are recorded after the write returns, under the same session.** A
  write runs without the state lock, so after `write_worker`/`write_stream` returns
  `Ok(written)` the manager stamps the instant, re-takes the state lock and records
  `written` bytes in the slot's TX window — but only while that slot is still the one the
  write went to: same generation as the `WriteTarget` it resolved, still `capturing`, not
  leased. Otherwise the bytes count nothing, because the window of the session that wrote
  them has been cleared or replaced. `WriteTarget::Stream` therefore carries the slot's
  generation too. Both `send` and attachment `input` record; a failed write records nothing
  (alignment 5). Alternative rejected: an `Arc<Mutex<…>>` window shared with the write path —
  it would let a write that outlived its session write into a newer session's window.

- **D5 — A window is cleared whenever a channel stops being `capturing`, and whenever a new
  open attempt starts.** Every site that sets a state other than `Capturing` clears the
  slot's two windows: `Channel::close`, `Channel::end_lease`, `open_unless_stopping`'s
  stopping branch, `apply`'s failure arm, the session-gone branch of `bind_control_stream`
  and the lend commit. A replaced binding needs nothing: its `Channel`s are new. Entering
  `capturing` clears nothing, because the window is already empty by then (alignment 8).
  Beside those, both places that start a new open attempt clear as well: `Channel::open` and
  the due path of `bind_control_stream`, where the slot's generation is bumped and
  `spawn_stream_open` is dispatched (B1, the lead's ruling from alignment 8). The second
  half is what a control-link stream channel needs: `bind_control_stream` reopens it in
  place without ever leaving `capturing`, so without it a rate carried the previous
  session's bytes into the next one, and frames that arrived after a failed open counted in
  the next session (review nit N6). `bump_generation` alone still clears nothing: it is not
  an open attempt.

- **D6 — Rows.** `list` takes one `now` and builds each `ChannelEntry` from its slot: a
  `capturing` slot reports `Some(bytes(now) / THROUGHPUT_WINDOW.as_secs())` per direction, an
  integer floor; every other state reports `None`. `State::rows()` and `ChannelStatus` stay
  as they are, so status rows gain nothing (alignment 6).

- **D7 — The table.** `output::channels_to` pushes two more header cells, `TX` and `RX`, and
  two more cells per row: `N/A` for `None`, otherwise the rate with the unit that fits it
  (alignment 9). The JSON path needs no change: it re-emits `ChannelList`, which D1 makes
  carry both members.

- **D8 — How a rate cell is rendered.** Below 1024
  the cell prints the integer and `B/s`; below 1024² it prints the value in `KiB/s` with one
  decimal; otherwise it prints the value in `MiB/s` with one decimal. The alignment fixes the
  unit set, not the thresholds or the precision; the lead confirmed this rendering, which
  follows the binary unit names, keeps the three units reachable and the column narrow.

- **D9 — The manual.** `skill.md`'s "Three nouns" sentence and its `channel ls` paragraph are
  updated, the first to the human's approved wording ("the only fact beyond its name, state
  and throughput rate the host reports"), the second to name the `TX` and `RX` columns
  (lead's ruling; `skill-manual` delta).

- **D10 — Spec adaptation.** The `channel-management` delta re-states the Channel listing
  requirement with the two members and the two headers, its lent scenario with "reports no
  throughput", and the last sentence and last scenario of "Answers without state and recovery
  paths skip the open-settle wait" so the new members are permitted; the new behaviour is
  ADDED requirements. "A rate never spans two port sessions" also names a new open attempt
  on a channel that never left `capturing`, and "Written bytes count on success" names a
  REPL exchange's write beside `channel send` and an attachment's input. The `skill-manual`
  delta changes one clause. No REMOVED requirement, no direct main-spec edit.

- **D11 — A REPL exchange's write counts through the stream's bound route (B2, the human's
  ruling).** `StreamRoute` gains one required method,
  `fn written(&self, bytes: u64, at: std::time::Instant)`, with no default, so no implementor
  can silently drop a count; `ExchangeCapture` implements it as a no-op, because a capture
  collects frames and nothing else. `StreamRoutes` gains one method that resolves the
  stream's bound route, never an exchange's capture. `Exchange::write` resolves that route
  before it calls `stream_write` and notifies it after the write returns `Ok(accepted)`, with
  `accepted` and `Instant::now()` taken on the session thread right where the write returned;
  a refused write reports nothing, and nothing else of the control session or the exchange
  changes. Resolving before the write is what keeps a write inside the session that issued it:
  a route looked up after the write could already be the next session's. The manager's `RouteDelivery`
  implements `written` by sending a `WorkerEvent` of a new kind carrying the instant and the
  byte count with its channel and generation - the shape `frame` already uses - and `apply`
  records it in the slot's TX window under the predicate `record_written` uses: the slot
  still has that generation, is `capturing` and is not leased. Every successful write
  therefore counts exactly once, by the count it reports, at the instant it returned, into
  the window of the session that wrote it. The manager's own `send`/`input` path (D4) and the
  exchange path are disjoint and never both fire for one write: an exchange writes on the
  session backend and never through `Control::stream_write`.
  Alternatives rejected: (i) a second per-stream registry and a new `StreamSource` method to
  bind a write listener - two bindings per open attempt to keep in sync, which is the class
  of defect B1 was; (ii) one funnel in the session's write path (`serve_stream_turn`'s Write
  arm and `Exchange::write`) - the session knows no slot generation, and the manager's own
  stream writes would be counted twice unless D4's stream branch were removed; (iii) a shared
  `Arc<Mutex<…>>` window handed to `Control` - `Control` holds no manager handle, and the
  only wiring that would give it one (`server.rs`) is outside the boundary.
  Consequence: the notification is asynchronous, so an exchange's write is recorded when
  `apply` runs, at the instant the write returned; a write that was in flight when the slot's
  generation moved is dropped by the generation check, whichever side of the move it returns
  on, as D4 requires.

- **D12 — Boundary and documentation (B3, the lead's ruling).** The change's boundary widens
  to `host/crates/daemon/src/control/` for D11 alone, and to `doc/design.md` for the
  `channel ls` sentence at `:66`, which gains the two members and the two headers; no other
  line of that file changes. `host/crates/daemon/src/repl/` stays out: D11 touches neither
  the framing nor the transport trait.

## Risks / Trade-offs

- [A rate can omit up to 100 ms of bytes that are still inside the window] → Accepted by the
  lead's ruling: whole-bucket expiry keeps "bytes older than the window do not count" true in
  every case; the edge rule is stated in the spec and pinned by the window's unit test.
- [A write that returns after its channel closed or was lent records nothing] → By design
  (D4): those bytes belong to a session whose window no longer exists, and a rate must never
  mix sessions.
- [The worker and the stream route now carry an instant] → `WorkerEvent` stays a plain
  `Debug` enum; the extra field is crate-internal and crosses no wire.
- [An exchange's write and a manager write could both count one write] → They cannot: the
  two paths are disjoint (D11), `record_written` still records only the manager's own
  `send`/`input` writes, and the focused tests on both sides pin "once".
- [A required method on the public `StreamRoute` trait touches every implementor] → There
  are three (`RouteDelivery`, `ExchangeCapture`, `RecordingRoute` in `control/tests.rs`), all
  inside the boundary; the workspace gates would catch any other.
- [An exchange's write is recorded when `apply` runs, not when it returns] → The instant
  travels with the event (D3, D11), so a lagging apply cannot move it out of the window; a
  write that was in flight when a new open attempt started is dropped by the generation check.
- [Two more `Option` fields on a public contracts struct] → Every construction site is known
  (four: contracts tests twice, `serve_channel.rs`, the manager) and every one is inside the
  boundary; `windows_slow_dispatch.rs` and `serve_lease.rs` construct no entry.
- [A newer CLI reading an older daemon] → Covered by D1: absent decodes to `None`, renders as
  `N/A`/`null`, exits `0`, and the contracts test pins the absent form.

## Migration Plan

Host-only, same-build daemon and CLI as the project already requires. No persisted state, no
data at rest, no control-link or firmware change, no protocol version change. An older daemon
answers rows without the members and the new CLI renders them as `N/A`; an older CLI ignores
the members of a new daemon. D11 is additive inside one build: the daemon, its channel
manager and its control session ship together. Rollback is a revert of the commit.

## Open Questions

None. The two questions the drafter escalated are ruled and written into the delta specs:
whole-bucket expiry at the trailing edge (the lead, from acceptance criterion 2) and the
`skill-manual` clause (the human). D8's rendering is confirmed by the lead.
