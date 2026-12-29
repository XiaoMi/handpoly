# Design

## Ruled by the human

- R1 `device status` and `device provision` go through the daemon, one whole
  command per call, the daemon answering the shape the CLI prints today. No
  general `control.*` trio, no lease protocol.
- R2 Both commands ensure a daemon and start one lazily when none answers.
- R3 The daemon holds a board's control port until that session is dropped, not
  for the length of a request and not for an idle timeout; while the session is
  held, another host process opening that port fails, and the spec says so. The
  exclusivity itself is the serial backend's existing exclusive open (the
  platform refuses a second opener), not new code here, so no scenario claims to
  test it.
- R4 The CLI sets no total deadline of its own on either command while queued or
  running; the daemon keeps the link's existing per-exchange budget. On client
  disconnect, queued-but-unstarted work is cancelled, a started provision runs to
  the end - write, read-back, comparison - and nothing is retried automatically.
  A command that exits mid-way is evidence of neither success nor failure; the
  outcome is confirmed by querying again.

## Where the session lives

A new module, `crates/daemon/src/control.rs`, owns at most one session per board
`hw_id`. It is independent of `channel::manager`: that actor owns the four channel
ports of one bound board and reconciles them continuously, while a control session
is opened on demand, keyed by its own board, and holds one port. Sharing the
manager would put a lazily-opened, request-driven port inside an actor that polls
and re-attributes hardware on its own schedule, for no gain.

## The session

`Session` = `hw_id`, `port`, `generation`, an unbounded command sender, and one
blocking worker thread:

- the worker is the only owner of the open handle (the pattern
  `channel/worker.rs` already uses), so a slow board never blocks the daemon's
  Tokio runtime, and serialization per board is structural: turns are taken off
  one queue, one at a time;
- the worker opens the port on its first turn, and keeps it open afterwards -
  not closed when the turn ends, not closed while idle, no idle timeout;
- the worker exits, closing the handle, when its last sender is dropped, which is
  how a session is dropped and its port freed.

`control.rs` keeps `Mutex<HashMap<String, Arc<Session>>>`. A request resolves the
board's port from a fresh enumeration (`discover_port_map` on the blocking pool)
and asks the map for that board:

- no session, or one whose `port` differs from the fresh answer: the old entry is
  removed (its sender dropped) and a new session is created, because a different
  port for the same `hw_id` is a replug and the old handle is not the board;
- a session whose port matches but whose worker has ended - its command queue is
  closed - is absent, not reused: the next request opens a new session instead of
  failing against a dead one;
- a session whose port matches and whose worker is alive: reused, handle and all.

A turn the queue rejects between that lookup and the write moves to a fresh
session rather than failing; it was never taken, so the board saw nothing and no
exchange is replayed. The same rule covers a board that no longer enumerates: the
fresh bench is the authority, and every held session it does not answer is
forgotten before the request answers.

## Turns

Two kinds, both carrying a `tokio::sync::oneshot` reply sender:

- `Status`: exactly one `ping`.
- `Provision { path, data }`: `fs.put`, then `fs.get`, then a comparison of the
  bytes, inside this one turn, so no other request for the same board can land
  between the write and the read-back.

Before starting a queued turn the worker checks `reply.is_closed()`; a gone client
means the turn is skipped without touching the board. After a turn has started the
worker never checks again: a `Provision` runs to its end, and sending the answer
into a closed channel is a no-op. No turn is ever retried.

A port or exchange failure inside a turn closes the worker's handle and fails
that turn; the entry is gone by the next request, which opens a new session.
Nothing is replayed.

## The server side

`crates/daemon/src/server.rs` gains two methods, dispatched like the existing
ones:

- `device.status {dut?}`: loads configured identities, enumerates once, selects
  boards exactly as the CLI did (alias or `hw_id`; a configured board that is not
  enumerated is reported `online` false), pings each selected board through its
  session, and answers `{"devices":[...]}` in the shape the CLI prints today,
  sorted by `dut` then `hw_id`.
