## Why

`hand call` is the only selector-taking command that refuses the alias an operator configured: its
`--device` must be exactly 16 uppercase hexadecimal digits, while `hand device status --dut` accepts a
configured alias and the daemon's own selection already reads an alias first and an enumerated `hw_id`
second. A bench is also usually one board, so naming it at all is typing the operator does not need,
and the argument parser's shape check is the only thing standing in the way: the daemon's `device.run`
takes a hardware ID because nothing upstream ever offered it anything else.

## What Changes

- `hand call <FUNCTION> [--device <DEVICE>] [--json]`: `DEVICE` is a configured alias or a 16-digit
  `hw_id`, and omitting it calls the bench's only board.
- The daemon resolves the selector inside `device.run`, in the one bench read the request already
  takes: a configured alias first, an enumerated `hw_id` second, and - with no selector - the board
  when exactly one control port enumerates. A configured DUT whose board is absent neither counts nor
  creates ambiguity, and an unconfigured board that enumerates is selectable.
- The two failures reuse existing kinds: `channel-not-found` for a selector that matches nothing and
  for a bench with no control port, `channel-attribution-ambiguous` naming the candidate DUTs when more
  than one board enumerates. No error kind, board control-protocol method or firmware change.
- `device.run` takes `{device?, function}` and keeps its eight-member answer, so `hw_id` in the answer
  is the board the selector resolved to; an unknown parameter is refused, so a pre-change client's
  `hw_id` can never be read as "no selector" and silently call the bench's only board.
- Unchanged: the function-identifier screen, the warming trigger set (the sweep and `device.status`;
  `device.run` is the delivery), the per-session digest and `injected`, one session and one serial
  queue per board, the 5 s budget with `Ctrl-C`, stdout/stderr separation, and both output shapes. The
  resolution happens before the turn is enqueued, so it is charged to no budget.

## Impact

- `crates/hand/src/cli.rs`, `crates/hand/src/call.rs`, `crates/daemon/src/server.rs`,
  `crates/daemon/src/control.rs`, `crates/contracts/src/device.rs`, `crates/hand/tests/{call.rs,cli_shape.rs}`,
  `crates/daemon/tests/serve_control.rs`, `README.md`, `doc/design.md` and the two delta specs.
- Behaviour that changes for an operator: a malformed 16-hex `--device` is no longer rejected by the
  argument parser (exit 2) but resolved and refused by the daemon as `channel-not-found` (exit 1),
  because a legal alias and a malformed hardware ID cannot be told apart by shape.
- `hand device setup --device` and `hand plugin info --device` keep their 16-hex requirement, and the
  hints that name them stay true.
- Firmware, the board control protocol, the identity loader, the channel manager, the REPL and warm-up
  paths, `crates/daemon/src/log.rs` and the fixtures are untouched.
