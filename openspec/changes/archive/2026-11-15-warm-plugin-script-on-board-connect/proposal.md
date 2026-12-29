## Why

A call into a board's plugin script currently costs a delivery the first time it arrives at a board
that the daemon has just met: `hand call` delivers the script and only then calls the function, so the
first answer reports `injected: true` and the board's VM is loaded on the operator's time. The daemon
already knows when a board appears - it enumerates USB metadata on every device request, and it holds
the board's ports for the session's life - so the delivery can happen before anyone asks for it, and a
successful publish already carries the exact bytes the board needs.

## What Changes

- The daemon warms a board without being asked: at the first read of the bench that reports the board
  together with its MicroPython REPL interface, and once per session for that trigger, it resolves the
  script by the call's own rule (the host's configuration first, the board's published package second)
  and delivers it over the raw REPL, recording the digest it already keeps with the REPL handle. The
  periodic sweep and `device.status` trigger this; `device.run` is the delivery itself, `device.list`
  answers from discovery and never reads a REPL port, and `device.read` stays a pure read so that
  `hand plugin info` never executes a script.
- `device.provision` warms the board it wrote: once the write, read-back and comparison agreed and
  that same enumeration reported the board's REPL interface, the daemon enqueues one warm-up carrying
  the script section of the bytes it just compared - no read-back, no configuration read - before the
  provision answer is written and without being awaited, so `hand device setup` keeps its latency and
  its three-member answer.
- A warm-up is best effort and silent: no new request, no new answer member, no new error kind, no new
  board protocol method, no retry. A board with no script, a script that raises, a delivery that
  expires or loses its delimiters leaves the digest unset, keeps the control session, and leaves the
  next `hand call` to report exactly what it reports today.
- The delivery a warm-up makes is a turn of the board's session like any other - served in arrival
  order, budgeted from its own first byte, holding the REPL handle afterwards - so a call queued
  behind it still gets its full 5 s budget and finds the script loaded (`injected: false`).
- The periodic sweep enumerates through the same bench read a request uses, so a board that stopped
  enumerating loses its session and its REPL port at the next sweep.
- Unchanged: firmware, the board control protocol, the sixteen error kinds, `device.run`'s eight
  members and their meaning, the CLI surface, `--device` selection, `openspec/fixtures/` and the two
  crates that carry contracts and the command line.

## Impact

- Affected code:
  - `crates/daemon/src/repl.rs`: one delivery-only entry point beside the call, sharing the framing,
    the 5 s budget and the 1 s raw-mode bounds.
  - `crates/daemon/src/control.rs`: a warm turn with no reply, `Control::warm`, a per-session
    "already warmed" flag, and the digest rule the call already states.
  - `crates/daemon/src/lib.rs`: one re-export of the test-facing warming entry point beside
    `serve_control_with`.
  - `crates/daemon/src/server.rs`: the sweep task, the warm a request triggers when it enumerates, and
    the warm a confirmed publish enqueues before its answer; the injected warming option a test can
    turn off.
  - `crates/daemon/tests/serve_control.rs` and `crates/daemon/tests/common/mod.rs`: the harness knob
    that enables warming - off by default, so the existing scripted suites are unchanged - and the
    cases for connect, publish, replug, silence and the control-only board.
  - `README.md`, `doc/design.md`.
- Specs: `product-plugin` (the delivery requirement, plus a board is warmed when identified, a
  publish warms what it wrote, a warm-up is best effort, a delivery without a call is one delivery),
  `device-management` (the REPL session's opening and drop rules, a warm-up is a turn, the sweep
  forgets an absent board). `ipc-protocol` is untouched.
- Unchanged: `crates/contracts/*`, `crates/hand/*`, `crates/control-link/*`, `hand-fw`, the board
  protocol, the error kinds, the canonical package fixture.