- `device.provision {hw_id, path, data}`: resolves the board's port, runs the one
  turn, and answers `{hw_id, path, size}`. A byte mismatch, a refused put, a
  failed get, a missing port and an open failure are all `device-provision-failed`
  with the message text the CLI produces today, so the CLI forwards them
  unchanged.

The seam is three names, one per thing a test has to replace. `Control` is the
manager: it holds the session map, takes a request per board and hands it to that
board's session. `ControlBackend` / `ControlBackendFactory` is the port: one open
handle and the thing that opens it, whose production implementation wraps
`hand_control_link`. `Bench` / `BenchSource` is what exists before any port is
opened - the configured identities and the port each enumerated board projects -
read once per request so a request enumerates once. `State` holds a `Control`, and
server tests build one over a fake bench source and a fake factory, the way
`Discovery` is injected today. Shutdown clears every session before the process
exits, so the ports are free once the daemon is gone. The shutdown grace still
answers a request that completed before stopping began - suppressing a genuine
answer would be the opposite lie - while a request still running when the grace
ends gets no answer, and the closing socket is what the CLI reports.

## The CLI side

`status.rs` and `provision.rs` keep their rendering and their exit-code rules and
lose their port opening:

- both call `ensure_running` (the `channel *` path) and then one request;
- template and plugin validation stays in the CLI, before the daemon is asked, so
  a broken template still fails as `config-invalid` without touching hardware;
- `provision` sends the built package as base64 and prints `dut` from the
  template alias with `hw_id`, `path` and `size` from the answer;
- `status` computes its exit code from the answered entries, exactly as today.

`client.rs` gains one call path that imposes no deadline of its own: it waits for
the answer line with no client clock, and a daemon that dies mid-request closes
the socket, which the CLI reports as `ipc-unavailable`. Every other command keeps
the existing five-second helper.

## Data over IPC

`crates/contracts/src/status.rs` (or a sibling) gains `DeviceStatusParams`,
`DeviceStatusResult`, `DeviceProvisionParams` and `DeviceProvisionResult`, plus the
two method-name constants. The package bytes cross as base64 through a new
`Bytes` newtype with the same contract `ChannelData` already has; `ChannelData`
stays as it is so the channel types are not touched by this change. Unifying the
two newtypes is a later cleanup, not part of this one.

## Failure kinds

No new kind. `config-invalid` (template or plugin), `device-discovery-failed`
(enumeration), `device-provision-failed` (every board-facing provisioning fault),
`channel-not-found` (a `--dut` selector that names nothing), and the lifecycle
kinds the CLI already reports when it cannot reach a daemon
(`daemon-start-timeout`, `ipc-unavailable`), plus one mapping with no kind of its
own: a daemon that answers `unknown-method` for either new method becomes
`ipc-unavailable`, naming the method and hinting at stopping that daemon so the
next command starts this build's. The lifecycle kinds become reachable for
`device status`, which never needed a daemon before; that is a consequence of R2
and the status and provision requirements both state it.

## Rejected alternatives

- **A general `control.ping/put/get` trio with a per-board lease.** The write and
  the read-back would be two calls, so the guarantee needs a lease protocol with
  its own abandonment rules; R1 rules it out, and one turn gives the same
  guarantee with less surface.
- **Letting the CLI keep the direct path when no daemon runs.** Two owners for one
  port, and the interleaving window returns whenever the daemon is not running.
- **Storing each provision's outcome in the daemon for later query.** It would let
  a departed client learn what happened without re-running, but it adds a result
  store whose lifetime, eviction and staleness rules nobody asked for. R4's
  "query again" is served by repeating the command: the same bytes are written
  again and the read-back is compared, which is the same evidence the first run
  would have produced.
- **A client-side total timeout scaled by package size.** Wrong twice: the
  transport is USB CDC, not a 115200-baud UART, so no line rate applies; and a
  request can wait behind another request for the same board, so the wait is not a
  function of this command's size. R4 removes the client clock instead.
