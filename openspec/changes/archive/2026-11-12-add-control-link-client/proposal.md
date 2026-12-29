# Proposal

## Why

The control link is defined, pinned by byte vectors and implemented on the board, but no host code
speaks it: a person asking whether a board is alive still has to find its CDC port and open a
terminal. The host side of the contract has been unowned since the protocol was ratified, so the
first thing to build is the client library the rest of the SDK will call, plus the one command that
proves it — a single reading of each online board's live state.

## What Changes

- A new internal library crate speaks the control link: framing and COBS, the strict CBOR subset on
  `minicbor`, the version-0 request/response envelope, request ids allocated from `1` and paired by
  `id`, the three error kinds as distinct errors, and a one-second exchange budget after which the
  link stays usable. Its core takes `Read + Write`, so tests drive it over memory channels; one thin
  function opens a real port.
- The library reads the authoritative definition and the canonical vectors in place — no copy of
  either enters the crate, and the byte tests compare against `openspec/fixtures/control-link/`.
- Discovery gains the port name it currently throws away: the same cross-platform projection
  answers `hw_id → port` beside the `hw_id` list it already returns, still without opening a port and
  still without a platform-specific path lookup. `device list` keeps its shape.
- A new command, `hand device status [--dut <DUT>] [--json]`, enumerates boards, opens each board's
  projected port once, pings it, and reports `dut`, `hw_id`, `online`, `configured`, `reachable`, `protocol`,
  `firmware`, `uptime` and `mp_runtime.heartbeat`, or an unreachable row with a reason. It is a
  snapshot: no polling, no background task, no cache, and no IPC method.
- `README`-level behaviour is unchanged for every existing command. Three existing texts are
  corrected rather than left contradicting the new command: the design note that says the CLI never
  touches hardware, the CLI convention that says reporting an absence always exits `0`, and the two
  conventions that make a non-zero status mean a failed invocation whose stdout is empty.

## Capabilities

### New Capabilities

None: the host side of the control link belongs to the capability that already owns the protocol.

### Modified Capabilities

- `control-link`: adds the host-side session the protocol has never described — id allocation from
  `1`, pairing by `id` alone, what a client does with a frame that is not its answer and with an
  answer that arrives after its budget, and how the three wire kinds reach the caller. The wire
  format itself does not change.
- `device-management`: adds the `hw_id → port` projection discovery must expose, and the
  `device status` command — its arguments, its JSON and table shapes, and its exit codes.
- `cli-conventions`: modifies three requirements so a live reading is not a query and not an
  invocation failure — "Exit status reports success", "Errors are structured and go to stderr" and
  "Reporting an absence is not a failure" — and adds "A live reading is not an invocation failure"
  for the stdout-and-stderr half, so no rule contradicts the command's exit codes or its payload.

## Impact

- New crate `crates/control-link` (`hand-control-link`), a workspace member; `minicbor` joins the
  workspace dependencies; `serialport` is used by that crate's single open function.
- `crates/daemon/src/discovery.rs` gains one projection and its tests; `crates/daemon/src/lib.rs`
  re-exports it.
- `crates/hand` gains the `device status` subcommand, one status module and its rendering, and a
  CLI test file.
- `doc/design.md` §1.1, §1.3, §1.4 and §3 record the new crate, the new dependency, the direct
  connection and the two rulings this change settles.
- No board firmware change, no board, no new IPC method, no change to `device list`, and no periodic
  work anywhere.
