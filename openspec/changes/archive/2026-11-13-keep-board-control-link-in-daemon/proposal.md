# Keep the board control link in the daemon

## Why

The board's control port is opened and closed by every command that wants it.
`hand device status` opens one port per board, exchanges one `ping` and closes;
`hand device provision` opens one port, writes, reads back and closes. Nothing
owns that port between commands, so:

- two commands for one board can interleave, and a second one can open the port
  while the first is mid-exchange;
- a provision's write and its read-back are two commands that can be interleaved
  by anything else that opens the port in between, which is exactly the window
  where the comparison stops meaning what it claims;
- nothing remembers what a board did, so a command that dies mid-write leaves no
  one able to say whether the file was published.

The daemon already exists to outlive a command, already reconciles the boards
this host owns, and already holds the four channel ports while they are useful.
The control port is the one port it does not hold, and it is the one where
exclusive, serialized possession is the whole point.

## What changes

- **The daemon holds one control-link session per board `hw_id`** for as long as
  that session stays usable: opened on the first request that needs it, not
  closed when the request ends, not closed while idle, no idle timeout. Requests for one
  board are served one at a time in arrival order; requests for another board do
  not wait for it.
- **`hand device status` and `hand device provision` reach the board through the
  daemon**, which both commands start lazily when none answers. Their stdout,
  stderr and exit codes stay exactly as they are today, and neither command opens
  the control port itself any more; while a session is held, another host process
  that opens that port fails.
- **One provision is one daemon operation**: the daemon writes the package with
  `fs.put`, reads it back with `fs.get` and compares the bytes inside one turn of
  that board's session, so nothing can interleave between the write and the
  read-back.
- **A session is dropped, never repaired, when the port goes away.** An unplug, a
  failed exchange or a port path that changed for the same `hw_id` closes the
  session and forgets it; the next request re-enumerates and opens a new one.
  Nothing is retried or replayed inside the failed request.
- **A client that leaves stops nothing it already started.** The CLI sets no
  deadline of its own on either command; the daemon bounds each board exchange
  with the link's existing budget. Work a departed client queued but had not
  started is abandoned without touching the board; a provision that has started
  runs to completion - write, read-back, comparison - and its answer goes to
  nobody. An exited command is evidence of neither success nor failure: the way
  to learn the outcome is to repeat it, which re-writes the same bytes and
  compares the read-back.
- **`hand daemon stop` closes every held session** and frees the ports; a request
  that completed before stopping began is still answered, and one still running
  when the shutdown grace ends gets no answer.

No board protocol method is added, no protocol version changes, and the firmware
is untouched. `device list` and the `channel` commands keep their present
behaviour; the channel manager is not involved.

## Impact

- New: `crates/daemon/src/control.rs` (sessions, their worker threads and the
  command queue), plus daemon tests for the session rules.
- Modified: `crates/daemon/src/{lib,server,discovery}.rs` (module, the two
  methods, shutdown, and the RPC summary for a provisioning failure),
  `crates/daemon/Cargo.toml` (the control-link dependency the session needs),
  `crates/contracts/src/{lib,device}.rs` (the methods' parameter and result
  shapes, and a base64 byte member), `crates/hand/src/{status,provision,cli,client}.rs`
  (call the daemon, keep the rendering), `crates/hand/Cargo.toml` (the direct
  control-link dependency retires with the direct path), `Cargo.lock`,
  `doc/design.md` and `README.md`.
- Removed: the CLI's own port opening and the tests that drove it directly
  (`crates/hand/tests/common/fake_board.rs`); they move behind the daemon's
  injected bench and backend seams.
- Rewritten: the CLI's device tests - `crates/hand/tests/device_status.rs`,
  `crates/hand/tests/device_provision.rs` and `crates/hand/tests/common/mod.rs` -
  which now drive a stand-in daemon instead of a fake port.
- Specs: `device-management` (the status and provision requirements replaced,
  plus six new requirements: one session per board, serialized requests, a lost
  board dropped, no client deadline, a disconnected client's work, and a daemon
  that predates the methods), `ipc-protocol` (the two device methods and
  long-request concurrency), `daemon-lifecycle` (a stop frees the ports and its
  grace decides which request still gets an answer).
